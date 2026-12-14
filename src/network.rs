//! OpenCraft network service (client): lobby chat, rooms, P2P with relay fallback.
//!
//! Opt-in: nothing connects until the user enables the service and accepts the
//! terms. Protocol-compatible with `server/` (Node.js signalling/relay server).
//!
//! host  opens a world to LAN (port detected from Minecraft's LAN broadcast)
//!       and creates a room; a tunnel listener accepts authenticated TCP
//!       connections and forwards them to the world.
//! guest joins with a room code, probes the host's direct candidates and falls
//!       back to the relay. A local proxy is announced on the LAN multicast
//!       group so the world shows up in Minecraft's multiplayer list.

use crate::core::{accounts, config, toast, ToastKind};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// Bumped when the terms change; users accept again. v2: accounts / sign-in.
pub const TERMS_VERSION: u32 = 2;
const LAN_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
const LAN_PORT: u16 = 4445;
const HANDSHAKE: &str = "OCL1";

#[derive(Default, Clone)]
pub struct State {
    pub status: String, // off | connecting | online | error
    pub id: String,
    pub nick: String,
    pub addr: String,
    pub motd: String,
    pub online: u64,
    pub error: Option<String>,
    pub room: Option<Value>,
    pub role: Option<String>,
    pub lan_worlds: Vec<(u16, String, Instant)>,
    pub link: Option<String>,
    pub local_port: Option<u16>,
    pub lobby: Vec<Value>,
    pub room_chat: Vec<Value>,
    pub rooms: Vec<Value>,
}

struct Net {
    state: Mutex<State>,
    out: Mutex<Option<Sender<String>>>,
    stop: AtomicBool,
    relay_waiters: Mutex<HashMap<u64, Sender<Value>>>,
    host: Mutex<Option<Host>>,
    guest: Mutex<Option<Arc<Guest>>>,
    lan_watch: AtomicBool,
    gen: AtomicU64,
}

struct Host {
    port: u16,
    secret: String,
    tunnel_port: u16,
    alive: Arc<AtomicBool>,
    /// Hole-punched QUIC endpoints, one per guest.
    p2p: Arc<Mutex<HashMap<String, crate::p2p::HostSession>>>,
}

struct Guest {
    host_id: String,
    secret: String,
    direct: Mutex<Option<SocketAddr>>,
    quic: Mutex<Option<Arc<crate::p2p::GuestLink>>>,
    /// True while UDP hole punching is still in progress.
    punching: AtomicBool,
    alive: Arc<AtomicBool>,
    req: AtomicU64,
}

fn net() -> &'static Net {
    static N: OnceLock<Net> = OnceLock::new();
    N.get_or_init(|| Net {
        state: Mutex::new(State { status: "off".into(), ..Default::default() }),
        out: Mutex::new(None),
        stop: AtomicBool::new(false),
        relay_waiters: Mutex::new(HashMap::new()),
        host: Mutex::new(None),
        guest: Mutex::new(None),
        lan_watch: AtomicBool::new(false),
        gen: AtomicU64::new(0),
    })
}

pub fn state() -> State {
    net().state.lock().unwrap().clone()
}

fn repaint() {
    crate::core::request_repaint();
}

fn server_url() -> Result<String, String> {
    let u = config::get().network.server.trim().to_string();
    if u.is_empty() {
        return Err("未设置联机服务器地址".into());
    }
    if !(u.starts_with("ws://") || u.starts_with("wss://")) {
        return Err("服务器地址必须以 ws:// 或 wss:// 开头".into());
    }
    Ok(if u.trim_end_matches('/').ends_with("/ws") { u } else { format!("{}/ws", u.trim_end_matches('/')) })
}

fn relay_url(sid: &str, key: &str) -> Result<String, String> {
    let s = server_url()?;
    let base = s.trim_end_matches('/').trim_end_matches("/ws");
    Ok(format!("{base}/relay/{sid}?k={}", crate::core::net::url_encode(key)))
}

/// The OpenCraft server also answers STUN on its port (UDP).
fn stun_extra() -> Option<String> {
    let u = url::Url::parse(&server_url().ok()?).ok()?;
    let port = u.port_or_known_default()?;
    Some(format!("{}:{port}", u.host_str()?))
}

