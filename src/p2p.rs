//! Peer-to-peer transport for OpenCraft multiplayer: UDP hole punching + QUIC.
//!
//! Both sides bind a UDP socket, learn their public mapping with STUN, swap
//! candidates through the signalling server and send punch datagrams at each
//! other while the guest opens a QUIC connection. The host's QUIC certificate
//! is self-signed; its SHA-256 fingerprint travels in the (server-relayed)
//! offer and the guest pins it. Every Minecraft TCP connection becomes one
//! bidirectional QUIC stream that starts with the room secret.

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{Connection, Endpoint, TransportConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::Digest;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ALPN: &[u8] = b"ocl-p2p/1";
const PUNCH: &[u8] = b"\x00OCLPUNCH";

/// Public STUN servers tried in addition to the OpenCraft server itself.
const STUN_SERVERS: &[&str] = &["stun.miwifi.com:3478", "stun.qq.com:3478", "stun.cloudflare.com:3478", "stun.l.google.com:19302"];

pub fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("ocl-p2p").enable_all().build().expect("tokio runtime"))
}

#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn transport() -> Arc<TransportConfig> {
    let mut t = TransportConfig::default();
    t.keep_alive_interval(Some(Duration::from_secs(4)));
    t.max_idle_timeout(Some(Duration::from_secs(30).try_into().unwrap()));
    t.max_concurrent_bidi_streams(64u32.into());
    Arc::new(t)
}

/* ---------------- STUN ---------------- */

fn stun_request() -> ([u8; 20], [u8; 12]) {
    let tx: [u8; 12] = rand::random();
    let mut b = [0u8; 20];
    b[0..2].copy_from_slice(&0x0001u16.to_be_bytes());
    b[4..8].copy_from_slice(&0x2112A442u32.to_be_bytes());
    b[8..20].copy_from_slice(&tx);
    (b, tx)
}

/// Parse a STUN Binding success response, returning the mapped IPv4 address.
fn stun_parse(buf: &[u8], tx: &[u8; 12]) -> Option<SocketAddr> {
    if buf.len() < 20 || buf[0..2] != [0x01, 0x01] || buf[4..8] != 0x2112A442u32.to_be_bytes() || &buf[8..20] != tx {
        return None;
    }
    let len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    let attrs = buf.get(20..20 + len)?;
    let mut i = 0;
    let mut mapped = None;
    while i + 4 <= attrs.len() {
        let t = u16::from_be_bytes([attrs[i], attrs[i + 1]]);
        let l = u16::from_be_bytes([attrs[i + 2], attrs[i + 3]]) as usize;
        let v = attrs.get(i + 4..i + 4 + l)?;
        if (t == 0x0020 || t == 0x8020 || t == 0x0001) && l >= 8 && v[1] == 0x01 {
            let mut port = u16::from_be_bytes([v[2], v[3]]);
            let mut ip = [v[4], v[5], v[6], v[7]];
            if t != 0x0001 {
                port ^= 0x2112;
                for (k, b) in ip.iter_mut().enumerate() {
                    *b ^= 0x2112A442u32.to_be_bytes()[k];
                }
            }
            let a = SocketAddr::from((Ipv4Addr::from(ip), port));
            if t != 0x0001 {
                return Some(a);
            }
            mapped = Some(a);
        }
        i += 4 + ((l + 3) & !3);
    }
    mapped
}

