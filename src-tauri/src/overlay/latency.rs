//! Live RTT measurement to the confirmed game endpoint when the Player log has
//! no ping. Discovers active same-/24 TCP :443 endpoints owned by the running
//! RobloxPlayerBeta.exe process via GetExtendedTcpTable (read-only), and when
//! the accelerator relay is enabled or auto-detected, executes fixed TLS / ICMP
//! probes inside the relay worker process so RTT reflects the accelerated path
//! for any public Roblox server IP (not only 128.116.0.0/17).
use super::{activity, lock, native, AppHandle, Manager, Metrics, Overlay, Target};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE, NO_ERROR},
    NetworkManagement::IpHelper::*,
    UI::WindowsAndMessaging::GetForegroundWindow,
};

const ROBLOX_EDGE_HOST: &str = "roblox.com";
const ROBLOX_EDGE_PORT: u16 = 443;
const MAX_PROBE_RESPONSE_BYTES: usize = 4096;
const MAX_DISCOVERED_PEERS: usize = 3;
const AF_INET_VALUE: u32 = 2;
const MIB_TCP_STATE_ESTAB_VALUE: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    RelayTls(Ipv4Addr),
    RelayIcmp(Ipv4Addr),
    DirectIcmp(Ipv4Addr),
    PopIcmp(Ipv4Addr),
    PopTls(Ipv4Addr),
}

fn public(ip: Ipv4Addr) -> bool {
    crate::relay::is_public_unicast_ipv4(ip)
}

// Roblox AS22697 (128.116.0.0/17) assigns each active PoP /24 both UDMUX game
// relays (which drop ICMP/TCP) and a unicast *.roblox.com edge VIP at .3.
fn roblox_edge(ip: Ipv4Addr) -> Option<Ipv4Addr> {
    let [128, 116, c, _] = ip.octets() else {
        return None;
    };
    (c < 128).then(|| Ipv4Addr::new(128, 116, c, 3))
}

fn same_slash_24(a: Ipv4Addr, b: Ipv4Addr) -> bool {
    a.octets()[..3] == b.octets()[..3]
}

// Rank live TCP :443 endpoints owned by RobloxPlayerBeta.exe strictly to the
// confirmed game server IP or its /24 subnet so CDN/API nodes in another city
// never masquerade as the game server RTT.
fn rank_discovered_peers(server_ip: Ipv4Addr, peers: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut ranked = Vec::with_capacity(MAX_DISCOVERED_PEERS);
    for &peer in peers {
        if peer == server_ip && public(peer) && !ranked.contains(&peer) {
            ranked.push(peer);
            break;
        }
    }
    for &peer in peers {
        if ranked.len() >= MAX_DISCOVERED_PEERS {
            break;
        }
        if peer != server_ip
            && same_slash_24(peer, server_ip)
            && public(peer)
            && !ranked.contains(&peer)
        {
            ranked.push(peer);
        }
    }
    ranked
}

fn discover_process_tcp_peers(target_exe: &str, server_ip: Ipv4Addr) -> Vec<Ipv4Addr> {
    let Ok(pids) = activity::running(target_exe) else {
        return Vec::new();
    };
    if pids.is_empty() {
        return Vec::new();
    }
    let mut raw_peers = Vec::new();
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET_VALUE,
            TCP_TABLE_OWNER_PID_CONNECTIONS,
            0,
        );
        if size == 0 {
            return Vec::new();
        }
        let mut buffer = Vec::<u32>::new();
        for _ in 0..2 {
            buffer.resize((size as usize).div_ceil(size_of::<u32>()), 0);
            let status = GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET_VALUE,
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            );
            if status == NO_ERROR {
                let bytes = buffer.len() * size_of::<u32>();
                if bytes < size_of::<u32>() {
                    return Vec::new();
                }
                let table = buffer.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
                let count = (*table).dwNumEntries as usize;
                let rows_ptr = std::ptr::addr_of!((*table).table).cast::<MIB_TCPROW_OWNER_PID>();
                let header_offset = (rows_ptr as usize).saturating_sub(buffer.as_ptr() as usize);
                let max_rows = bytes.saturating_sub(header_offset) / size_of::<MIB_TCPROW_OWNER_PID>();
                for i in 0..count.min(max_rows) {
                    let row = &*rows_ptr.add(i);
                    if !pids.contains(&row.dwOwningPid) || row.dwState != MIB_TCP_STATE_ESTAB_VALUE {
                        continue;
                    }
                    let remote_port = u16::from_be(row.dwRemotePort as u16);
                    if remote_port != ROBLOX_EDGE_PORT {
                        continue;
                    }
                    let remote_ip = Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes());
                    if public(remote_ip) {
                        raw_peers.push(remote_ip);
                    }
                }
                break;
            }
            if status != ERROR_INSUFFICIENT_BUFFER || size == 0 {
                return Vec::new();
            }
        }
    }
    rank_discovered_peers(server_ip, &raw_peers)
}

