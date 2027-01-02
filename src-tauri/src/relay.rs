//! Local HTTP CONNECT transparent TCP relay for RB-Linker.
//!
//! When enabled, Flowstrap spawns a lightweight self-exec worker copied under a
//! user-selected executable name (e.g. `RobloxPlayerLauncher.exe`). The worker
//! binds `127.0.0.1:<ephemeral>`, authenticates `CONNECT` requests from
//! RB-Linker with a per-session random token, and relays raw TCP bytes to
//! `*.roblox.com:443` / `*.rbxcdn.com:443` without terminating TLS so the
//! original SNI stays intact for game accelerators' WFP process rules.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const WORKER_ARG: &str = "--flowstrap-relay-worker";
pub const DEFAULT_PROCESS_NAME: &str = "RobloxPlayerLauncher.exe";
pub const GAME_PROCESS_NAME: &str = "RobloxPlayerBeta.exe";
const MAX_HEADER_BYTES: usize = 8192;
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

static ACTIVE_WORKER_PIDS: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn worker_pids() -> &'static Mutex<HashSet<u32>> {
    ACTIVE_WORKER_PIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn register_worker_pid(pid: u32) {
    worker_pids()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(pid);
}

fn unregister_worker_pid(pid: u32) {
    worker_pids()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&pid);
}

pub fn is_worker_pid(pid: u32) -> bool {
    worker_pids()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&pid)
}

pub fn normalize_network_mode(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok("auto".into()),
        "system" => Ok("system".into()),
        "direct" => Ok("direct".into()),
        "relay" => Ok("relay".into()),
        _ => Err("无效的 Roblox 网络通道设置".into()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkConfig {
    pub mode: String,
    pub relay_process_name: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            relay_process_name: DEFAULT_PROCESS_NAME.into(),
        }
    }
}

impl NetworkConfig {
    pub fn from_config(config: &serde_json::Value) -> Self {
        let mode = config["deployment"]["robloxNetworkMode"]
            .as_str()
            .and_then(|s| normalize_network_mode(s).ok())
            .unwrap_or_else(|| "auto".into());
        let relay_process_name = config["deployment"]["relayProcessName"]
            .as_str()
            .and_then(|s| normalize_process_name(s).ok())
            .unwrap_or_else(|| DEFAULT_PROCESS_NAME.into());
        Self {
            mode,
            relay_process_name,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RelayStatus {
    pub process_name: String,
    pub intercepted: bool,
}

#[derive(Debug, Clone)]
pub struct RelayEndpoint {
    pub proxy_url: String,
    pub process_name: String,
    pub intercepted: bool,
}

pub struct RelayHandle {
    child: Child,
    pid: u32,
    _stdin: ChildStdin,
    pub proxy_url: String,
    pub status: RelayStatus,
}

impl RelayHandle {
    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn endpoint(&self) -> RelayEndpoint {
        RelayEndpoint {
            proxy_url: self.proxy_url.clone(),
            process_name: self.status.process_name.clone(),
            intercepted: self.status.intercepted,
        }
    }
}

pub fn candidate_process_names(preferred: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(3);
    if let Ok(name) = normalize_process_name(preferred) {
        out.push(name);
    }
    for fallback in [GAME_PROCESS_NAME, DEFAULT_PROCESS_NAME] {
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(fallback)) {
            out.push(fallback.to_string());
        }
    }
    out
}

/// Process-name priority specifically for in-game server latency probing.
/// Always prefers Roblox's own launcher/game process names ahead of generic
/// browser/webview process names (such as `msedgewebview2.exe`), because game
/// accelerators like UU route Roblox processes over the low-latency game tunnel
/// while sending generic webview processes through slow web proxies.
pub fn latency_candidate_process_names(preferred: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(3);
    let normalized = normalize_process_name(preferred).ok();
    let preferred_is_game = normalized
        .as_deref()
        .is_some_and(|n| n.eq_ignore_ascii_case(GAME_PROCESS_NAME));
    let first = if preferred_is_game {
        [GAME_PROCESS_NAME, DEFAULT_PROCESS_NAME]
    } else {
        [DEFAULT_PROCESS_NAME, GAME_PROCESS_NAME]
    };
    for name in first {
        out.push(name.to_string());
    }
    if let Some(name) = normalized {
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
    }
    out
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        unregister_worker_pid(self.pid);
    }
}

#[derive(Default)]
pub struct SharedRelay {
    inner: Mutex<Option<RelayHandle>>,
    latency: Mutex<Option<RelayHandle>>,
}

impl SharedRelay {
    pub fn ensure(&self, relay_dir: &Path, process_name: &str) -> Result<RelayEndpoint, String> {
        let name = normalize_process_name(process_name)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.status.process_name.eq_ignore_ascii_case(&name) && handle.is_alive() {
                return Ok(handle.endpoint());
            }
        }
        *guard = None;
        let handle = spawn_relay(relay_dir, &name)?;
        let endpoint = handle.endpoint();
        *guard = Some(handle);
        Ok(endpoint)
    }