/// Ask several STUN servers (in parallel, from `sock`) for our public mapping.
fn stun(sock: &UdpSocket, extra: Option<&str>) -> Vec<SocketAddr> {
    let mut servers: Vec<String> = extra.into_iter().map(String::from).collect();
    servers.extend(STUN_SERVERS.iter().map(|s| s.to_string()));
    let mut pending = vec![];
    for a in resolve_all(&servers, Duration::from_millis(1200)) {
        let (req, tx) = stun_request();
        if sock.send_to(&req, a).is_ok() {
            pending.push(tx);
        }
    }
    let mut out: Vec<SocketAddr> = vec![];
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut buf = [0u8; 576];
    while !pending.is_empty() && Instant::now() < deadline {
        let _ = sock.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(10))));
        let Ok((n, _)) = sock.recv_from(&mut buf) else { break };
        if let Some(pos) = pending.iter().position(|tx| stun_parse(&buf[..n], tx).is_some()) {
            let a = stun_parse(&buf[..n], &pending[pos]).unwrap();
            pending.remove(pos);
            if !out.contains(&a) {
                out.push(a);
            }
            // Two answers are enough to tell a cone NAT from a symmetric one.
            if out.len() >= 2 || (out.len() == 1 && pending.len() <= 1) {
                break;
            }
        }
    }
    let _ = sock.set_read_timeout(None);
    if out.len() > 1 {
        log::info!("p2p: symmetric NAT suspected ({out:?}), hole punching may fail");
    }
    out
}

/// Resolve STUN hosts in parallel, waiting at most `wait` in total; slow DNS
/// must not hold up a connection. Results are cached for later sessions.
fn resolve_all(hosts: &[String], wait: Duration) -> Vec<SocketAddr> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, Option<SocketAddr>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    let mut waiting = 0;
    for h in hosts {
        if cache.lock().unwrap().contains_key(h) {
            continue;
        }
        waiting += 1;
        let (h, tx) = (h.clone(), tx.clone());
        std::thread::spawn(move || {
            let a = h.to_socket_addrs().ok().and_then(|mut i| i.find(|a| a.is_ipv4()));
            cache.lock().unwrap().insert(h, a);
            let _ = tx.send(());
        });
    }
    let end = Instant::now() + wait;
    while waiting > 0 && rx.recv_timeout(end.saturating_duration_since(Instant::now())).is_ok() {
        waiting -= 1;
    }
    let c = cache.lock().unwrap();
    hosts.iter().filter_map(|h| c.get(h).copied().flatten()).collect()
}

fn local_ipv4() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("223.5.5.5:53").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// Bind a UDP socket and gather its candidates (LAN address + STUN mappings).
fn gather(stun_extra: Option<&str>) -> std::io::Result<(UdpSocket, Vec<String>)> {
    let sock = UdpSocket::bind("0.0.0.0:0")?;
    let port = sock.local_addr()?.port();
    let mut cands = vec![];
    if let Some(ip) = local_ipv4() {
        cands.push(SocketAddr::from((ip, port)).to_string());
    }
    for a in stun(&sock, stun_extra) {
        let s = a.to_string();
        if !cands.contains(&s) {
            cands.push(s);
        }
    }
    Ok((sock, cands))
}