fn push_unique(list: &mut Vec<Probe>, probe: Probe) {
    if !list.contains(&probe) {
        list.push(probe);
    }
}

fn candidates_for_peers(ip: Ipv4Addr, peers: &[Ipv4Addr], has_relay: bool) -> Vec<Probe> {
    let ranked = rank_discovered_peers(ip, peers);
    let edge = roblox_edge(ip);
    let udmux_has_edge = edge.is_some_and(|e| e != ip);
    let mut list = Vec::with_capacity(10);
    if has_relay {
        // Prefer TLS :443 inside the Roblox-named relay worker BEFORE ICMP:
        // game accelerators (such as UU) accelerate TCP/UDP on Roblox process
        // names (~79 ms to Manila) while leaving raw ICMP unaccelerated (~226 ms).
        for &peer in &ranked {
            push_unique(&mut list, Probe::RelayTls(peer));
        }
        if let Some(edge) = edge {
            push_unique(&mut list, Probe::RelayTls(edge));
        } else if public(ip) && !ranked.contains(&ip) {
            push_unique(&mut list, Probe::RelayTls(ip));
        }
        for &peer in &ranked {
            if peer != ip {
                push_unique(&mut list, Probe::RelayIcmp(peer));
            }
        }
        if let Some(edge) = edge {
            if edge != ip {
                push_unique(&mut list, Probe::RelayIcmp(edge));
            }
        }
        push_unique(&mut list, Probe::RelayIcmp(ip));
    }
    if udmux_has_edge {
        // Roblox AS22697 UDMUX endpoints (.33 etc.) drop ICMP; probe the
        // same-PoP edge VIP (.3) before DirectIcmp(ip) to avoid a 600–1200ms stall.
        for &peer in &ranked {
            if peer != ip {
                push_unique(&mut list, Probe::PopIcmp(peer));
            }
            push_unique(&mut list, Probe::PopTls(peer));
        }
        if let Some(edge) = edge {
            push_unique(&mut list, Probe::PopIcmp(edge));
            push_unique(&mut list, Probe::PopTls(edge));
        }
        push_unique(&mut list, Probe::DirectIcmp(ip));
    } else {
        push_unique(&mut list, Probe::DirectIcmp(ip));
        for &peer in &ranked {
            if peer != ip {
                push_unique(&mut list, Probe::PopIcmp(peer));
            }
            push_unique(&mut list, Probe::PopTls(peer));
        }
        if let Some(edge) = edge {
            if edge != ip {
                push_unique(&mut list, Probe::PopIcmp(edge));
            }
            push_unique(&mut list, Probe::PopTls(edge));
        } else if public(ip) && !ranked.contains(&ip) {
            push_unique(&mut list, Probe::PopTls(ip));
        }
    }
    list
}

#[cfg(test)]
fn candidates(ip: Ipv4Addr) -> Vec<Probe> {
    candidates_for_peers(ip, &[], false)
}

fn accept_icmp_rtt(ip: Ipv4Addr, rtt: u32, connect_ms: Option<u16>) -> Option<u16> {
    if !public(ip) {
        return rtt.max(1).try_into().ok();
    }
    // Virtual TUN adapters often synthesize local 0–1 ms ICMP echo replies
    // without forwarding the packet to the remote server.
    if rtt == 0 || (rtt <= 1 && connect_ms.is_some_and(|ms| ms >= 25)) {
        return None;
    }
    u16::try_from(rtt).ok().filter(|&ms| ms <= 9_999)
}