fn nick() -> String {
    let n = config::get().network.nickname;
    if !n.is_empty() {
        return n;
    }
    accounts::selected().map(|a| a.name).unwrap_or_else(|| "Player".into())
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn ws_connect(url: &str) -> Result<Ws, String> {
    let (ws, _) = tungstenite::connect(url).map_err(|e| e.to_string())?;
    Ok(ws)
}

fn set_timeout(ws: &mut Ws, d: Duration) {
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(d));
            let _ = s.set_nodelay(true);
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.get_mut().set_read_timeout(Some(d));
            let _ = s.get_mut().set_nodelay(true);
        }
        _ => {}
    }
}

fn is_timeout(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if io.kind() == ErrorKind::WouldBlock || io.kind() == ErrorKind::TimedOut)
}

pub fn send(msg: Value) -> Result<(), String> {
    match net().out.lock().unwrap().as_ref() {
        Some(tx) => tx.send(msg.to_string()).map_err(|_| "未连接".to_string()),
        None => Err("未连接到联机服务".into()),
    }
}

pub fn can_connect() -> bool {
    let n = config::get().network;
    n.enabled && n.accepted_terms >= TERMS_VERSION && !n.token.is_empty()
}

const LOGIN_EXPIRED: &str = "__login_expired__";

/// Start (or restart) the control connection with automatic reconnects.
pub fn connect() {
    if !can_connect() {
        return;
    }
    let n = net();
    let gen = n.gen.fetch_add(1, Ordering::SeqCst) + 1;
    n.stop.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut backoff = 1u64;
        loop {
            if net().gen.load(Ordering::SeqCst) != gen || net().stop.load(Ordering::SeqCst) || !can_connect() {
                break;
            }
            {
                let mut s = net().state.lock().unwrap();
                s.status = "connecting".into();
                s.error = None;
            }
            repaint();
            let r = run_connection(gen);
            teardown_room();
            if r.as_ref().err().map(|e| e == LOGIN_EXPIRED).unwrap_or(false) {
                crate::ocauth::clear();
                let mut s = net().state.lock().unwrap();
                s.status = "error".into();
                s.error = Some("登录已失效，请重新登录".into());
                s.room = None;
                s.role = None;
                *net().out.lock().unwrap() = None;
                repaint();
                break;
            }
            {
                let mut s = net().state.lock().unwrap();
                s.room = None;
                s.role = None;
                if net().stop.load(Ordering::SeqCst) {
                    s.status = "off".into();
                } else {
                    s.status = "error".into();
                    s.error = Some(r.err().unwrap_or_else(|| "连接已断开".into()));
                }
            }
            *net().out.lock().unwrap() = None;
            repaint();
            if net().stop.load(Ordering::SeqCst) || net().gen.load(Ordering::SeqCst) != gen {
                break;
            }
            for _ in 0..backoff * 10 {
                std::thread::sleep(Duration::from_millis(100));
                if net().stop.load(Ordering::SeqCst) {
                    break;
                }
            }
            backoff = (backoff * 2).min(60);
        }
    });
}

pub fn disconnect() {
    let n = net();
    n.stop.store(true, Ordering::SeqCst);
    n.gen.fetch_add(1, Ordering::SeqCst);
    *n.out.lock().unwrap() = None;
    teardown_room();
    let mut s = n.state.lock().unwrap();
    s.status = "off".into();
    s.room = None;
    s.role = None;
    repaint();
}