    /// Ensures a relay worker is running, preferring one that is actively
    /// intercepted by a game accelerator. If `preferred_process` is not
    /// intercepted and differs from `RobloxPlayerBeta.exe`, also probes
    /// `RobloxPlayerBeta.exe` so game-process-only accelerators work automatically.
    pub fn ensure_for_accelerator(
        &self,
        relay_dir: &Path,
        preferred_process: &str,
    ) -> Result<RelayEndpoint, String> {
        let name = normalize_process_name(preferred_process)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.is_alive()
                && (handle.status.intercepted
                    || handle.status.process_name.eq_ignore_ascii_case(&name))
            {
                if handle.status.intercepted || name.eq_ignore_ascii_case(GAME_PROCESS_NAME) {
                    return Ok(handle.endpoint());
                }
            }
        }

        *guard = None;
        let primary = spawn_relay(relay_dir, &name)?;
        if primary.status.intercepted || name.eq_ignore_ascii_case(GAME_PROCESS_NAME) {
            let endpoint = primary.endpoint();
            *guard = Some(primary);
            return Ok(endpoint);
        }

        // Preferred process was not intercepted; check the actual game process name.
        drop(primary);
        match spawn_relay(relay_dir, GAME_PROCESS_NAME) {
            Ok(game_handle) if game_handle.status.intercepted => {
                let endpoint = game_handle.endpoint();
                *guard = Some(game_handle);
                Ok(endpoint)
            }
            Ok(game_handle) => {
                // Neither reported loopback/TUN interception; keep the user's preferred name
                // so virtual-NIC/opaque accelerators still see the chosen name if needed,
                // or keep game_handle if spawning preferred again fails.
                drop(game_handle);
                let fallback = spawn_relay(relay_dir, &name)?;
                let endpoint = fallback.endpoint();
                *guard = Some(fallback);
                Ok(endpoint)
            }
            Err(_) => {
                let fallback = spawn_relay(relay_dir, &name)?;
                let endpoint = fallback.endpoint();
                *guard = Some(fallback);
                Ok(endpoint)
            }
        }
    }

    /// Probes whether a game accelerator is intercepting either `preferred_process`
    /// or `RobloxPlayerBeta.exe`. Returns `Some(endpoint)` only when interception
    /// is confirmed; otherwise leaves no idle worker running.
    pub fn detect_intercepted(
        &self,
        relay_dir: &Path,
        preferred_process: &str,
    ) -> Option<RelayEndpoint> {
        let candidates = candidate_process_names(preferred_process);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.is_alive() && handle.status.intercepted {
                return Some(handle.endpoint());
            }
            if !handle.is_alive() {
                *guard = None;
            }
        }

        for candidate in candidates.into_iter().take(2) {
            *guard = None;
            if let Ok(handle) = spawn_relay(relay_dir, &candidate) {
                if handle.status.intercepted {
                    let endpoint = handle.endpoint();
                    *guard = Some(handle);
                    return Some(endpoint);
                }
            }
        }
        *guard = None;
        None
    }

    pub fn active_if_matching(&self, process_name: &str) -> Option<RelayEndpoint> {
        let name = normalize_process_name(process_name).ok()?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.is_alive()
                && (handle.status.intercepted
                    || handle.status.process_name.eq_ignore_ascii_case(&name))
            {
                return Some(handle.endpoint());
            }
            if !handle.is_alive() {
                *guard = None;
            }
        }
        None
    }

    pub fn active_latency(&self) -> Option<RelayEndpoint> {
        let mut guard = self.latency.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.is_alive() {
                return Some(handle.endpoint());
            }
            *guard = None;
        }
        None
    }

    /// Ensures a dedicated latency-probing relay worker is running using a
    /// Roblox game process name (`RobloxPlayerLauncher.exe` -> `RobloxPlayerBeta.exe`
    /// -> user's preferred name) without disrupting the launcher's download/API relay.
    pub fn ensure_for_latency(
        &self,
        relay_dir: &Path,
        preferred_process: &str,
        require_intercepted: bool,
    ) -> Option<RelayEndpoint> {
        let mut guard = self.latency.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.as_mut() {
            if handle.is_alive() && (!require_intercepted || handle.status.intercepted) {
                return Some(handle.endpoint());
            }
            *guard = None;
        }

        let candidates = latency_candidate_process_names(preferred_process);
        let mut fallback: Option<RelayHandle> = None;
        for candidate in candidates {
            if let Ok(handle) = spawn_relay(relay_dir, &candidate) {
                if handle.status.intercepted {
                    let endpoint = handle.endpoint();
                    *guard = Some(handle);
                    return Some(endpoint);
                }
                if !require_intercepted && fallback.is_none() {
                    fallback = Some(handle);
                }
            }
        }
        if let Some(handle) = fallback {
            let endpoint = handle.endpoint();
            *guard = Some(handle);
            return Some(endpoint);
        }
        None
    }

    pub fn probe(&self, relay_dir: &Path, process_name: &str) -> Result<RelayStatus, String> {
        let name = normalize_process_name(process_name)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
        let handle = spawn_relay(relay_dir, &name)?;
        let status = handle.status.clone();
        *guard = Some(handle);
        Ok(status)
    }

    pub fn shutdown_if_process(&self, exe_name: &str) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard
            .as_ref()
            .is_some_and(|h| h.status.process_name.eq_ignore_ascii_case(exe_name))
        {
            *guard = None;
        }
        drop(guard);
        let mut lat = self.latency.lock().unwrap_or_else(|e| e.into_inner());
        if lat
            .as_ref()
            .is_some_and(|h| h.status.process_name.eq_ignore_ascii_case(exe_name))
        {
            *lat = None;
        }
    }

    pub fn shutdown(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
        drop(guard);
        let mut lat = self.latency.lock().unwrap_or_else(|e| e.into_inner());
        *lat = None;
    }
}