pub(crate) fn echo_timeout(ip: Ipv4Addr, timeout_ms: u32, connect_ms: Option<u16>) -> Option<u16> {
    let address = u32::from_ne_bytes(ip.octets());
    let request = b"Flowstrap";
    // Aligned storage for the reply, payload and possible ICMP error header.
    let mut buffer = [0u64; 16];
    unsafe {
        let handle = IcmpCreateFile();
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return None;
        }
        let count = IcmpSendEcho(
            handle,
            address,
            request.as_ptr().cast(),
            request.len() as u16,
            std::ptr::null(),
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            timeout_ms,
        );
        IcmpCloseHandle(handle);
        if count == 0 {
            return None;
        }
        let reply = &*buffer.as_ptr().cast::<ICMP_ECHO_REPLY>();
        if reply.Status != IP_SUCCESS || reply.Address != address {
            return None;
        }
        accept_icmp_rtt(ip, reply.RoundTripTime, connect_ms)
    }
}

#[cfg(test)]
fn echo(ip: Ipv4Addr) -> Option<u16> {
    echo_timeout(ip, 1_500, None)
}

fn client_random() -> [u8; 32] {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
        ^ SEQ.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut out = [0u8; 32];
    for chunk in out.chunks_exact_mut(8) {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        chunk.copy_from_slice(&(z ^ (z >> 31)).to_be_bytes());
    }
    out
}

fn client_hello(host: &str) -> Vec<u8> {
    let host_bytes = host.as_bytes();
    let host_len = host_bytes.len() as u16;
    let sni_list_len = host_len + 3;
    let sni_ext_len = sni_list_len + 2;

    let mut exts = Vec::with_capacity(usize::from(sni_ext_len) + 32);
    // server_name (0x0000)
    exts.extend_from_slice(&[0x00, 0x00]);
    exts.extend_from_slice(&sni_ext_len.to_be_bytes());
    exts.extend_from_slice(&sni_list_len.to_be_bytes());
    exts.push(0x00);
    exts.extend_from_slice(&host_len.to_be_bytes());
    exts.extend_from_slice(host_bytes);
    // supported_groups (0x000a): x25519, secp256r1
    exts.extend_from_slice(&[0x00, 0x0a, 0x00, 0x06, 0x00, 0x04, 0x00, 0x1d, 0x00, 0x17]);
    // ec_point_formats (0x000b): uncompressed
    exts.extend_from_slice(&[0x00, 0x0b, 0x00, 0x02, 0x01, 0x00]);
    // signature_algorithms (0x000d): rsa_pss_rsae_sha256, rsa_pkcs1_sha256, ecdsa_secp256r1_sha256
    exts.extend_from_slice(&[
        0x00, 0x0d, 0x00, 0x08, 0x00, 0x06, 0x08, 0x04, 0x04, 0x01, 0x04, 0x03,
    ]);

    let mut body = Vec::with_capacity(48 + exts.len());
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2
    body.extend_from_slice(&client_random());
    body.push(0x00); // session_id length = 0
    // TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, TLS_RSA_WITH_AES_128_GCM_SHA256
    body.extend_from_slice(&[0x00, 0x06, 0xc0, 0x2f, 0xc0, 0x2b, 0x00, 0x9c]);
    body.extend_from_slice(&[0x01, 0x00]); // compression: null
    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);

    let body_len = body.len() as u32;
    let record_len = (body.len() + 4) as u16;
    let mut record = Vec::with_capacity(body.len() + 9);
    record.extend_from_slice(&[0x16, 0x03, 0x01]);
    record.extend_from_slice(&record_len.to_be_bytes());
    record.push(0x01); // HandshakeType::ClientHello
    record.extend_from_slice(&body_len.to_be_bytes()[1..]);
    record.extend_from_slice(&body);
    record
}

