//! Live RTT measurement to the confirmed game endpoint when the Player log has
//! no ping. Falls back to the same-/24 Roblox PoP edge VIP (ICMP, then minimal
//! TLS ClientHello -> ServerHello) when UDMUX drops ICMP or a local TUN fakes
//! 0 ms replies. The target and pending reply die with the room.
use super::{activity, lock, native, AppHandle, Manager, Metrics, Overlay, Target};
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
    Foundation::INVALID_HANDLE_VALUE, NetworkManagement::IpHelper::*,
    UI::WindowsAndMessaging::GetForegroundWindow,
};

const ROBLOX_EDGE_HOST: &str = "roblox.com";
const ROBLOX_EDGE_PORT: u16 = 443;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    DirectIcmp(Ipv4Addr),
    PopIcmp(Ipv4Addr),
    PopTls(Ipv4Addr),
}

fn public(ip: Ipv4Addr) -> bool {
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

// Roblox AS22697 (128.116.0.0/17) assigns each active PoP /24 both UDMUX game
// relays (which drop ICMP/TCP) and a unicast *.roblox.com edge VIP at .3.
fn roblox_edge(ip: Ipv4Addr) -> Option<Ipv4Addr> {
    let [128, 116, c, _] = ip.octets() else {
        return None;
    };
    (c < 128).then(|| Ipv4Addr::new(128, 116, c, 3))
}

fn candidates(ip: Ipv4Addr) -> Vec<Probe> {
    let mut list = vec![Probe::DirectIcmp(ip)];
    if let Some(edge) = roblox_edge(ip) {
        if edge != ip {
            list.push(Probe::PopIcmp(edge));
        }
        list.push(Probe::PopTls(edge));
    }
    list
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

fn echo_timeout(ip: Ipv4Addr, timeout_ms: u32, connect_ms: Option<u16>) -> Option<u16> {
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

// Measures ClientHello -> ServerHello RTT rather than TCP connect() so local
// TUN proxies that synthesize instant SYN-ACK still report real end-to-end RTT.
fn tls_rtt(addr: SocketAddr, host: &str, connect_timeout: Duration, io_timeout: Duration) -> Option<u16> {
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout).ok()?;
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
    let is_public = match addr.ip() {
        IpAddr::V4(v4) => public(v4),
        IpAddr::V6(_) => true,
    };
    if is_public && elapsed == 0 {
        return None;
    }
    u16::try_from(elapsed.max(1)).ok().filter(|&ms| ms <= 9_999)
}

fn measure(probe: Probe, connect_ms: Option<u16>, fast_direct: bool) -> Option<u16> {
    match probe {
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

fn probe_once(
    ip: Ipv4Addr,
    preferred: Option<Probe>,
    connect_ms: Option<u16>,
) -> Option<(Probe, i64, u16)> {
    if let Some(probe) = preferred {
        return measure(probe, connect_ms, false)
            .map(|ms| (probe, chrono::Utc::now().timestamp_millis(), ms));
    }
    let list = candidates(ip);
    let has_fallback = list.len() > 1;
    for probe in list {
        if let Some(ms) = measure(probe, connect_ms, has_fallback) {
            return Some((probe, chrono::Utc::now().timestamp_millis(), ms));
        }
    }
    None
}

pub(crate) struct ServerPing {
    ip: Ipv4Addr,
    probe: Option<Probe>,
    sent: Option<Instant>,
    pending: Option<Receiver<Option<(Probe, i64, u16)>>>,
    last: Option<(i64, u16)>,
    misses: u8,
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
        }
    }

    fn pause(&mut self) {
        self.sent = None;
        self.pending = None;
        self.last = None;
        self.misses = 0;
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
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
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
                    // VPN/TUN toggled mid-game), fall back to full discovery.
                    if self.probe.is_some() && self.misses >= 2 {
                        self.probe = None;
                        self.misses = 1;
                    }
                }
                Err(TryRecvError::Empty) => (),
            }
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
        self.collect();
        // Two 900 ms log ticks normally. Back off when every probe fails.
        let interval = if self.probe.is_none() && self.misses >= 3 {
            Duration::from_secs(15)
        } else {
            Duration::from_millis(1_800)
        };
        if self.pending.is_none() && self.sent.is_none_or(|t| t.elapsed() >= interval) {
            self.sent = Some(Instant::now());
            let (ip, probe, connect_ms) = (self.ip, self.probe, logs.connect_ms);
            let (tx, rx) = mpsc::channel();
            // Never wait on the HUD message loop, log tail or input handling.
            if std::thread::Builder::new()
                .spawn(move || {
                    let _ = tx.send(probe_once(ip, probe, connect_ms));
                })
                .is_ok()
            {
                self.pending = Some(rx);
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
            ping.pending = Some(rx);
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
        ping.pending = Some(rx);
        tx.send(None).unwrap();
        ping.collect();
        assert_eq!(ping.probe, None);
        assert_eq!(ping.misses, 1);
    }

    #[test]
    fn roblox_udmux_falls_back_to_same_pop_edge_only_within_as22697() {
        let udmux: Ipv4Addr = "128.116.33.33".parse().unwrap();
        let edge: Ipv4Addr = "128.116.33.3".parse().unwrap();
        assert_eq!(roblox_edge(udmux), Some(edge));
        assert_eq!(
            candidates(udmux),
            vec![
                Probe::DirectIcmp(udmux),
                Probe::PopIcmp(edge),
                Probe::PopTls(edge),
            ]
        );
        assert_eq!(
            candidates(edge),
            vec![Probe::DirectIcmp(edge), Probe::PopTls(edge)]
        );
        for outside in ["128.116.128.33", "128.117.33.33", "1.1.1.1", "10.0.0.1"] {
            let ip: Ipv4Addr = outside.parse().unwrap();
            assert_eq!(roblox_edge(ip), None, "{outside}");
            assert_eq!(candidates(ip), vec![Probe::DirectIcmp(ip)], "{outside}");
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
        let (probe, _, rtt) = probe_once(udmux, None, Some(146)).expect("expected live PoP RTT");
        assert!(matches!(probe, Probe::PopIcmp(ip) | Probe::PopTls(ip) if ip == edge));
        assert!((2..=2_000).contains(&rtt), "{probe:?} {rtt}ms");
        let tls = measure(Probe::PopTls(edge), Some(146), false).expect("expected live TLS RTT");
        assert!((2..=2_000).contains(&tls), "tls {tls}ms");
    }
}