pub fn normalize_process_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请输入转发进程名（例如 RobloxPlayerLauncher.exe）".into());
    }
    if trimmed.len() > 64
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err("进程名只能包含字母、数字、点、下划线或连字符，且不能带路径".into());
    }
    if !trimmed.to_ascii_lowercase().ends_with(".exe") || trimmed.len() <= 4 {
        return Err("进程名必须以 .exe 结尾".into());
    }
    Ok(trimmed.to_string())
}

pub fn is_public_unicast_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || matches!(
            (a, b, c),
            (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        ))
}

fn is_allowed_target(host: &str, port: u16) -> bool {
    if port != 443 {
        return false;
    }
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() || h.contains('/') || h.contains('\\') || h.contains('@') {
        return false;
    }
    h == "roblox.com"
        || h.ends_with(".roblox.com")
        || h == "rbxcdn.com"
        || h.ends_with(".rbxcdn.com")
}

fn generate_token() -> String {
    let mut hasher = Sha256::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let stack_addr = (&nanos as *const u128) as usize;
    hasher.update(stack_addr.to_le_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn same_binary(src: &Path, dst: &Path) -> bool {
    let (Ok(sm), Ok(dm)) = (fs::metadata(src), fs::metadata(dst)) else {
        return false;
    };
    sm.len() == dm.len() && sm.modified().ok() == dm.modified().ok()
}

fn prepare_worker_binary(relay_dir: &Path, process_name: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|_| "无法定位当前程序路径")?;
    fs::create_dir_all(relay_dir).map_err(|_| "无法创建转发层目录")?;
    let target = relay_dir.join(process_name);
    if !same_binary(&exe, &target) {
        let _ = fs::remove_file(&target);
        if fs::hard_link(&exe, &target).is_err() {
            fs::copy(&exe, &target).map_err(|_| "无法准备转发层工作进程，请检查目录权限或杀软拦截")?;
        }
    }
    Ok(target)
}

pub fn spawn_relay(relay_dir: &Path, process_name: &str) -> Result<RelayHandle, String> {
    let name = normalize_process_name(process_name)?;
    let bin = prepare_worker_binary(relay_dir, &name)?;
    let token = generate_token();

    let mut cmd = Command::new(&bin);
    cmd.arg(WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|_| "无法启动转发层工作进程，请检查是否被安全软件拦截")?;
    let pid = child.id();
    register_worker_pid(pid);

    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            unregister_worker_pid(pid);
            return Err("无法与转发层进程建立通信管道".into());
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            unregister_worker_pid(pid);
            return Err("无法读取转发层进程输出".into());
        }
    };

    if writeln!(stdin, "{token}").is_err() || stdin.flush().is_err() {
        let _ = child.kill();
        let _ = child.wait();
        unregister_worker_pid(pid);
        return Err("转发层进程初始化握手失败".into());
    }

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || !line.starts_with("READY ") {
        let _ = child.kill();
        let _ = child.wait();
        unregister_worker_pid(pid);
        return Err("转发层进程未能就绪".into());
    }

    let parts: Vec<&str> = line.trim().split_whitespace().collect();
    let Some(port) = parts.get(1).and_then(|s| s.parse::<u16>().ok()) else {
        let _ = child.kill();
        let _ = child.wait();
        unregister_worker_pid(pid);
        return Err("转发层返回端口无效".into());
    };
    let intercepted = parts.get(2).copied() == Some("1");

    Ok(RelayHandle {
        child,
        pid,
        _stdin: stdin,
        proxy_url: format!("http://flowstrap:{token}@127.0.0.1:{port}"),
        status: RelayStatus {
            process_name: name,
            intercepted,
        },
    })
}