fn parse_relay_proxy(proxy_url: &str) -> Option<(SocketAddr, String)> {
    let rest = proxy_url.strip_prefix("http://")?;
    let (userinfo, hostport) = rest.rsplit_once('@')?;
    if userinfo.is_empty() {
        return None;
    }
    let (host, port_str) = hostport.rsplit_once(':')?;
    if host != "127.0.0.1" {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    if port == 0 {
        return None;
    }
    let auth = format!("Basic {}", B64.encode(userinfo.as_bytes()));
    Some((SocketAddr::from((Ipv4Addr::LOCALHOST, port)), auth))
}

fn relay_probe(
    proxy_url: &str,
    ip: Ipv4Addr,
    kind: &str,
    arg: u16,
    timeout: Duration,
) -> Option<u16> {
    let (proxy_addr, auth) = parse_relay_proxy(proxy_url)?;
    let mut stream = TcpStream::connect_timeout(&proxy_addr, Duration::from_millis(800)).ok()?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    let req = format!("PROBE {ip} {kind} {arg} HTTP/1.1\r\nProxy-Authorization: {auth}\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;

    let mut buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    let mut sep = None;
    let mut content_len = None;
    while buf.len() < MAX_PROBE_RESPONSE_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if sep.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = std::str::from_utf8(&buf[..pos]).ok()?;
                        content_len = head.lines().find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.trim()
                                .eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        });
                        sep = Some(pos);
                    }
                }
                if let (Some(pos), Some(len)) = (sep, content_len) {
                    if buf.len() >= pos + 4 + len {
                        break;
                    }
                } else if sep.is_some() && content_len.is_none() {
                    // Responses like 204/407 carry no body.
                    let head = std::str::from_utf8(&buf[..sep?]).ok()?;
                    let status = head.lines().next()?;
                    if !status.starts_with("HTTP/1.1 200") && !status.starts_with("HTTP/1.0 200") {
                        return None;
                    }
                }
            }
            Err(_) => return None,
        }
    }
    let sep = sep?;
    let head = std::str::from_utf8(&buf[..sep]).ok()?;
    let status = head.lines().next()?;
    let ok = status
        .strip_prefix("HTTP/1.1 200")
        .or_else(|| status.strip_prefix("HTTP/1.0 200"))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
    if !ok {
        return None;
    }
    let body_bytes = match content_len {
        Some(len) => buf.get(sep + 4..sep + 4 + len)?,
        None => &buf[sep + 4..],
    };
    let body = std::str::from_utf8(body_bytes).ok()?.trim();
    body.parse::<u16>().ok().filter(|&ms| (1..=9_999).contains(&ms))
}

// Measures ClientHello -> ServerHello RTT on an already-established stream so
// synthetic TUN SYN-ACK does not skew the RTT.
fn tls_rtt_on_stream(
    mut stream: TcpStream,
    host: &str,
    is_public: bool,
    io_timeout: Duration,
) -> Option<u16> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(io_timeout));
    let _ = stream.set_write_timeout(Some(io_timeout));
    let hello = client_hello(host);
    let sent = Instant::now();
    stream.write_all(&hello).ok()?;
    let mut head = [0u8; 6];
    stream.read_exact(&mut head).ok()?;
    let elapsed = sent.elapsed().as_millis();
    // Require TLS Handshake (0x16), TLS 1.x record (0x03), ServerHello (0x02).
    if head[0] != 0x16 || head[1] != 0x03 || head[5] != 0x02 {
        return None;
    }
    if is_public && elapsed == 0 {
        return None;
    }
    u16::try_from(elapsed.max(1)).ok().filter(|&ms| ms <= 9_999)
}

pub(crate) fn tls_rtt(
    addr: SocketAddr,
    host: &str,
    connect_timeout: Duration,
    io_timeout: Duration,
) -> Option<u16> {
    let stream = TcpStream::connect_timeout(&addr, connect_timeout).ok()?;
    let is_public = match addr.ip() {
        IpAddr::V4(v4) => public(v4),
        IpAddr::V6(_) => true,
    };
    tls_rtt_on_stream(stream, host, is_public, io_timeout)
}

fn measure(
    probe: Probe,
    connect_ms: Option<u16>,
    fast_direct: bool,
    relay_proxy: Option<&str>,
) -> Option<u16> {
    match probe {
        Probe::RelayTls(ip) => {
            relay_probe(relay_proxy?, ip, "tls", ROBLOX_EDGE_PORT, Duration::from_millis(4_500))
        }
        Probe::RelayIcmp(ip) => {
            let hint = connect_ms.unwrap_or(0).min(60_000);
            relay_probe(relay_proxy?, ip, "icmp", hint, Duration::from_millis(2_500))
        }
        Probe::DirectIcmp(ip) => {
            echo_timeout(ip, if fast_direct { 600 } else { 1_500 }, connect_ms)
        }
        Probe::PopIcmp(ip) => echo_timeout(ip, 1_200, connect_ms),
        Probe::PopTls(ip) => tls_rtt(
            SocketAddr::from((ip, ROBLOX_EDGE_PORT)),
            ROBLOX_EDGE_HOST,
            Duration::from_millis(2_000),
            Duration::from_millis(1_500),
        ),
    }
}

