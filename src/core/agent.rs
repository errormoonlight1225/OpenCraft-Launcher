//! Beta: OpenCraft Agent, a Java agent the launcher adds to vanilla games
//! (no mod loader needed). It gives AI tools (through `--mcp`) the player's
//! view and controls, and saves multiplayer worlds with F9.
//!
//! The agent is written against Mojang's readable names. For obfuscated
//! versions (1.14.4 – 1.21.x) the launcher downloads the official
//! `client_mappings` listed in the version JSON; from 26.1 the game ships
//! unobfuscated and needs none.

use super::{config, instances, net, paths, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

/// Built from `agent/` (see agent/build.sh); refreshed by the release workflow.
const JAR: &[u8] = include_bytes!("../../agent/opencraft-agent.jar");

pub fn dir() -> PathBuf {
    paths::ensure(paths::data().join("agent"))
}

pub fn sessions_dir() -> PathBuf {
    paths::ensure(dir().join("sessions"))
}

/// Whether the agent can run in this game. `version` is the resolved
/// (merged) version JSON, `mc` the Minecraft version, `loader` the instance loader.
pub fn supports(version: &Value, mc: &str, loader: &str) -> std::result::Result<(), String> {
    if unobfuscated(mc) {
        return Ok(());
    }
    if loader != "vanilla" {
        return Err("需要原版实例（模组加载器会改动类名）".into());
    }
    if version.pointer("/downloads/client_mappings/url").is_none() {
        return Err(format!("Minecraft {mc} 没有官方映射表，需要 1.14.4 或更高版本"));
    }
    Ok(())
}

/// 26.1 and later ship with readable class names.
pub fn unobfuscated(mc: &str) -> bool {
    mc.split(['.', '-', ' ']).next().and_then(|m| m.parse::<u32>().ok()).map(|m| (26..1000).contains(&m)).unwrap_or(false)
}

/// World download writes 1.18+ chunk data.
pub fn worlddl_supported(mc: &str) -> bool {
    if unobfuscated(mc) {
        return true;
    }
    super::platform::compare_versions(mc, "1.18") != std::cmp::Ordering::Less && mc.starts_with("1.")
}

fn jar_path() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("OCL_AGENT_JAR") {
        return Ok(PathBuf::from(p));
    }
    let hash = net::sha256_bytes(JAR);
    let p = dir().join(format!("opencraft-agent-{}.jar", &hash[..12]));
    if !p.exists() {
        let tmp = p.with_extension("part");
        std::fs::write(&tmp, JAR)?;
        std::fs::rename(&tmp, &p)?;
    }
    Ok(p)
}

fn mappings(version: &Value, mc: &str, task: Option<&super::Task>) -> Result<Option<PathBuf>> {
    let Some(m) = version.pointer("/downloads/client_mappings") else { return Ok(None) };
    let url = m["url"].as_str().unwrap_or_default();
    let sha1 = m["sha1"].as_str().map(|s| s.to_string());
    let path = paths::ensure(paths::cache().join("mappings")).join(format!("{}.txt", sha1.clone().unwrap_or_else(|| mc.to_string())));
    let d = net::Download { url: url.into(), path: path.clone(), sha1, size: m["size"].as_u64() };
    if !d.satisfied() {
        if let Some(t) = task {
            t.detail(format!("下载 {mc} 官方映射表（OpenCraft Agent）"));
        }
        net::download(&d, task)?;
    }
    Ok(Some(path))
}

pub fn enabled() -> bool {
    let c = config::get().agent;
    c.mcp || c.worlddl || c.ingame
}

/// A waypoint saved in game (B by default); the launcher can rename and delete them.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Waypoint {
    pub name: String,
    /// "server:<address>" or "world:<singleplayer world>"
    pub world: String,
    pub dim: String,
    pub x: i64,
    pub y: i64,
    pub z: i64,
}

pub fn waypoints_path() -> PathBuf {
    dir().join("waypoints.json")
}