fn run_connection(gen: u64) -> Result<(), String> {
    let url = server_url()?;
    let mut ws = ws_connect(&url)?;
    let token = config::get().network.token;
    ws.send(Message::text(json!({"t": "hello", "v": 2, "token": token, "nick": nick(), "client": format!("ocl-rs/{}", crate::core::VERSION)}).to_string())).map_err(|e| e.to_string())?;
    set_timeout(&mut ws, Duration::from_millis(50));
    let (tx, rx): (Sender<String>, Receiver<String>) = channel();
    *net().out.lock().unwrap() = Some(tx);
    let mut last_ping = Instant::now();
    loop {
        if net().gen.load(Ordering::SeqCst) != gen || net().stop.load(Ordering::SeqCst) {
            let _ = ws.close(None);
            return Ok(());
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                if let Ok(m) = serde_json::from_str::<Value>(t.as_str()) {
                    on_message(m);
                }
            }
            Ok(Message::Close(Some(c))) if u16::from(c.code) == 4003 => return Err(LOGIN_EXPIRED.into()),
            Ok(Message::Close(c)) => return Err(c.map(|c| c.reason.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "服务器关闭了连接".into())),
            Ok(_) => {}
            Err(e) if is_timeout(&e) => {}
            Err(e) => return Err(e.to_string()),
        }
        while let Ok(m) = rx.try_recv() {
            ws.send(Message::text(m)).map_err(|e| e.to_string())?;
        }
        if last_ping.elapsed() > Duration::from_secs(25) {
            last_ping = Instant::now();
            ws.send(Message::text(r#"{"t":"ping"}"#)).map_err(|e| e.to_string())?;
        }
    }
}

fn on_message(m: Value) {
    let n = net();
    let t = m["t"].as_str().unwrap_or("");
    match t {
        "welcome" => {
            let mut s = n.state.lock().unwrap();
            s.status = "online".into();
            s.id = m["id"].as_str().unwrap_or("").into();
            s.nick = m["nick"].as_str().unwrap_or("").into();
            s.addr = m["addr"].as_str().unwrap_or("").into();
            s.motd = m["motd"].as_str().unwrap_or("").into();
            s.online = m["online"].as_u64().unwrap_or(0);
            s.error = None;
            s.lobby = m["history"].as_array().cloned().unwrap_or_default();
        }
        "chat" => {
            let mut s = n.state.lock().unwrap();
            let list = if m["room"].is_null() { &mut s.lobby } else { &mut s.room_chat };
            list.push(m.clone());
            if list.len() > 200 {
                list.remove(0);
            }
        }
        "online" => n.state.lock().unwrap().online = m["online"].as_u64().unwrap_or(0),
        "room:created" => {
            let mut s = n.state.lock().unwrap();
            s.room = Some(m["room"].clone());
            s.role = Some("host".into());
            s.room_chat.clear();
        }
        "room:joined" => {
            let mut s = n.state.lock().unwrap();
            s.room = Some(m["room"].clone());
            s.role = Some("guest".into());
            s.room_chat.clear();
            s.link = Some("connecting".into());
        }
        "room:updated" => n.state.lock().unwrap().room = Some(m["room"].clone()),
        "room:peer" => {
            n.state.lock().unwrap().room = Some(m["room"].clone());
            toast(format!("{} 加入了房间", m["peer"]["nick"].as_str().unwrap_or("?")), ToastKind::Info);
            if let Some(id) = m["peer"]["id"].as_str() {
                let id = id.to_string();
                std::thread::spawn(move || offer_to(&id));
            }
        }
        "room:peer-left" => {
            if let (Some(h), Some(pid)) = (n.host.lock().unwrap().as_ref(), m["peer"]["id"].as_str()) {
                h.p2p.lock().unwrap().remove(pid);
            }
            let mut s = n.state.lock().unwrap();
            let pid = m["peer"]["id"].clone();
            if let Some(Value::Array(mem)) = s.room.as_mut().and_then(|r| r.get_mut("members")) {
                mem.retain(|p| p["id"] != pid);
            }
        }
        "room:closed" | "room:left" => {
            if t == "room:closed" && n.state.lock().unwrap().role.as_deref() == Some("guest") {
                toast("房主关闭了房间", ToastKind::Warn);
            }
            teardown_room();
            let mut s = n.state.lock().unwrap();
            s.room = None;
            s.role = None;
        }
        "room:list" => n.state.lock().unwrap().rooms = m["rooms"].as_array().cloned().unwrap_or_default(),
        "signal" => {
            if m["data"]["kind"] == "answer" {
                // A guest sent its UDP candidates: start punching towards it.
                let from = m["from"]["id"].as_str().unwrap_or("");
                let udp: Vec<String> = m["data"]["udp"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                if let Some(h) = n.host.lock().unwrap().as_ref() {
                    if let Some(sess) = h.p2p.lock().unwrap().get(from) {
                        sess.punch_to(&udp);
                    }
                }
            }
            if m["data"]["kind"] == "offer" && n.state.lock().unwrap().role.as_deref() == Some("guest") {
                let from = m["from"]["id"].as_str().unwrap_or("").to_string();
                let data = m["data"].clone();
                std::thread::spawn(move || start_guest(from, data));
            }
        }
        "relay:incoming" => {
            let (sid, key) = (m["sid"].as_str().unwrap_or("").to_string(), m["key"].as_str().unwrap_or("").to_string());
            std::thread::spawn(move || accept_relay(&sid, &key));
        }
        "relay:ready" | "error" => {
            if let Some(req) = m["req"].as_u64() {
                if let Some(tx) = n.relay_waiters.lock().unwrap().remove(&req) {
                    let _ = tx.send(m.clone());
                }
            }
            if t == "error" {
                let code = m["code"].as_str().unwrap_or("ERROR");
                let msg = match code {
                    "ROOM_NOT_FOUND" => "房间不存在",
                    "ROOM_PASSWORD" => "房间密码错误",
                    "ROOM_FULL" => "房间已满",
                    "RATE_LIMIT" => "发言太频繁，请稍后再试",
                    "RELAY_FULL" => "中继服务器繁忙",
                    "NOT_IN_ROOM" => "你不在房间中",
                    c => c,
                };
                toast(format!("联机服务：{msg}"), ToastKind::Error);
            }
        }
        _ => {}
    }
    repaint();
}

/* ---------------- LAN world detection (host side) ---------------- */
fn multicast_socket(bind_port: u16) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    let _ = s.set_reuse_port(true);
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, bind_port)).into())?;
    Ok(s.into())
}