fn probe_once_with_relay(
    ip: Ipv4Addr,
    preferred: Option<Probe>,
    connect_ms: Option<u16>,
    peers: &[Ipv4Addr],
    relay_proxy: Option<&str>,
) -> Option<(Probe, i64, u16)> {
    if let Some(probe) = preferred {
        return measure(probe, connect_ms, false, relay_proxy)
            .map(|ms| (probe, chrono::Utc::now().timestamp_millis(), ms));
    }
    let list = candidates_for_peers(ip, peers, relay_proxy.is_some());
    let has_fallback = list.len() > 1;
    for probe in list {
        if let Some(ms) = measure(probe, connect_ms, has_fallback, relay_proxy) {
            return Some((probe, chrono::Utc::now().timestamp_millis(), ms));
        }
    }
    None
}

fn resolve_relay_endpoint(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    allow_spawn: bool,
) -> Option<crate::relay::RelayEndpoint> {
    match net.mode.as_str() {
        "relay" => crate::warm_latency_relay(app).or_else(|| {
            allow_spawn
                .then(|| crate::ensure_latency_relay(app, &net.relay_process_name, false))
                .flatten()
        }),
        "auto" => crate::warm_latency_relay(app)
            .filter(|ep| ep.intercepted)
            .or_else(|| {
                allow_spawn
                    .then(|| crate::ensure_latency_relay(app, &net.relay_process_name, true))
                    .flatten()
            }),
        _ => None,
    }
}

pub(crate) struct ServerPing {
    ip: Ipv4Addr,
    probe: Option<Probe>,
    sent: Option<Instant>,
    pending: Option<(u64, Receiver<Option<(Probe, i64, u16)>>)>,
    last: Option<(i64, u16)>,
    misses: u8,
    gen: u64,
    relay_config: Option<crate::relay::NetworkConfig>,
    relay_checked: Option<Instant>,
}

impl ServerPing {
    pub fn new(ip: Ipv4Addr) -> Self {
        Self {
            ip,
            probe: None,
            sent: None,
            pending: None,
            last: None,
            misses: 0,
            gen: 0,
            relay_config: None,
            relay_checked: None,
        }
    }

    fn pause(&mut self) {
        self.sent = None;
        self.pending = None;
        self.misses = 0;
    }

    fn sync_network(&mut self, net: &crate::relay::NetworkConfig) {
        if self.relay_config.as_ref() != Some(net) {
            self.relay_config = Some(net.clone());
            self.gen = self.gen.wrapping_add(1);
            self.probe = None;
            self.pending = None;
            self.last = None;
            self.misses = 0;
            self.sent = None;
            self.relay_checked = None;
        }
    }