pub fn waypoints() -> Vec<Waypoint> {
    std::fs::read(waypoints_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_waypoints(w: &[Waypoint]) -> Result<()> {
    let path = waypoints_path();
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(w)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn hud_path() -> PathBuf {
    dir().join("hud.json")
}

/// Write the HUD settings where running games pick them up (within a second).
pub fn write_hud() -> Result<()> {
    let h = config::get().agent.hud;
    let v = json!({
        "enabled": h.enabled,
        "lang": h.lang,
        "color": h.color,
        "background": h.background,
        "fullbright": h.fullbright,
        "toggleSprint": h.toggle_sprint,
        "toggleSneak": h.toggle_sneak,
        "zoomFactor": h.zoom_factor,
        "keyZoom": h.key_zoom,
        "keyHud": h.key_hud,
        "keyFullbright": h.key_fullbright,
        "keyFreelook": h.key_freelook,
        "keyWaypoint": h.key_waypoint,
        "freelook": h.freelook,
        "zoomScroll": h.zoom_scroll,
        "time": h.time,
        "weather": h.weather,
        "modules": h.modules().iter().map(|m| json!({"id": m.id, "on": m.on, "pos": m.pos})).collect::<Vec<_>>(),
    });
    let path = hud_path();
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&v)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// The `-javaagent:` argument for this launch, or None when the agent is
/// off or cannot run in this game (the reason goes to the log).
pub fn jvm_arg(inst: &instances::Instance, version: &Value, game_dir: &std::path::Path, task: Option<&super::Task>) -> Option<String> {
    let cfg = config::get().agent;
    if !(cfg.mcp || cfg.worlddl || cfg.ingame) {
        return None;
    }
    if let Err(why) = supports(version, &inst.mc_version, &inst.loader) {
        log::info!("OpenCraft Agent not added to {}: {why}", inst.id);
        return None;
    }
    let run = || -> Result<String> {
        let jar = jar_path()?;
        let maps = mappings(version, &inst.mc_version, task)?;
        let session = sessions_dir().join(format!("{}.json", safe(&inst.id)));
        let _ = std::fs::remove_file(&session);
        let hud = if cfg.ingame {
            write_hud()?;
            hud_path().display().to_string()
        } else {
            String::new()
        };
        let mut conf = json!({
            "mappings": maps.map(|p| p.display().to_string()).unwrap_or_default(),
            "session": session.display().to_string(),
            "version": inst.mc_version,
            "instance": inst.id,
            "gameDir": game_dir.display().to_string(),
            "rpc": cfg.mcp,
            "worlddl": cfg.worlddl && worlddl_supported(&inst.mc_version),
        });
        if !hud.is_empty() {
            conf["hud"] = json!(hud);
        }
        let conf_path = dir().join(format!("{}.config.json", safe(&inst.id)));
        std::fs::write(&conf_path, serde_json::to_vec_pretty(&conf)?)?;
        Ok(format!("-javaagent:{}={}", jar.display(), conf_path.display()))
    };
    match run() {
        Ok(a) => Some(a),
        Err(e) => {
            log::warn!("OpenCraft Agent not added: {e}");
            if let Some(t) = task {
                t.detail(format!("OpenCraft Agent 未启用：{e}"));
            }
            None
        }
    }
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' }).collect()
}

// ------------------------------------------------------------------ client

#[derive(Debug, Clone)]
pub struct Session {
    pub port: u16,
    pub token: String,
    pub instance: String,
    pub version: String,
    pub pid: i64,
    pub started: u64,
}

/// Games currently running with the agent's RPC, newest first.
pub fn sessions() -> Vec<Session> {
    let mut out = vec![];
    for e in std::fs::read_dir(sessions_dir()).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().map(|x| x != "json").unwrap_or(true) {
            continue;
        }
        let Ok(v) = std::fs::read(&p).map_err(|_| ()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| ())) else { continue };
        let s = Session {
            port: v["port"].as_u64().unwrap_or(0) as u16,
            token: v["token"].as_str().unwrap_or_default().into(),
            instance: v["instance"].as_str().unwrap_or_default().into(),
            version: v["version"].as_str().unwrap_or_default().into(),
            pid: v["pid"].as_i64().unwrap_or(-1),
            started: v["started"].as_u64().unwrap_or(0),
        };
        if s.port == 0 || TcpStream::connect_timeout(&([127, 0, 0, 1], s.port).into(), Duration::from_millis(300)).is_err() {
            // the game is gone (crashed or killed before its shutdown hook ran)
            let _ = std::fs::remove_file(&p);
            continue;
        }
        out.push(s);
    }
    out.sort_by(|a, b| b.started.cmp(&a.started));
    out
}

pub struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    token: String,
    next: u64,
}

impl Conn {
    pub fn open(s: &Session) -> Result<Conn> {
        let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], s.port).into(), Duration::from_secs(3))?;
        stream.set_read_timeout(Some(Duration::from_secs(180)))?;
        let writer = stream.try_clone()?;
        Ok(Conn { reader: BufReader::new(stream), writer, token: s.token.clone(), next: 1 })
    }

    /// Send one command and wait for its answer. Err carries the game's message.
    pub fn call(&mut self, cmd: &str, args: Value) -> std::result::Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let req = json!({"token": self.token, "id": id, "cmd": cmd, "args": args});
        let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        line.push('\n');
        self.writer.write_all(line.as_bytes()).map_err(|e| format!("游戏连接已断开：{e}"))?;
        let mut buf = String::new();
        if self.reader.read_line(&mut buf).map_err(|e| format!("游戏没有响应：{e}"))? == 0 {
            return Err("游戏连接已断开".into());
        }
        let v: Value = serde_json::from_str(&buf).map_err(|e| e.to_string())?;
        if v["ok"].as_bool() == Some(true) {
            Ok(v["result"].clone())
        } else {
            Err(v["error"].as_str().unwrap_or("unknown error").to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(unobfuscated("26.1"));
        assert!(unobfuscated("26.4"));
        assert!(!unobfuscated("1.21.11"));
        assert!(worlddl_supported("1.18"));
        assert!(worlddl_supported("1.21.4"));
        assert!(worlddl_supported("26.2"));
        assert!(!worlddl_supported("1.17.1"));
        assert!(!worlddl_supported("1.14.4"));
        let v = json!({"downloads": {"client_mappings": {"url": "x"}}});
        assert!(supports(&v, "1.20.1", "vanilla").is_ok());
        assert!(supports(&v, "1.20.1", "fabric").is_err());
        assert!(supports(&json!({}), "1.14.3", "vanilla").is_err());
        assert!(supports(&json!({}), "26.1", "fabric").is_ok());
    }
}