/// Open our own NAT mapping towards `targets` without touching theirs: the
/// packets carry a small TTL, so they pass our router but expire before the
/// peer's. Otherwise a Linux-style NAT on the other side can record our early
/// packet as an unanswered flow and then remap the peer's port when it punches.
pub fn prime(sock: &UdpSocket, targets: &[SocketAddr]) {
    let old = sock.ttl().unwrap_or(64);
    for _ in 0..3 {
        for ttl in [2u32] {
            if sock.set_ttl(ttl).is_ok() {
                for t in targets {
                    let _ = sock.send_to(PUNCH, t);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = sock.set_ttl(old.max(64));
}

/// Send punch datagrams to `targets` until `stop` is set or `dur` elapses.
fn punch(sock: UdpSocket, targets: Vec<SocketAddr>, stop: Arc<AtomicBool>, dur: Duration) {
    std::thread::spawn(move || {
        let end = Instant::now() + dur;
        let mut n = 0u32;
        while !stop.load(Ordering::SeqCst) && Instant::now() < end {
            for t in &targets {
                let _ = sock.send_to(PUNCH, t);
            }
            n += 1;
            std::thread::sleep(Duration::from_millis(if n < 20 { 100 } else { 400 }));
        }
    });
}

fn wait_for_punch(sock: &UdpSocket, wait: Duration) -> Option<SocketAddr> {
    let end = Instant::now() + wait;
    let mut buf = [0u8; 64];
    let r = loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break None;
        }
        let _ = sock.set_read_timeout(Some(left));
        match sock.recv_from(&mut buf) {
            Ok((n, from)) if &buf[..n] == PUNCH => break Some(from),
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => break None,
            // Windows reports ICMP port-unreachable as ConnectionReset on UDP.
            Err(_) => continue,
        }
    };
    let _ = sock.set_read_timeout(None);
    r
}

fn parse_cands(v: &[String]) -> Vec<SocketAddr> {
    v.iter().filter_map(|s| s.parse().ok()).filter(|a: &SocketAddr| a.is_ipv4()).collect()
}

/* ---------------- TLS ---------------- */

#[derive(Debug)]
struct PinnedCert {
    fp: Vec<u8>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinnedCert {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if sha2::Sha256::digest(end.as_ref()).as_slice() == self.fp.as_slice() {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("房主证书指纹不匹配".into()))
        }
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/* ---------------- host ---------------- */

/// One hole-punched QUIC endpoint the host keeps for a single guest.
pub struct HostSession {
    pub candidates: Vec<String>,
    pub fingerprint: String,
    endpoint: Endpoint,
    punch_sock: UdpSocket,
    stop: Arc<AtomicBool>,
}

impl HostSession {
    /// Bind, gather candidates and start accepting QUIC connections that
    /// present `secret`; their streams are forwarded to 127.0.0.1:`mc_port`.
    pub fn start(secret: String, mc_port: u16, stun_extra: Option<&str>, alive: Arc<AtomicBool>) -> Result<Self, String> {
        let (sock, candidates) = gather(stun_extra).map_err(|e| e.to_string())?;
        let punch_sock = sock.try_clone().map_err(|e| e.to_string())?;
        let ck = rcgen::generate_simple_self_signed(vec!["opencraft".to_string()]).map_err(|e| e.to_string())?;
        let cert = ck.cert.der().clone();
        let fingerprint = hex::encode(sha2::Sha256::digest(cert.as_ref()));
        let key = PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der());
        let mut tls = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .map_err(|e| e.to_string())?;
        tls.alpn_protocols = vec![ALPN.to_vec()];
        let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls).map_err(|e| e.to_string())?));
        cfg.transport_config(transport());
        let _g = rt().enter();
        let endpoint = Endpoint::new(quinn::EndpointConfig::default(), Some(cfg), sock, Arc::new(quinn::TokioRuntime)).map_err(|e| e.to_string())?;
        let ep = endpoint.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        rt().spawn(async move {
            while let Some(inc) = ep.accept().await {
                if !alive.load(Ordering::SeqCst) {
                    break;
                }
                stop2.store(true, Ordering::SeqCst);
                let secret = secret.clone();
                let alive = alive.clone();
                tokio::spawn(async move {
                    let Ok(conn) = inc.await else { return };
                    log::info!("p2p: guest connected from {}", conn.remote_address());
                    while let Ok((send, recv)) = conn.accept_bi().await {
                        let secret = secret.clone();
                        let alive = alive.clone();
                        tokio::spawn(serve_stream(send, recv, secret, mc_port, alive));
                    }
                });
            }
        });
        Ok(HostSession { candidates, fingerprint, endpoint, punch_sock, stop })
    }

    /// The guest answered with its candidates: punch towards them.
    pub fn punch_to(&self, guest: &[String]) {
        if let Ok(s) = self.punch_sock.try_clone() {
            let targets = parse_cands(guest);
            let stop = self.stop.clone();
            // The guest primed its NAT before answering, so full-TTL packets
            // from us get through and open our own mapping at the same time.
            punch(s, targets, stop, Duration::from_secs(12));
        }
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.endpoint.close(0u32.into(), b"bye");
    }
}

impl Drop for HostSession {
    fn drop(&mut self) {
        self.close();
    }
}

