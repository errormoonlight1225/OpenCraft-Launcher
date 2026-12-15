//! Minecraft Server List Ping (the request the multiplayer screen sends).
//! Used by 百宝箱 → 瞅眼服务器.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub version: String,
    pub protocol: i64,
    pub online: i64,
    pub max: i64,
    pub sample: Vec<String>,
    /// MOTD with § formatting codes removed.
    pub motd: String,
    /// data:image/png;base64,… favicon, if the server sends one.
    pub favicon: Option<Vec<u8>>,
    pub ping_ms: u128,
}

fn varint(mut v: i32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v = ((v as u32) >> 7) as i32;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn read_varint(r: &mut impl Read) -> std::io::Result<i32> {
    let mut n = 0i32;
    for i in 0..5 {
        let mut b = [0u8];
        r.read_exact(&mut b)?;
        n |= ((b[0] & 0x7f) as i32) << (7 * i);
        if b[0] & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "VarInt 过长"))
}

fn packet(id: i32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    varint(id, &mut inner);
    inner.extend_from_slice(body);
    let mut out = Vec::new();
    varint(inner.len() as i32, &mut out);
    out.extend(inner);
    out
}

/// "host", "host:port". SRV records are not resolved.
pub fn split_addr(addr: &str) -> (String, u16) {
    let a = addr.trim();
    if let Some((h, p)) = a.rsplit_once(':') {
        if let Ok(p) = p.parse() {
            return (h.trim_matches(['[', ']']).to_string(), p);
        }
    }
    (a.to_string(), 25565)
}

/// Text of a chat component (string, {"text","extra"} or array).
pub fn chat_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(chat_text).collect(),
        Value::Object(o) => {
            let mut s = o.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
            if let Some(Value::Array(extra)) = o.get("extra") {
                for e in extra {
                    s.push_str(&chat_text(e));
                }
            }
            s
        }
        _ => String::new(),
    }
}

pub fn strip_codes(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

pub fn ping(addr: &str) -> Result<Status, String> {
    let (host, port) = split_addr(addr);
    if host.is_empty() {
        return Err("请输入服务器地址".into());
    }
    let sa = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("无法解析地址：{e}"))?.next().ok_or("无法解析地址")?;
    let mut s = TcpStream::connect_timeout(&sa, Duration::from_secs(5)).map_err(|e| format!("连接失败：{e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let io = |e: std::io::Error| format!("通信失败：{e}");

    // Handshake (next state = status), then status request.
    let mut hs = Vec::new();
    varint(-1, &mut hs); // protocol: "any"
    varint(host.len() as i32, &mut hs);
    hs.extend_from_slice(host.as_bytes());
    hs.extend_from_slice(&port.to_be_bytes());
    varint(1, &mut hs);
    s.write_all(&packet(0, &hs)).map_err(io)?;
    s.write_all(&packet(0, &[])).map_err(io)?;

    let _len = read_varint(&mut s).map_err(io)?;
    let id = read_varint(&mut s).map_err(io)?;
    if id != 0 {
        return Err(format!("服务器返回了意外的数据包 {id}"));
    }
    let n = read_varint(&mut s).map_err(io)?;
    if !(0..=1 << 21).contains(&n) {
        return Err("服务器返回的数据过大".into());
    }
    let mut buf = vec![0u8; n as usize];
    s.read_exact(&mut buf).map_err(io)?;
    let v: Value = serde_json::from_slice(&buf).map_err(|e| format!("无法解析服务器信息：{e}"))?;

    // Ping / pong for latency.
    let t0 = Instant::now();
    let ping_ms = match s.write_all(&packet(1, &0i64.to_be_bytes())).and_then(|_| {
        read_varint(&mut s)?;
        read_varint(&mut s)?;
        let mut p = [0u8; 8];
        s.read_exact(&mut p)
    }) {
        Ok(()) => t0.elapsed().as_millis(),
        Err(_) => 0,
    };

    let favicon = v["favicon"].as_str().and_then(|f| f.split_once("base64,")).and_then(|(_, b)| {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(b.replace('\n', "")).ok()
    });
    Ok(Status {
        version: strip_codes(v["version"]["name"].as_str().unwrap_or("")),
        protocol: v["version"]["protocol"].as_i64().unwrap_or(0),
        online: v["players"]["online"].as_i64().unwrap_or(0),
        max: v["players"]["max"].as_i64().unwrap_or(0),
        sample: v["players"]["sample"].as_array().map(|a| a.iter().filter_map(|p| p["name"].as_str().map(strip_codes)).collect()).unwrap_or_default(),
        motd: strip_codes(&chat_text(&v["description"])),
        favicon,
        ping_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_and_addresses() {
        let mut v = Vec::new();
        varint(300, &mut v);
        assert_eq!(v, [0xac, 0x02]);
        assert_eq!(read_varint(&mut &v[..]).unwrap(), 300);
        let mut v = Vec::new();
        varint(-1, &mut v);
        assert_eq!(read_varint(&mut &v[..]).unwrap(), -1);
        assert_eq!(split_addr("mc.example.com"), ("mc.example.com".into(), 25565));
        assert_eq!(split_addr("1.2.3.4:25570"), ("1.2.3.4".into(), 25570));
        assert_eq!(strip_codes("§aHello §lWorld"), "Hello World");
        let c: Value = serde_json::json!({"text": "A", "extra": [{"text": "B"}, "C"]});
        assert_eq!(chat_text(&c), "ABC");
    }
}