/// Entry point invoked from `main.rs` before Tauri initializes.
/// Returns `true` if this process ran as a relay worker and should exit.
pub fn maybe_run_worker() -> bool {
    if std::env::args().nth(1).as_deref() != Some(WORKER_ARG) {
        return false;
    }
    let _ = run_worker_loop();
    true
}

fn connect_upstream(host: &str, port: u16, timeout: Duration) -> Option<TcpStream> {
    let mut addrs: Vec<_> = (host, port).to_socket_addrs().ok()?.collect();
    // Prefer IPv4 first so Windows WFP IPv4 accelerator callouts match reliably.
    addrs.sort_by_key(|a| !a.is_ipv4());
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) {
            return Some(stream);
        }
    }
    None
}

fn is_fake_ip_tun(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 198 && (b == 18 || b == 19)
        }
        IpAddr::V6(_) => false,
    }
}

fn is_accelerator_socket(local: IpAddr, peer: IpAddr) -> bool {
    local.is_loopback() || peer.is_loopback() || is_fake_ip_tun(peer)
}

fn probe_accelerator_interception() -> bool {
    let Some(stream) = connect_upstream("setup.rbxcdn.com", 443, PROBE_TIMEOUT) else {
        return false;
    };
    let (Ok(local), Ok(peer)) = (stream.local_addr(), stream.peer_addr()) else {
        return false;
    };
    is_accelerator_socket(local.ip(), peer.ip())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeRequest {
    Icmp { ip: Ipv4Addr, connect_ms: Option<u16> },
    Tls { ip: Ipv4Addr, port: u16 },
}

fn check_auth<'a>(mut lines: impl Iterator<Item = &'a str>, expected_auth: &str) -> bool {
    lines.any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("proxy-authorization") && v.trim() == expected_auth
        })
    })
}

fn parse_connect_head(head: &str, expected_auth: &str) -> Result<(String, u16), &'static str> {
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or("400 Bad Request")?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let authority = parts.next().unwrap_or("");
    if !method.eq_ignore_ascii_case("CONNECT") {
        return Err("405 Method Not Allowed");
    }
    if !check_auth(lines, expected_auth) {
        return Err("407 Proxy Authentication Required");
    }

    let (host, port_str) = authority.rsplit_once(':').ok_or("400 Bad Request")?;
    let port: u16 = port_str.parse().map_err(|_| "400 Bad Request")?;
    if !is_allowed_target(host, port) {
        return Err("403 Forbidden");
    }
    Ok((host.to_string(), port))
}