pub fn start_lan_watch() {
    if net().lan_watch.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let sock = match multicast_socket(LAN_PORT) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("LAN watch failed: {e}");
                net().lan_watch.store(false, Ordering::SeqCst);
                return;
            }
        };
        let _ = sock.join_multicast_v4(&LAN_GROUP, &Ipv4Addr::UNSPECIFIED);
        let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
        let re_motd = regex::Regex::new(r"\[MOTD\](.*?)\[/MOTD\]").unwrap();
        let re_ad = regex::Regex::new(r"\[AD\](\d+)\[/AD\]").unwrap();
        let mut buf = [0u8; 1024];
        while net().lan_watch.load(Ordering::SeqCst) {
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                let s = String::from_utf8_lossy(&buf[..n]).to_string();
                let motd = re_motd.captures(&s).map(|c| c[1].to_string()).unwrap_or_default();
                let port: u16 = re_ad.captures(&s).and_then(|c| c[1].parse().ok()).unwrap_or(0);
                if port == 0 || motd.contains("[OpenCraft]") || !is_local(from.ip()) {
                    continue;
                }
                let mut st = net().state.lock().unwrap();
                let clean = regex::Regex::new("§.").unwrap().replace_all(&motd, "").to_string();
                if let Some(w) = st.lan_worlds.iter_mut().find(|w| w.0 == port) {
                    w.2 = Instant::now();
                } else {
                    st.lan_worlds.push((port, clean, Instant::now()));
                    repaint();
                }
            }
            let mut st = net().state.lock().unwrap();
            let before = st.lan_worlds.len();
            st.lan_worlds.retain(|w| w.2.elapsed() < Duration::from_secs(6));
            if st.lan_worlds.len() != before {
                repaint();
            }
        }
    });
}

pub fn stop_lan_watch() {
    net().lan_watch.store(false, Ordering::SeqCst);
    net().state.lock().unwrap().lan_worlds.clear();
}

fn primary_ipv4() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V4(a) => Some(*a.ip()),
        _ => None,
    }
}

fn primary_ipv6() -> Option<std::net::Ipv6Addr> {
    let s = UdpSocket::bind("[::]:0").ok()?;
    s.connect("[2001:4860:4860::8888]:80").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V6(a) if !a.ip().is_loopback() && (a.ip().segments()[0] & 0xe000) == 0x2000 => Some(*a.ip()),
        _ => None,
    }
}

fn is_local(ip: std::net::IpAddr) -> bool {
    ip.is_loopback() || primary_ipv4().map(|p| std::net::IpAddr::V4(p) == ip).unwrap_or(false)
}