async fn serve_stream(mut send: quinn::SendStream, mut recv: quinn::RecvStream, secret: String, mc_port: u16, alive: Arc<AtomicBool>) {
    let mut hdr = vec![0u8; secret.len()];
    let ok = tokio::time::timeout(Duration::from_secs(10), recv.read_exact(&mut hdr)).await.map(|r| r.is_ok()).unwrap_or(false);
    if !ok || sha2::Sha256::digest(&hdr) != sha2::Sha256::digest(secret.as_bytes()) {
        let _ = send.reset(1u32.into());
        return;
    }
    let Ok(tcp) = tokio::net::TcpStream::connect(("127.0.0.1", mc_port)).await else {
        let _ = send.reset(2u32.into());
        return;
    };
    pipe(tcp, send, recv, alive).await;
}

async fn pipe(tcp: tokio::net::TcpStream, mut send: quinn::SendStream, mut recv: quinn::RecvStream, alive: Arc<AtomicBool>) {
    let _ = tcp.set_nodelay(true);
    let (mut tr, mut tw) = tcp.into_split();
    let up = async {
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            match tr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if send.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = send.finish();
    };
    let down = async {
        let _ = tokio::io::copy(&mut recv, &mut tw).await;
        let _ = tw.shutdown().await;
    };
    let watch = async {
        while alive.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    tokio::select! {
        _ = async { tokio::join!(up, down) } => {}
        _ = watch => {}
    }
}

/* ---------------- guest ---------------- */

pub struct GuestLink {
    pub conn: Connection,
    _endpoint: Endpoint,
    pub secret: String,
}

impl GuestLink {
    pub fn rtt_ms(&self) -> u128 {
        self.conn.rtt().as_millis()
    }

    /// Forward one local TCP connection (from Minecraft) over a new QUIC stream.
    pub fn forward(self: &Arc<Self>, client: std::net::TcpStream, alive: Arc<AtomicBool>) -> bool {
        let me = self.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        rt().spawn(async move {
            let opened = async {
                let (mut send, recv) = me.conn.open_bi().await.ok()?;
                send.write_all(me.secret.as_bytes()).await.ok()?;
                Some((send, recv))
            }
            .await;
            let _ = tx.send(opened.is_some());
            let Some((send, recv)) = opened else { return };
            let _ = client.set_nonblocking(true);
            let Ok(tcp) = tokio::net::TcpStream::from_std(client) else { return };
            pipe(tcp, send, recv, alive).await;
        });
        rx.recv_timeout(Duration::from_secs(8)).unwrap_or(false)
    }

    pub fn is_open(&self) -> bool {
        self.conn.close_reason().is_none()
    }
}

/// Guest side, phase 1: bind, gather candidates (to send in the answer) and
/// prime our NAT towards the host's candidates.
pub fn guest_prepare(stun_extra: Option<&str>, host_cands: &[String]) -> std::io::Result<(UdpSocket, Vec<String>)> {
    let (sock, cands) = gather(stun_extra)?;
    prime(&sock, &parse_cands(host_cands));
    Ok((sock, cands))
}

/// Guest side, phase 2: punch and connect to the host. Blocks up to ~10 s.
pub fn guest_connect(sock: UdpSocket, host_cands: &[String], fingerprint: &str, secret: String) -> Result<GuestLink, String> {
    let targets = parse_cands(host_cands);
    if targets.is_empty() {
        return Err("房主没有可用的 UDP 地址".into());
    }
    let fp = hex::decode(fingerprint).map_err(|_| "证书指纹无效".to_string())?;
    // Wait for the host's punch to arrive before sending full-TTL packets:
    // if ours reached the host's NAT first, a Linux-style NAT could record
    // them as an unanswered flow and remap the host's port.
    let mut targets = targets;
    if let Some(from) = wait_for_punch(&sock, Duration::from_millis(2500)) {
        log::info!("p2p: punch from host at {from}");
        targets.retain(|t| *t != from);
        targets.insert(0, from);
    }
    let stop = Arc::new(AtomicBool::new(false));
    punch(sock.try_clone().map_err(|e| e.to_string())?, targets.clone(), stop.clone(), Duration::from_secs(12));
    let mut tls = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCert { fp, provider: provider() }))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut cfg = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls).map_err(|e| e.to_string())?));
    cfg.transport_config(transport());
    let endpoint = {
        let _g = rt().enter();
        let mut ep = Endpoint::new(quinn::EndpointConfig::default(), None, sock, Arc::new(quinn::TokioRuntime)).map_err(|e| e.to_string())?;
        ep.set_default_client_config(cfg);
        ep
    };
    let ep = endpoint.clone();
    let r = rt().block_on(async move {
        let mut set = tokio::task::JoinSet::new();
        for (i, t) in targets.into_iter().enumerate() {
            let ep = ep.clone();
            set.spawn(async move {
                // Stagger slightly so LAN candidates (listed first) win ties.
                tokio::time::sleep(Duration::from_millis(30 * i as u64)).await;
                let c = ep.connect(t, "opencraft").map_err(|e| e.to_string())?;
                tokio::time::timeout(Duration::from_secs(10), c).await.map_err(|_| "超时".to_string())?.map_err(|e| e.to_string())
            });
        }
        let mut last = "打洞失败".to_string();
        while let Some(r) = set.join_next().await {
            match r {
                Ok(Ok(conn)) => {
                    set.abort_all();
                    return Ok(conn);
                }
                Ok(Err(e)) => last = e,
                Err(_) => {}
            }
        }
        Err(last)
    });
    stop.store(true, Ordering::SeqCst);
    let conn = r?;
    log::info!("p2p: connected to host at {} (rtt {} ms)", conn.remote_address(), conn.rtt().as_millis());
    Ok(GuestLink { conn, _endpoint: endpoint, secret })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stun_roundtrip_parse() {
        let (req, tx) = stun_request();
        assert_eq!(&req[8..20], &tx);
        // Build a fake XOR-MAPPED-ADDRESS response for 1.2.3.4:5678
        let mut r = vec![0x01, 0x01, 0, 12];
        r.extend_from_slice(&0x2112A442u32.to_be_bytes());
        r.extend_from_slice(&tx);
        r.extend_from_slice(&[0x00, 0x20, 0, 8, 0, 1]);
        r.extend_from_slice(&(5678u16 ^ 0x2112).to_be_bytes());
        for (k, b) in [1u8, 2, 3, 4].iter().enumerate() {
            r.push(b ^ 0x2112A442u32.to_be_bytes()[k]);
        }
        assert_eq!(stun_parse(&r, &tx), Some("1.2.3.4:5678".parse().unwrap()));
    }

    /// Full host/guest exchange over loopback: QUIC + secret + TCP forwarding.
    #[test]
    fn loopback_tunnel() {
        use std::io::{Read, Write};
        let _ = rustls::crypto::CryptoProvider::install_default((*provider()).clone());
        let echo = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mc_port = echo.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in echo.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut s = s;
                    let mut b = [0u8; 1024];
                    while let Ok(n) = s.read(&mut b) {
                        if n == 0 || s.write_all(&b[..n]).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        let alive = Arc::new(AtomicBool::new(true));
        let secret = "s3cret-token".to_string();
        // Loopback only: skip STUN by building the session's candidates by hand.
        let host = HostSession::start(secret.clone(), mc_port, Some("127.0.0.1:9"), alive.clone()).unwrap();
        let port: u16 = host.endpoint.local_addr().unwrap().port();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let link = Arc::new(guest_connect(sock, &[format!("127.0.0.1:{port}")], &host.fingerprint, secret).unwrap());
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let lp = l.local_addr().unwrap().port();
        let l2 = link.clone();
        let a2 = alive.clone();
        std::thread::spawn(move || {
            let (c, _) = l.accept().unwrap();
            assert!(l2.forward(c, a2));
        });
        let mut c = std::net::TcpStream::connect(("127.0.0.1", lp)).unwrap();
        c.write_all(b"ping over quic").unwrap();
        let mut b = [0u8; 14];
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        c.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"ping over quic");
        // A wrong fingerprint must be rejected.
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(guest_connect(sock, &[format!("127.0.0.1:{port}")], &"00".repeat(32), "x".into()).is_err());
    }
}
