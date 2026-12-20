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
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const WORKER_ARG: &str = "--flowstrap-relay-worker";
const MAX_HEADER_BYTES: usize = 8192;
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone)]
pub struct RelayStatus {
    pub process_name: String,
    pub intercepted: bool,
}

pub struct RelayHandle {
    child: Child,
    _stdin: ChildStdin,
    pub proxy_url: String,
    pub status: RelayStatus,
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法与转发层进程建立通信管道".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取转发层进程输出".to_string())?;

    if writeln!(stdin, "{token}").is_err() || stdin.flush().is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("转发层进程初始化握手失败".into());
    }

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || !line.starts_with("READY ") {
        let _ = child.kill();
        let _ = child.wait();
        return Err("转发层进程未能就绪".into());
    }

    let parts: Vec<&str> = line.trim().split_whitespace().collect();
    let port: u16 = parts
        .get(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "转发层返回端口无效".to_string())?;
    let intercepted = parts.get(2).copied() == Some("1");

    Ok(RelayHandle {
        child,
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

fn probe_accelerator_interception() -> bool {
    let Some(stream) = connect_upstream("setup.rbxcdn.com", 443, PROBE_TIMEOUT) else {
        return false;
    };
    stream
        .local_addr()
        .map(|local| local.ip().is_loopback())
        .unwrap_or(false)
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

    let mut authed = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("proxy-authorization") && v.trim() == expected_auth {
                authed = true;
                break;
            }
        }
    }
    if !authed {
        return Err("407 Proxy Authentication Required");
    }

    let (host, port_str) = authority.rsplit_once(':').ok_or("400 Bad Request")?;
    let port: u16 = port_str.parse().map_err(|_| "400 Bad Request")?;
    if !is_allowed_target(host, port) {
        return Err("403 Forbidden");
    }
    Ok((host.to_string(), port))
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
        assert!(is_allowed_target("setup.rbxcdn.com", 443));
        assert!(is_allowed_target("roblox.com", 443));
        assert!(!is_allowed_target("friends.roblox.com", 80));
        assert!(!is_allowed_target("evilroblox.com", 443));
        assert!(!is_allowed_target("127.0.0.1", 443));
        assert!(!is_allowed_target("api.bilibili.com", 443));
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
}