fn parse_probe_head(head: &str, expected_auth: &str) -> Result<ProbeRequest, &'static str> {
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or("400 Bad Request")?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_ip = parts.next().ok_or("400 Bad Request")?;
    let kind = parts.next().ok_or("400 Bad Request")?;
    let arg_raw = parts.next().ok_or("400 Bad Request")?;
    if !method.eq_ignore_ascii_case("PROBE") {
        return Err("405 Method Not Allowed");
    }
    if !check_auth(lines, expected_auth) {
        return Err("407 Proxy Authentication Required");
    }

    let ip: Ipv4Addr = raw_ip.parse().map_err(|_| "400 Bad Request")?;
    if ip.to_string() != raw_ip || !is_public_unicast_ipv4(ip) {
        return Err("403 Forbidden");
    }
    let arg: u16 = arg_raw.parse().map_err(|_| "400 Bad Request")?;
    match kind {
        "icmp" => Ok(ProbeRequest::Icmp {
            ip,
            connect_ms: (arg > 0).then_some(arg),
        }),
        "tls" => {
            if arg != 443 {
                return Err("403 Forbidden");
            }
            Ok(ProbeRequest::Tls { ip, port: arg })
        }
        _ => Err("400 Bad Request"),
    }
}

#[cfg(windows)]
fn execute_probe(req: ProbeRequest) -> Option<u16> {
    match req {
        ProbeRequest::Icmp { ip, connect_ms } => {
            crate::overlay::latency::echo_timeout(ip, 1_200, connect_ms)
        }
        ProbeRequest::Tls { ip, port } => {
            let addr = std::net::SocketAddr::from((ip, port));
            let started = std::time::Instant::now();
            if let Some(ms) = crate::overlay::latency::tls_rtt(
                addr,
                "roblox.com",
                Duration::from_millis(2_000),
                Duration::from_millis(1_500),
            ) {
                return Some(ms);
            }
            // Retry once if the first cold accelerated connection failed quickly
            // (e.g. accelerator route setup reset on a newly joined PoP).
            if started.elapsed() < Duration::from_millis(900) {
                return crate::overlay::latency::tls_rtt(
                    addr,
                    "roblox.com",
                    Duration::from_millis(2_000),
                    Duration::from_millis(1_500),
                );
            }
            None
        }
    }
}

#[cfg(not(windows))]
fn execute_probe(_: ProbeRequest) -> Option<u16> {
    None
}