/* ---------------- host ---------------- */
fn candidates(port: u16) -> Vec<Value> {
    let mut list = vec![];
    if let Some(ip) = primary_ipv4() {
        list.push(json!({"host": ip.to_string(), "port": port, "type": "lan"}));
    }
    if let Some(ip) = primary_ipv6() {
        list.push(json!({"host": ip.to_string(), "port": port, "type": "ipv6"}));
    }
    let addr = net().state.lock().unwrap().addr.clone();
    if !addr.is_empty() && !list.iter().any(|c| c["host"] == addr) {
        list.push(json!({"host": addr, "port": port, "type": "public"}));
    }
    list
}

fn pipe_tcp(a: TcpStream, b: TcpStream, alive: Arc<AtomicBool>) {
    let (mut a2, mut b2) = match (a.try_clone(), b.try_clone()) {
        (Ok(x), Ok(y)) => (x, y),
        _ => return,
    };
    let (mut a1, mut b1) = (a, b);
    let al = alive.clone();
    std::thread::spawn(move || {
        let _ = copy_while(&mut a1, &mut b1, &al);
        let _ = b1.shutdown(std::net::Shutdown::Both);
    });
    std::thread::spawn(move || {
        let _ = copy_while(&mut b2, &mut a2, &alive);
        let _ = a2.shutdown(std::net::Shutdown::Both);
    });
}

fn copy_while(r: &mut TcpStream, w: &mut TcpStream, alive: &AtomicBool) -> std::io::Result<()> {
    let mut buf = [0u8; 16384];
    loop {
        if !alive.load(Ordering::SeqCst) {
            return Ok(());
        }
        let n = r.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        w.write_all(&buf[..n])?;
    }
}

fn read_line(s: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut buf = vec![];
    let mut tmp = [0u8; 256];
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&buf[..i]).trim().to_string();
            let rest = buf[i + 1..].to_vec();
            let _ = s.set_read_timeout(None);
            return Some((line, rest));
        }
        if buf.len() > 256 {
            return None;
        }
    }
}

fn start_tunnel(port: u16, secret: String, alive: Arc<AtomicBool>) -> std::io::Result<u16> {
    let listener = TcpListener::bind("[::]:0").or_else(|_| TcpListener::bind("0.0.0.0:0"))?;
    let tport = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    std::thread::spawn(move || {
        while alive.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut sock, _)) => {
                    let secret = secret.clone();
                    let alive = alive.clone();
                    std::thread::spawn(move || {
                        let _ = sock.set_nonblocking(false);
                        let _ = sock.set_nodelay(true);
                        let Some((line, rest)) = read_line(&mut sock) else {
                            return;
                        };
                        let mut parts = line.split(' ');
                        let magic = parts.next().unwrap_or("");
                        let sec = parts.next().unwrap_or("");
                        use sha2::Digest;
                        if sha2::Sha256::digest(sec.as_bytes()) != sha2::Sha256::digest(secret.as_bytes()) {
                            return;
                        }
                        if magic == format!("{HANDSHAKE}P") {
                            let _ = sock.write_all(b"OK\n");
                            return;
                        }
                        if magic != HANDSHAKE {
                            return;
                        }
                        let Ok(mut mc) = TcpStream::connect(("127.0.0.1", port)) else {
                            return;
                        };
                        let _ = mc.set_nodelay(true);
                        let _ = sock.write_all(b"OK\n");
                        if !rest.is_empty() {
                            let _ = mc.write_all(&rest);
                        }
                        pipe_tcp(sock, mc, alive);
                    });
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
    });
    Ok(tport)
}

pub fn host_room(name: &str, port: u16, mc: &str, public: bool, password: &str) -> Result<(), String> {
    if port == 0 {
        return Err("请先在游戏中「对局域网开放」".into());
    }
    teardown_room();
    let secret = format!("{:048x}", rand::random::<u128>() ^ (rand::random::<u128>() << 3));
    let alive = Arc::new(AtomicBool::new(true));
    let tunnel_port = start_tunnel(port, secret.clone(), alive.clone()).map_err(|e| e.to_string())?;
    *net().host.lock().unwrap() = Some(Host { port, secret, tunnel_port, alive, p2p: Arc::new(Mutex::new(HashMap::new())) });
    send(json!({"t": "room:create", "name": name, "mc": mc, "public": public, "password": if password.is_empty() { Value::Null } else { json!(password) }}))
}