    fn allow_relay_spawn(&self, net: &crate::relay::NetworkConfig) -> bool {
        match net.mode.as_str() {
            "relay" => {
                (self.probe.is_none()
                    || matches!(self.probe, Some(Probe::RelayTls(_) | Probe::RelayIcmp(_))))
                    && self
                        .relay_checked
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(15))
            }
            "auto" => self.probe.is_none() && self.relay_checked.is_none(),
            _ => false,
        }
    }

    fn enabled(app: &AppHandle, pid: Option<u32>) -> bool {
        let state = app.state::<Overlay>();
        let settings = lock(&state.settings);
        let prefs = &settings.prefs;
        if !settings.tracking || !prefs.enabled || !prefs.hud || !prefs.hud_performance {
            return false;
        }
        drop(settings);
        let Some(player) = *lock(&state.target) else {
            return false;
        };
        let fg = unsafe { GetForegroundWindow() };
        Some(player.pid) == pid
            && (player.window() == fg || native::chat::is_reply(app, player, fg))
            && player.valid()
            && activity::running(Target::Player.exe()).is_ok_and(|ids| ids == [player.pid])
    }

    fn collect(&mut self) {
        let result = match &self.pending {
            Some((gen, rx)) if *gen == self.gen => rx.try_recv(),
            Some(_) => {
                self.pending = None;
                return;
            }
            None => return,
        };
        match result {
            Ok(Some((probe, stamp, ms))) => {
                self.probe = Some(probe);
                self.last = Some((stamp, ms));
                self.misses = 0;
                self.pending = None;
            }
            Ok(None) | Err(TryRecvError::Disconnected) => {
                // A single lost reply must not erase a still-fresh sample.
                self.misses = self.misses.saturating_add(1);
                self.pending = None;
                // If a previously working probe fails twice in a row (e.g.
                // accelerator/VPN/TUN toggled mid-game), fall back to full discovery.
                if self.probe.is_some() && self.misses >= 2 {
                    self.probe = None;
                    self.relay_checked = None;
                    self.misses = 1;
                }
            }
            Err(TryRecvError::Empty) => (),
        }
    }

    pub fn sample(&mut self, app: &AppHandle, pid: Option<u32>, mut logs: Metrics) -> Metrics {
        if logs.ping.is_some() || !public(self.ip) {
            *self = Self::new(self.ip);
            return logs;
        }
        if !Self::enabled(app, pid) {
            self.pause();
            return logs;
        }
        let net = crate::current_network_config(app);
        self.sync_network(&net);
        self.collect();
        // Two 900 ms log ticks normally. Back off when every probe fails.
        let interval = if self.probe.is_none() && self.misses >= 3 {
            Duration::from_secs(15)
        } else {
            Duration::from_millis(1_800)
        };
        if self.pending.is_none() && self.sent.is_none_or(|t| t.elapsed() >= interval) {
            self.sent = Some(Instant::now());
            let want_relay = matches!(net.mode.as_str(), "relay" | "auto")
                && (self.probe.is_none()
                    || matches!(self.probe, Some(Probe::RelayTls(_) | Probe::RelayIcmp(_))));
            let allow_spawn = want_relay && self.allow_relay_spawn(&net);
            if allow_spawn {
                self.relay_checked = Some(Instant::now());
            }
            let (ip, probe, connect_ms, gen) = (self.ip, self.probe, logs.connect_ms, self.gen);
            let app = app.clone();
            let (tx, rx) = mpsc::channel();
            // Never wait on the HUD message loop, log tail or input handling.
            if std::thread::Builder::new()
                .spawn(move || {
                    let peers = if probe.is_none() {
                        discover_process_tcp_peers(Target::Player.exe(), ip)
                    } else {
                        Vec::new()
                    };
                    let relay_endpoint = want_relay
                        .then(|| resolve_relay_endpoint(&app, &net, allow_spawn))
                        .flatten();
                    let _ = tx.send(probe_once_with_relay(
                        ip,
                        probe,
                        connect_ms,
                        &peers,
                        relay_endpoint.as_ref().map(|e| e.proxy_url.as_str()),
                    ));
                    activity::wake();
                })
                .is_ok()
            {
                self.pending = Some((gen, rx));
            }
        }
        logs.ping = self.last;
        logs.expire(chrono::Utc::now().timestamp_millis());
        logs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_echo_does_not_clear_a_fresh_sample_or_extend_its_lifetime() {
        let mut ping = ServerPing::new(Ipv4Addr::LOCALHOST);
        for reply in [Some((Probe::DirectIcmp(Ipv4Addr::LOCALHOST), 1000, 57)), None] {
            let (tx, rx) = mpsc::channel();
            ping.pending = Some((ping.gen, rx));
            tx.send(reply).unwrap();
            ping.collect();
        }
        let mut logs = Metrics::default();
        logs.ping = ping.last;
        assert_eq!(logs.values(5000).1, Some(57));
        assert_eq!(logs.values(6001).1, None);
        assert_eq!(ping.misses, 1);
        assert_eq!(ping.probe, Some(Probe::DirectIcmp(Ipv4Addr::LOCALHOST)));
        // A second consecutive miss clears the locked probe so discovery retries.
        let (tx, rx) = mpsc::channel();
        ping.pending = Some((ping.gen, rx));
        tx.send(None).unwrap();
        ping.collect();
        assert_eq!(ping.probe, None);
        assert_eq!(ping.misses, 1);
    }

    #[test]
    fn relay_candidates_prefer_tunnel_and_network_switch_invalidates_stale_probe() {
        let udmux: Ipv4Addr = "128.116.33.33".parse().unwrap();
        let edge: Ipv4Addr = "128.116.33.3".parse().unwrap();
        let discovered: Ipv4Addr = "128.116.33.7".parse().unwrap();
        let unrelated_cdn: Ipv4Addr = "104.16.1.1".parse().unwrap();
        assert_eq!(
            rank_discovered_peers(udmux, &[unrelated_cdn, discovered, discovered]),
            vec![discovered]
        );
        assert_eq!(
            candidates_for_peers(udmux, &[unrelated_cdn, discovered], true),
            vec![
                Probe::RelayTls(discovered),
                Probe::RelayTls(edge),
                Probe::RelayIcmp(discovered),
                Probe::RelayIcmp(edge),
                Probe::RelayIcmp(udmux),
                Probe::PopIcmp(discovered),
                Probe::PopTls(discovered),
                Probe::PopIcmp(edge),
                Probe::PopTls(edge),
                Probe::DirectIcmp(udmux),
            ]
        );
        // Non-128.116 Roblox servers (e.g. 209.206.41.10) still probe via relay TLS & ICMP!
        let alt_server: Ipv4Addr = "209.206.41.10".parse().unwrap();
        let alt_peer: Ipv4Addr = "209.206.41.3".parse().unwrap();
        assert_eq!(
            candidates_for_peers(alt_server, &[alt_peer, unrelated_cdn], true),
            vec![
                Probe::RelayTls(alt_peer),
                Probe::RelayTls(alt_server),
                Probe::RelayIcmp(alt_peer),
                Probe::RelayIcmp(alt_server),
                Probe::DirectIcmp(alt_server),
                Probe::PopIcmp(alt_peer),
                Probe::PopTls(alt_peer),
                Probe::PopTls(alt_server),
            ]
        );
        assert_eq!(
            candidates_for_peers(alt_server, &[], true),
            vec![
                Probe::RelayTls(alt_server),
                Probe::RelayIcmp(alt_server),
                Probe::DirectIcmp(alt_server),
                Probe::PopTls(alt_server),
            ]
        );

        let mut ping = ServerPing::new(udmux);
        let relay_net = crate::relay::NetworkConfig {
            mode: "relay".into(),
            relay_process_name: "RobloxPlayerLauncher.exe".into(),
        };
        let direct_net = crate::relay::NetworkConfig {
            mode: "direct".into(),
            relay_process_name: "RobloxPlayerLauncher.exe".into(),
        };
        ping.sync_network(&direct_net);
        let old_gen = ping.gen;
        let (tx, rx) = mpsc::channel();
        ping.pending = Some((old_gen, rx));
        ping.last = Some((1000, 220));
        ping.probe = Some(Probe::DirectIcmp(udmux));

        ping.sync_network(&relay_net);
        assert_ne!(ping.gen, old_gen);
        assert!(ping.probe.is_none());
        assert!(ping.last.is_none());
        assert!(ping.pending.is_none());
        assert!(ping.allow_relay_spawn(&relay_net));

        // Even if a stale result arrives with the previous generation, collect() ignores it.
        let _ = tx.send(Some((Probe::DirectIcmp(udmux), 2000, 220)));
        ping.collect();
        assert!(ping.last.is_none());
    }

    #[test]
    fn relay_probe_validates_loopback_and_parses_worker_rtt_response() {
        assert!(parse_relay_proxy("http://flowstrap:tok@127.0.0.1:12345").is_some());
        assert!(parse_relay_proxy("https://flowstrap:tok@127.0.0.1:12345").is_none());
        assert!(parse_relay_proxy("http://flowstrap:tok@example.com:12345").is_none());
        assert!(parse_relay_proxy("http://@127.0.0.1:12345").is_none());
        assert!(parse_relay_proxy("http://flowstrap:tok@127.0.0.1:0").is_none());

        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let expected_auth = format!("Basic {}", B64.encode("flowstrap:secret"));
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 512];
            let n = sock.read(&mut req).unwrap();
            let head = std::str::from_utf8(&req[..n]).unwrap();
            assert!(head.starts_with("PROBE 209.206.41.10 tls 443 HTTP/1.1\r\n"));
            assert!(head.contains(&format!("Proxy-Authorization: {expected_auth}\r\n")));
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n42")
                .unwrap();

            let (mut sock2, _) = listener.accept().unwrap();
            let mut req2 = [0u8; 512];
            let n2 = sock2.read(&mut req2).unwrap();
            let head2 = std::str::from_utf8(&req2[..n2]).unwrap();
            assert!(head2.starts_with("PROBE 209.206.41.10 icmp 146 HTTP/1.1\r\n"));
            sock2
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();

            let (mut sock3, _) = listener.accept().unwrap();
            let mut req3 = [0u8; 512];
            let _ = sock3.read(&mut req3).unwrap();
            sock3
                .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nConnection: close\r\n\r\n")
                .unwrap();
        });

        let proxy_url = format!("http://flowstrap:secret@127.0.0.1:{}", addr.port());
        let target_ip: Ipv4Addr = "209.206.41.10".parse().unwrap();
        assert_eq!(
            relay_probe(&proxy_url, target_ip, "tls", 443, Duration::from_secs(1)),
            Some(42)
        );
        assert_eq!(
            relay_probe(&proxy_url, target_ip, "icmp", 146, Duration::from_secs(1)),
            None
        );
        assert_eq!(
            relay_probe(&proxy_url, target_ip, "tls", 443, Duration::from_secs(1)),
            None
        );
        server.join().unwrap();
    }

    #[test]
    fn roblox_udmux_falls_back_to_same_pop_edge_only_within_as22697() {
        let udmux: Ipv4Addr = "128.116.33.33".parse().unwrap();
        let edge: Ipv4Addr = "128.116.33.3".parse().unwrap();
        assert_eq!(roblox_edge(udmux), Some(edge));
        assert_eq!(
            candidates(udmux),
            vec![
                Probe::PopIcmp(edge),
                Probe::PopTls(edge),
                Probe::DirectIcmp(udmux),
            ]
        );
        assert_eq!(
            candidates(edge),
            vec![Probe::DirectIcmp(edge), Probe::PopTls(edge)]
        );
        for outside in ["128.116.128.33", "128.117.33.33", "1.1.1.1", "10.0.0.1"] {
            let ip: Ipv4Addr = outside.parse().unwrap();
            assert_eq!(roblox_edge(ip), None, "{outside}");
            let expected = if public(ip) {
                vec![Probe::DirectIcmp(ip), Probe::PopTls(ip)]
            } else {
                vec![Probe::DirectIcmp(ip)]
            };
            assert_eq!(candidates(ip), expected, "{outside}");
        }
    }

    #[test]
    fn synthetic_zero_ms_tun_icmp_replies_are_rejected_on_public_ips() {
        let edge: Ipv4Addr = "128.116.33.3".parse().unwrap();
        assert_eq!(accept_icmp_rtt(edge, 0, None), None);
        assert_eq!(accept_icmp_rtt(edge, 1, Some(146)), None);
        assert_eq!(accept_icmp_rtt(edge, 1, Some(8)), Some(1));
        assert_eq!(accept_icmp_rtt(edge, 1, None), Some(1));
        assert_eq!(accept_icmp_rtt(edge, 66, Some(146)), Some(66));
        assert_eq!(accept_icmp_rtt(Ipv4Addr::LOCALHOST, 0, None), Some(1));
    }

    #[test]
    fn tls_probe_measures_server_hello_rtt_and_rejects_non_server_hello() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for reply in [
                [0x16, 0x03, 0x03, 0x00, 0x04, 0x02], // ServerHello
                [0x15, 0x03, 0x03, 0x00, 0x02, 0x02], // Alert
            ] {
                let (mut sock, _) = listener.accept().unwrap();
                let mut req = [0u8; 256];
                let n = sock.read(&mut req).unwrap();
                assert!(n > 40 && req[0] == 0x16 && req[5] == 0x01);
                std::thread::sleep(Duration::from_millis(20));
                sock.write_all(&reply).unwrap();
            }
        });
        let measured = tls_rtt(
            addr,
            ROBLOX_EDGE_HOST,
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        assert!(measured.is_some_and(|ms| (15..500).contains(&ms)), "{measured:?}");
        assert_eq!(
            tls_rtt(
                addr,
                ROBLOX_EDGE_HOST,
                Duration::from_secs(1),
                Duration::from_secs(1),
            ),
            None
        );
        server.join().unwrap();
    }

    #[test]
    fn no_probes_to_local_reserved_or_multicast_targets() {
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.1.1",
            "127.0.0.1",
            "169.254.1.1",
            "172.16.0.2",
            "192.168.0.1",
            "198.19.1.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        assert!(public("128.116.0.1".parse().unwrap()));
    }

    #[test]
    #[ignore = "requires Windows ICMP loopback"]
    fn windows_echo_returns_a_measured_rtt() {
        assert!(echo(Ipv4Addr::LOCALHOST).is_some());
    }

    #[test]
    #[ignore = "requires live Roblox PoP network access"]
    fn live_roblox_udmux_resolves_to_same_pop_edge_rtt() {
        let udmux: Ipv4Addr = "128.116.33.33".parse().unwrap();
        let edge: Ipv4Addr = "128.116.33.3".parse().unwrap();
        let (probe, _, rtt) =
            probe_once_with_relay(udmux, None, Some(146), &[], None).expect("expected live PoP RTT");
        assert!(matches!(probe, Probe::PopIcmp(ip) | Probe::PopTls(ip) if ip == edge));
        assert!((2..=2_000).contains(&rtt), "{probe:?} {rtt}ms");
        let tls =
            measure(Probe::PopTls(edge), Some(146), false, None).expect("expected live TLS RTT");
        assert!((2..=2_000).contains(&tls), "tls {tls}ms");
    }
}