fn handle_client(mut client: TcpStream, expected_auth: Arc<String>) {
    let _ = client.set_read_timeout(Some(IO_TIMEOUT));
    let _ = client.set_write_timeout(Some(IO_TIMEOUT));

    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 512];
    let mut header_end = None;
    while buf.len() < MAX_HEADER_BYTES {
        match client.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    break;
                }
            }
        }
    }
    let Some(end) = header_end else {
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        return;
    };

    let head = String::from_utf8_lossy(&buf[..end]);
    let method = head.split_whitespace().next().unwrap_or("");
    if method.eq_ignore_ascii_case("PROBE") {
        let req = match parse_probe_head(&head, &expected_auth) {
            Ok(req) => req,
            Err(status) => {
                let _ = write!(client, "HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
                return;
            }
        };
        match execute_probe(req) {
            Some(ms) => {
                let body = ms.to_string();
                let _ = write!(
                    client,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
            None => {
                let _ = client.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        }
        return;
    }

    let (host, port) = match parse_connect_head(&head, &expected_auth) {
        Ok(target) => target,
        Err(status) => {
            let _ = write!(client, "HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
            return;
        }
    };

    let mut upstream = match connect_upstream(&host, port, IO_TIMEOUT) {
        Some(s) => s,
        None => {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
            return;
        }
    };

    let _ = client.set_nodelay(true);
    let _ = upstream.set_nodelay(true);
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);

    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }

    if end < buf.len() && upstream.write_all(&buf[end..]).is_err() {
        return;
    }

    let (Ok(mut c_read), Ok(mut u_write)) = (client.try_clone(), upstream.try_clone()) else {
        return;
    };
    let t = thread::spawn(move || {
        let _ = io::copy(&mut c_read, &mut u_write);
        let _ = u_write.shutdown(Shutdown::Write);
    });
    let _ = io::copy(&mut upstream, &mut client);
    let _ = client.shutdown(Shutdown::Write);
    let _ = t.join();
}

fn run_worker_loop() -> io::Result<()> {
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut token = String::new();
    reader.read_line(&mut token)?;
    let token = token.trim().to_string();
    if token.len() < 16 {
        return Ok(());
    }
    drop(reader);

    // Exit cleanly as soon as parent closes stdin pipe (normal stop or crash).
    thread::spawn(|| {
        let mut sink = [0u8; 16];
        let mut stdin = io::stdin();
        loop {
            match stdin.read(&mut sink) {
                Ok(0) | Err(_) => std::process::exit(0),
                Ok(_) => {}
            }
        }
    });

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let intercepted = probe_accelerator_interception();

    {
        let mut out = io::stdout();
        writeln!(out, "READY {port} {}", if intercepted { 1 } else { 0 })?;
        out.flush()?;
    }

    let auth_header = Arc::new(format!("Basic {}", B64.encode(format!("flowstrap:{token}"))));
    for stream in listener.incoming().flatten() {
        let auth = Arc::clone(&auth_header);
        thread::spawn(move || handle_client(stream, auth));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_relay_process_names() {
        assert_eq!(
            normalize_process_name("RobloxPlayerLauncher.exe").unwrap(),
            "RobloxPlayerLauncher.exe"
        );
        assert_eq!(
            normalize_process_name("  RobloxStudioBeta.exe ").unwrap(),
            "RobloxStudioBeta.exe"
        );
        assert!(normalize_process_name("").is_err());
        assert!(normalize_process_name("noext").is_err());
        assert!(normalize_process_name(".exe").is_err());
        assert!(normalize_process_name("../RobloxStudioBeta.exe").is_err());
        assert!(normalize_process_name("dir\\RobloxStudioBeta.exe").is_err());
    }

    #[test]
    fn validates_allowed_roblox_connect_targets() {
        assert!(is_allowed_target("friends.roblox.com", 443));
        assert!(is_allowed_target("users.roblox.com", 443));
        assert!(is_allowed_target("auth.roblox.com", 443));
        assert!(is_allowed_target("clientsettingscdn.roblox.com", 443));
        assert!(is_allowed_target("setup.rbxcdn.com", 443));
        assert!(is_allowed_target("setup-aws.rbxcdn.com", 443));
        assert!(is_allowed_target("roblox.com", 443));
        assert!(!is_allowed_target("128.116.33.3", 443));
        assert!(!is_allowed_target("209.206.41.10", 443));
        assert!(!is_allowed_target("friends.roblox.com", 80));
        assert!(!is_allowed_target("evilroblox.com", 443));
        assert!(!is_allowed_target("127.0.0.1", 443));
        assert!(!is_allowed_target("api.bilibili.com", 443));
    }

    #[test]
    fn validates_network_modes_and_tracks_worker_pids() {
        assert_eq!(normalize_network_mode("").unwrap(), "auto");
        assert_eq!(normalize_network_mode("AUTO").unwrap(), "auto");
        assert_eq!(normalize_network_mode("relay").unwrap(), "relay");
        assert_eq!(normalize_network_mode("system").unwrap(), "system");
        assert_eq!(normalize_network_mode("direct").unwrap(), "direct");
        assert!(normalize_network_mode("socks5").is_err());

        let fake_pid = u32::MAX - 77;
        assert!(!is_worker_pid(fake_pid));
        register_worker_pid(fake_pid);
        assert!(is_worker_pid(fake_pid));
        unregister_worker_pid(fake_pid);
        assert!(!is_worker_pid(fake_pid));

        assert_eq!(
            candidate_process_names("RobloxPlayerLauncher.exe"),
            vec![
                "RobloxPlayerLauncher.exe".to_string(),
                "RobloxPlayerBeta.exe".to_string()
            ]
        );
        assert_eq!(
            candidate_process_names("RobloxPlayerBeta.exe"),
            vec![
                "RobloxPlayerBeta.exe".to_string(),
                "RobloxPlayerLauncher.exe".to_string()
            ]
        );
        assert!(is_accelerator_socket(
            "127.0.0.1".parse().unwrap(),
            "128.116.1.1".parse().unwrap()
        ));
        assert!(is_accelerator_socket(
            "192.168.1.5".parse().unwrap(),
            "127.0.0.1".parse().unwrap()
        ));
        assert!(is_accelerator_socket(
            "198.18.0.1".parse().unwrap(),
            "198.18.0.42".parse().unwrap()
        ));
        assert!(!is_accelerator_socket(
            "192.168.1.5".parse().unwrap(),
            "128.116.1.1".parse().unwrap()
        ));
        assert_eq!(
            latency_candidate_process_names("msedgewebview2.exe"),
            vec![
                "RobloxPlayerLauncher.exe".to_string(),
                "RobloxPlayerBeta.exe".to_string(),
                "msedgewebview2.exe".to_string(),
            ]
        );
        assert_eq!(
            latency_candidate_process_names("RobloxPlayerBeta.exe"),
            vec![
                "RobloxPlayerBeta.exe".to_string(),
                "RobloxPlayerLauncher.exe".to_string(),
            ]
        );
        assert_eq!(
            latency_candidate_process_names("RobloxPlayerLauncher.exe"),
            vec![
                "RobloxPlayerLauncher.exe".to_string(),
                "RobloxPlayerBeta.exe".to_string(),
            ]
        );
    }

    #[test]
    fn parses_connect_request_and_verifies_auth() {
        let expected = format!("Basic {}", B64.encode("flowstrap:secret123"));
        let ok_req = format!(
            "CONNECT friends.roblox.com:443 HTTP/1.1\r\nHost: friends.roblox.com:443\r\nProxy-Authorization: {expected}\r\n\r\n"
        );
        assert_eq!(
            parse_connect_head(&ok_req, &expected).unwrap(),
            ("friends.roblox.com".to_string(), 443)
        );
        let bad_auth = "CONNECT friends.roblox.com:443 HTTP/1.1\r\nProxy-Authorization: Basic bad\r\n\r\n";
        assert_eq!(
            parse_connect_head(bad_auth, &expected).unwrap_err(),
            "407 Proxy Authentication Required"
        );
        let bad_host = format!(
            "CONNECT example.com:443 HTTP/1.1\r\nProxy-Authorization: {expected}\r\n\r\n"
        );
        assert_eq!(
            parse_connect_head(&bad_host, &expected).unwrap_err(),
            "403 Forbidden"
        );
    }

    #[test]
    fn parses_probe_request_for_any_public_ipv4_and_blocks_private_or_non_443() {
        let expected = format!("Basic {}", B64.encode("flowstrap:secret123"));
        // Works for both AS22697 and non-128.116 Roblox servers (e.g. 209.206.41.10, 204.13.168.5)
        let ok_icmp = format!(
            "PROBE 209.206.41.10 icmp 146 HTTP/1.1\r\nProxy-Authorization: {expected}\r\n\r\n"
        );
        assert_eq!(
            parse_probe_head(&ok_icmp, &expected).unwrap(),
            ProbeRequest::Icmp {
                ip: "209.206.41.10".parse().unwrap(),
                connect_ms: Some(146),
            }
        );
        let ok_tls = format!(
            "PROBE 204.13.168.5 tls 443 HTTP/1.1\r\nProxy-Authorization: {expected}\r\n\r\n"
        );
        assert_eq!(
            parse_probe_head(&ok_tls, &expected).unwrap(),
            ProbeRequest::Tls {
                ip: "204.13.168.5".parse().unwrap(),
                port: 443,
            }
        );
        for blocked in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "198.18.0.5",
            "100.64.1.1",
            "128.116.033.3",
        ] {
            let req = format!(
                "PROBE {blocked} icmp 0 HTTP/1.1\r\nProxy-Authorization: {expected}\r\n\r\n"
            );
            let err = parse_probe_head(&req, &expected).unwrap_err();
            assert!(err == "403 Forbidden" || err == "400 Bad Request", "{blocked}: {err}");
        }
        let bad_port = format!(
            "PROBE 209.206.41.10 tls 80 HTTP/1.1\r\nProxy-Authorization: {expected}\r\n\r\n"
        );
        assert_eq!(
            parse_probe_head(&bad_port, &expected).unwrap_err(),
            "403 Forbidden"
        );
        let bad_auth = "PROBE 209.206.41.10 icmp 0 HTTP/1.1\r\nProxy-Authorization: Basic nope\r\n\r\n";
        assert_eq!(
            parse_probe_head(bad_auth, &expected).unwrap_err(),
            "407 Proxy Authentication Required"
        );
    }
}