fn offer_to(peer: &str) {
    let Some((secret, tunnel_port, port, alive, sessions)) = net().host.lock().unwrap().as_ref().map(|h| (h.secret.clone(), h.tunnel_port, h.port, h.alive.clone(), h.p2p.clone())) else {
        return;
    };
    let mut data = json!({"kind": "offer", "secret": secret, "candidates": candidates(tunnel_port)});
    if !config::get().network.force_relay {
        match crate::p2p::HostSession::start(secret.clone(), port, stun_extra().as_deref(), alive) {
            Ok(sess) => {
                data["udp"] = json!(sess.candidates);
                data["fp"] = json!(sess.fingerprint);
                sessions.lock().unwrap().insert(peer.to_string(), sess);
            }
            Err(e) => log::warn!("p2p: host session failed: {e}"),
        }
    }
    let _ = send(json!({"t": "signal", "to": peer, "data": data}));
}

/// Bridge a relay WebSocket and a TCP socket.
fn pipe_ws_tcp(mut ws: Ws, tcp: TcpStream, pending: Vec<Vec<u8>>, alive: Arc<AtomicBool>) {
    let mut tcp_w = match tcp.try_clone() {
        Ok(t) => t,
        Err(_) => return,
    };
    for p in pending {
        let _ = tcp_w.write_all(&p);
    }
    let (tx, rx) = channel::<Option<Vec<u8>>>();
    let mut tcp_r = tcp;
    let al = alive.clone();
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 32768];
        loop {
            if !al.load(Ordering::SeqCst) {
                break;
            }
            match tcp_r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(Some(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = tx.send(None);
    });
    set_timeout(&mut ws, Duration::from_millis(3));
    loop {
        if !alive.load(Ordering::SeqCst) {
            break;
        }
        match ws.read() {
            Ok(Message::Binary(b)) => {
                if tcp_w.write_all(&b).is_err() {
                    break;
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(e) if is_timeout(&e) => {}
            Err(_) => break,
        }
        let mut closed = false;
        loop {
            match rx.try_recv() {
                Ok(Some(d)) => {
                    if ws.send(Message::binary(d)).is_err() {
                        closed = true;
                        break;
                    }
                }
                Ok(None) => {
                    closed = true;
                    break;
                }
                Err(_) => break,
            }
        }
        if closed {
            break;
        }
    }
    let _ = ws.close(None);
    let _ = ws.flush();
    let _ = tcp_w.shutdown(std::net::Shutdown::Both);
}

/// Wait for the relay's "paired" notice, collecting binary data that raced it.
fn wait_paired(ws: &mut Ws) -> Result<Vec<Vec<u8>>, String> {
    set_timeout(ws, Duration::from_millis(200));
    let start = Instant::now();
    let mut pending = vec![];
    while start.elapsed() < Duration::from_secs(15) {
        match ws.read() {
            Ok(Message::Text(t)) if t.as_str().contains("\"paired\"") => return Ok(pending),
            Ok(Message::Binary(b)) => pending.push(b.to_vec()),
            Ok(Message::Close(_)) => return Err("relay closed".into()),
            Ok(_) => {}
            Err(e) if is_timeout(&e) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("relay timeout".into())
}

fn accept_relay(sid: &str, key: &str) {
    let (port, alive) = match net().host.lock().unwrap().as_ref() {
        Some(h) => (h.port, h.alive.clone()),
        None => return,
    };
    let Ok(url) = relay_url(sid, key) else { return };
    let Ok(mut ws) = ws_connect(&url) else { return };
    let Ok(pending) = wait_paired(&mut ws) else {
        return;
    };
    let Ok(mc) = TcpStream::connect(("127.0.0.1", port)) else {
        return;
    };
    let _ = mc.set_nodelay(true);
    pipe_ws_tcp(ws, mc, pending, alive);
}

/* ---------------- guest ---------------- */
fn probe(addr: SocketAddr, secret: &str) -> Option<u128> {
    let t0 = Instant::now();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(2500)).ok()?;
    s.write_all(format!("{HANDSHAKE}P {secret}\n").as_bytes()).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(2500)));
    let mut b = [0u8; 3];
    s.read_exact(&mut b[..2]).ok()?;
    (&b[..2] == b"OK").then(|| t0.elapsed().as_millis())
}

fn start_guest(host_id: String, offer: Value) {
    teardown_guest();
    let secret = offer["secret"].as_str().unwrap_or("").to_string();
    let alive = Arc::new(AtomicBool::new(true));
    let guest = Arc::new(Guest {
        host_id: host_id.clone(),
        secret: secret.clone(),
        direct: Mutex::new(None),
        quic: Mutex::new(None),
        punching: AtomicBool::new(false),
        alive: alive.clone(),
        req: AtomicU64::new(0),
    });
    *net().guest.lock().unwrap() = Some(guest.clone());
    net().state.lock().unwrap().link = Some("connecting".into());
    repaint();

    let force_relay = config::get().network.force_relay;
    // UDP hole punching runs alongside the direct TCP probes.
    if !force_relay && offer["udp"].is_array() {
        guest.punching.store(true, Ordering::SeqCst);
        let g = guest.clone();
        let offer = offer.clone();
        std::thread::spawn(move || {
            let udp: Vec<String> = offer["udp"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
            let r = crate::p2p::guest_prepare(stun_extra().as_deref(), &udp).map_err(|e| e.to_string()).and_then(|(sock, mine)| {
                let _ = send(json!({"t": "signal", "to": g.host_id, "data": {"kind": "answer", "udp": mine}}));
                crate::p2p::guest_connect(sock, &udp, offer["fp"].as_str().unwrap_or(""), g.secret.clone())
            });
            match r {
                Ok(link) => {
                    let ms = link.rtt_ms();
                    *g.quic.lock().unwrap() = Some(Arc::new(link));
                    if g.direct.lock().unwrap().is_none() {
                        net().state.lock().unwrap().link = Some(format!("P2P 打洞 · {ms} ms"));
                    }
                }
                Err(e) => {
                    log::info!("p2p: hole punching failed: {e}");
                    let mut st = net().state.lock().unwrap();
                    if g.direct.lock().unwrap().is_none() && st.link.as_deref() == Some("正在打洞…") {
                        st.link = Some("中继".into());
                    }
                }
            }
            g.punching.store(false, Ordering::SeqCst);
            repaint();
        });
    }
    if !force_relay {
        let (tx, rx) = channel();
        let cands = offer["candidates"].as_array().cloned().unwrap_or_default();
        let n = cands.len();
        for c in cands {
            let tx = tx.clone();
            let secret = secret.clone();
            std::thread::spawn(move || {
                let host = c["host"].as_str().unwrap_or("");
                let port = c["port"].as_u64().unwrap_or(0) as u16;
                let addr: Option<SocketAddr> = format!("{}:{port}", if host.contains(':') { format!("[{host}]") } else { host.to_string() }).parse().ok();
                let r = addr.and_then(|a| probe(a, &secret).map(|lat| (a, lat)));
                let _ = tx.send(r);
            });
        }
        drop(tx);
        for _ in 0..n {
            if let Ok(Some((a, lat))) = rx.recv_timeout(Duration::from_secs(4)) {
                *guest.direct.lock().unwrap() = Some(a);
                net().state.lock().unwrap().link = Some(format!("P2P 直连 · {lat} ms"));
                break;
            }
        }
    }
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let local_port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    {
        let mut s = net().state.lock().unwrap();
        if guest.direct.lock().unwrap().is_none() && guest.quic.lock().unwrap().is_none() {
            s.link = Some(if guest.punching.load(Ordering::SeqCst) { "正在打洞…".into() } else { "中继".into() });
        }
        s.local_port = Some(local_port);
    }
    repaint();
    let room_name = net().state.lock().unwrap().room.as_ref().and_then(|r| r["name"].as_str().map(String::from)).unwrap_or_else(|| "OpenCraft".into());
    start_announcer(local_port, room_name, alive.clone());
    let _ = listener.set_nonblocking(true);
    while alive.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((client, _)) => {
                let g = guest.clone();
                std::thread::spawn(move || open_upstream(g, client));
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
}

fn open_upstream(g: Arc<Guest>, client: TcpStream) {
    let _ = client.set_nonblocking(false);
    let _ = client.set_nodelay(true);
    let direct = *g.direct.lock().unwrap();
    if let Some(addr) = direct {
        if let Ok(mut up) = TcpStream::connect_timeout(&addr, Duration::from_secs(4)) {
            let _ = up.set_nodelay(true);
            if up.write_all(format!("{HANDSHAKE} {}\n", g.secret).as_bytes()).is_ok() {
                if let Some((line, rest)) = read_line(&mut up) {
                    if line == "OK" {
                        let mut c = client.try_clone().unwrap();
                        if !rest.is_empty() {
                            let _ = c.write_all(&rest);
                        }
                        pipe_tcp(client, up, g.alive.clone());
                        return;
                    }
                }
            }
        }
        log::warn!("direct connection failed");
        *g.direct.lock().unwrap() = None;
        repaint();
    }
    // Wait for an in-progress hole punch rather than jumping to the relay.
    let t0 = Instant::now();
    while g.punching.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let quic = g.quic.lock().unwrap().clone();
    if let Some(link) = quic {
        if link.is_open() {
            let ms = link.rtt_ms();
            if link.forward(client.try_clone().unwrap(), g.alive.clone()) {
                net().state.lock().unwrap().link = Some(format!("P2P 打洞 · {ms} ms"));
                repaint();
                return;
            }
        }
        log::warn!("p2p link lost, falling back to relay");
        *g.quic.lock().unwrap() = None;
    }
    net().state.lock().unwrap().link = Some("中继".into());
    repaint();
    let req = g.req.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = channel();
    net().relay_waiters.lock().unwrap().insert(req, tx);
    if send(json!({"t": "relay:request", "to": g.host_id, "req": req})).is_err() {
        return;
    }
    let Ok(m) = rx.recv_timeout(Duration::from_secs(10)) else {
        return;
    };
    if m["t"] == "error" {
        return;
    }
    let Ok(url) = relay_url(m["sid"].as_str().unwrap_or(""), m["key"].as_str().unwrap_or("")) else {
        return;
    };
    let Ok(mut ws) = ws_connect(&url) else { return };
    let Ok(pending) = wait_paired(&mut ws) else {
        return;
    };
    // Data from the host that raced the paired notice goes to the client first.
    pipe_ws_tcp(ws, client, pending, g.alive.clone());
}

fn start_announcer(port: u16, name: String, alive: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
            return;
        };
        let _ = sock.set_multicast_ttl_v4(1);
        let _ = sock.set_multicast_loop_v4(true);
        let payload = format!("[MOTD]§b[OpenCraft]§r {}[/MOTD][AD]{port}[/AD]", name.replace(['[', ']'], ""));
        while alive.load(Ordering::SeqCst) {
            let _ = sock.send_to(payload.as_bytes(), (LAN_GROUP, LAN_PORT));
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

fn teardown_guest() {
    if let Some(g) = net().guest.lock().unwrap().take() {
        g.alive.store(false, Ordering::SeqCst);
    }
    let mut s = net().state.lock().unwrap();
    s.link = None;
    s.local_port = None;
}

fn teardown_room() {
    teardown_guest();
    if let Some(h) = net().host.lock().unwrap().take() {
        h.alive.store(false, Ordering::SeqCst);
    }
}

pub fn join_room(code: &str, password: &str) -> Result<(), String> {
    send(json!({"t": "room:join", "code": code.trim().to_uppercase(), "password": if password.is_empty() { Value::Null } else { json!(password) }}))
}

pub fn leave_room() {
    teardown_room();
    let _ = send(json!({"t": "room:leave"}));
    let mut s = net().state.lock().unwrap();
    s.room = None;
    s.role = None;
}

pub fn list_rooms() {
    let _ = send(json!({"t": "room:list"}));
}

pub fn send_chat(text: &str, room: bool) -> Result<(), String> {
    let code = if room { net().state.lock().unwrap().room.as_ref().and_then(|r| r["code"].as_str().map(String::from)) } else { None };
    send(json!({"t": "chat", "text": text, "room": code}))
}
