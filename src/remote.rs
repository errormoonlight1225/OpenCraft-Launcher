//! OC remote service, launcher side.
//!
//! When the player turned the service on (and accepted the disclaimer), the
//! launcher watches the game log; when the game connects to a server it opens
//! `{oc server}/remote`, tells the OpenCraft server which Minecraft server the
//! player is on, and — only if that server registered with the OC remote
//! service and the player trusts it — answers commands the server's plugin or
//! mod sends: list mods, install a mod, run a cheat check, show a message, …
//!
//! Every command type is gated by a permission the player chose in
//! Settings → 远程服务, and checked again here (the OpenCraft server checks
//! too, but the launcher is the one that must not be talked into anything).

use crate::core::{self, config, instances, launch, modrinth, net, platform, toast, ToastKind};
use serde_json::{json, Value};
use std::io::{ErrorKind, Read};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

pub const DISCLAIMER_VERSION: u32 = 1;

/// (permission, label, what it lets a server do)
pub const PERMS: &[(&str, &str, &str)] = &[
    ("mods.read", "读取模组列表", "模组文件名、大小、SHA-1、模组 ID 与版本"),
    ("mods.write", "安装 / 停用模组", "从 Modrinth（或带校验值的 https 链接）下载模组，或把模组改名为 .disabled；下次启动生效"),
    ("anticheat", "反作弊自查", "检查已知作弊客户端、可疑 Java Agent 启动参数和 X 光资源包，只回报结果"),
    ("resourcepacks", "读取资源包列表", "资源包文件名、大小和是否启用"),
    ("launcher", "启动器版本查询", "回报启动器版本，或让启动器检查官方是否有新版本并提示你更新。服务器不能安装、下载或运行任何东西，更新始终由你在启动器里确认，只从官方发布下载"),
    ("plugins", "插件扩展指令", "交给你安装的启动器插件处理的其他指令（oc.remote.on）"),
];

/// Mod ids / file name fragments of well-known cheat clients and tools that
/// servers commonly ban. Matching is a hint for the server, not a verdict.
const FLAGGED_IDS: &[(&str, &str)] = &[
    ("meteor-client", "作弊客户端 Meteor"),
    ("wurst", "作弊客户端 Wurst"),
    ("aristois", "作弊客户端 Aristois"),
    ("bleachhack", "作弊客户端 BleachHack"),
    ("liquidbounce", "作弊客户端 LiquidBounce"),
    ("inertia", "作弊客户端 Inertia"),
    ("rusherhack", "作弊客户端 RusherHack"),
    ("future", "作弊客户端 Future"),
    ("kamiblue", "作弊客户端 KAMI Blue"),
    ("salhack", "作弊客户端 SalHack"),
    ("lambda", "作弊客户端 Lambda"),
    ("impact", "作弊客户端 Impact"),
    ("xray", "X 光"),
    ("advanced-xray", "X 光"),
    ("freecam", "自由视角（部分服务器禁止）"),
    ("baritone", "自动寻路 Baritone（部分服务器禁止）"),
    ("seedcracker", "种子破解"),
];
const FLAGGED_FILES: &[&str] = &["meteor-client", "wurst-client", "aristois", "bleachhack", "liquidbounce", "rusherhack", "xray", "x-ray", "baritone", "seedcracker"];

#[derive(Clone, Debug)]
pub struct Entry {
    pub at: u64,
    pub server: String,
    pub command: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// off | idle | connecting | attached | unregistered | error
    pub state: String,
    pub address: String,
    pub player: String,
    /// {id, name, address} of the matched server
    pub server: Option<Value>,
    pub allowed: bool,
    pub error: Option<String>,
    pub history: Vec<Entry>,
}

/// A server waiting for the player to allow or refuse it.
#[derive(Clone, Debug)]
pub struct Pending {
    pub id: String,
    pub name: String,
    pub address: String,
}

/// What the game was started with; commands act on this instance.
#[derive(Clone, Debug)]
struct Ctx {
    instance: String,
    player: String,
    address: String,
    jvm_args: Vec<String>,
}

struct Inner {
    gen: AtomicU64,
    /// Game process the current session belongs to.
    game: Mutex<u64>,
    status: Mutex<Status>,
    pending: Mutex<Option<Pending>>,
    decision: Mutex<Option<Sender<bool>>>,
}

fn inner() -> &'static Inner {
    static I: OnceLock<Inner> = OnceLock::new();
    I.get_or_init(|| Inner {
        gen: AtomicU64::new(0),
        game: Mutex::new(0),
        status: Mutex::new(Status { state: "idle".into(), ..Default::default() }),
        pending: Mutex::new(None),
        decision: Mutex::new(None),
    })
}

pub fn status() -> Status {
    let mut s = inner().status.lock().unwrap().clone();
    let c = config::get().remote;
    if !(c.enabled && c.accepted_disclaimer >= DISCLAIMER_VERSION) {
        s.state = "off".into();
    }
    s
}

pub fn pending() -> Option<Pending> {
    inner().pending.lock().unwrap().clone()
}

/// The player answered the trust prompt.
pub fn decide(allow: bool) {
    let p = inner().pending.lock().unwrap().take();
    if let Some(p) = p {
        remember(&p.id, &p.name, &p.address, allow);
    }
    if let Some(tx) = inner().decision.lock().unwrap().take() {
        let _ = tx.send(allow);
    }
    core::request_repaint();
}

fn remember(id: &str, name: &str, address: &str, allow: bool) {
    config::update(|c| {
        c.remote.servers.retain(|s| s.id != id);
        c.remote.servers.push(config::RemoteServer { id: id.into(), name: name.into(), address: address.into(), allow, since: platform::now_ms() });
    });
}

pub fn forget(id: &str) {
    config::update(|c| c.remote.servers.retain(|s| s.id != id));
    // Re-ask next time; drop the current session if it is that server.
    let cur = inner().status.lock().unwrap().server.as_ref().and_then(|s| s["id"].as_str().map(String::from));
    if cur.as_deref() == Some(id) {
        stop();
    }
}

pub fn enabled() -> bool {
    let c = config::get().remote;
    c.enabled && c.accepted_disclaimer >= DISCLAIMER_VERSION
}

fn set(f: impl FnOnce(&mut Status)) {
    f(&mut inner().status.lock().unwrap());
    core::request_repaint();
}

fn log(server: &str, command: &str, ok: bool, detail: impl Into<String>) {
    set(|s| {
        s.history.push(Entry { at: platform::now_ms(), server: server.into(), command: command.into(), ok, detail: detail.into() });
        if s.history.len() > 200 {
            s.history.drain(0..50);
        }
    });
}

/// Start watching game output. Called once at startup.
pub fn init() {
    let re = regex::Regex::new(r"Connecting to ([^\s,]+), ?(\d+)").unwrap();
    launch::observe(move |gp, line| {
        match line {
            None => {
                if *inner().game.lock().unwrap() == gp.id {
                    stop();
                }
            }
            Some(l) => {
                if let Some(c) = re.captures(l) {
                    if !enabled() {
                        return;
                    }
                    let address = format!("{}:{}", &c[1], &c[2]);
                    // The first log line holds the (redacted) command line.
                    let jvm_args = gp.log.lock().unwrap().first().map(|(_, s)| s.split_whitespace().map(String::from).collect()).unwrap_or_default();
                    start(gp.id, Ctx { instance: gp.instance.clone(), player: gp.player.clone(), address, jvm_args });
                } else if l.contains("Starting integrated minecraft server") || l.contains("Disconnected from server") {
                    if *inner().game.lock().unwrap() == gp.id {
                        stop();
                    }
                }
            }
        }
    });
}

/// End the current session (left the server, game closed, turned off).
pub fn stop() {
    log::info!("remote: stop");
    inner().gen.fetch_add(1, Ordering::SeqCst);
    inner().pending.lock().unwrap().take();
    inner().decision.lock().unwrap().take();
    set(|s| {
        s.state = "idle".into();
        s.server = None;
        s.allowed = false;
        s.error = None;
        s.address.clear();
    });
}

fn start(game: u64, ctx: Ctx) {
    log::info!("remote: game joined {} as {}", ctx.address, ctx.player);
    let gen = inner().gen.fetch_add(1, Ordering::SeqCst) + 1;
    *inner().game.lock().unwrap() = game;
    inner().pending.lock().unwrap().take();
    set(|s| {
        s.state = "connecting".into();
        s.address = ctx.address.clone();
        s.player = ctx.player.clone();
        s.server = None;
        s.allowed = false;
        s.error = None;
    });
    std::thread::spawn(move || {
        let mut backoff = 2u64;
        loop {
            if inner().gen.load(Ordering::SeqCst) != gen || !enabled() {
                return;
            }
            match session(gen, &ctx) {
                Ok(Done::Stop) => return,
                Ok(Done::Unregistered) => {
                    set(|s| s.state = "unregistered".into());
                    return;
                }
                Err(e) => {
                    log::warn!("remote: {e}");
                    if inner().gen.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    set(|s| {
                        s.state = "error".into();
                        s.error = Some(e);
                    });
                }
            }
            for _ in 0..backoff * 10 {
                std::thread::sleep(Duration::from_millis(100));
                if inner().gen.load(Ordering::SeqCst) != gen {
                    return;
                }
            }
            backoff = (backoff * 2).min(60);
        }
    });
}

enum Done {
    Stop,
    Unregistered,
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn remote_url() -> Result<String, String> {
    let s = config::get().network.server.trim().trim_end_matches('/').to_string();
    if s.is_empty() {
        return Err("未设置 OpenCraft 服务器地址（设置 → 远程服务 / 联机）".into());
    }
    if !(s.starts_with("ws://") || s.starts_with("wss://")) {
        return Err("服务器地址必须以 ws:// 或 wss:// 开头".into());
    }
    Ok(format!("{}/remote", s.strip_suffix("/ws").unwrap_or(&s)))
}

fn set_timeout(ws: &mut Ws, d: Duration) {
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(d));
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.get_mut().set_read_timeout(Some(d));
        }
        _ => {}
    }
}

fn session(gen: u64, ctx: &Ctx) -> Result<Done, String> {
    let url = remote_url()?;
    let (mut ws, _) = tungstenite::connect(url.as_str()).map_err(|e| format!("无法连接远程服务：{e}"))?;
    let inst = instances::load(&ctx.instance);
    let (mc, loader) = inst.as_ref().map(|i| (i.mc_version.clone(), i.loader.clone())).unwrap_or_default();
    let token = config::get().network.token;
    let attach = json!({
        "t": "attach", "address": ctx.address, "player": ctx.player, "mc": mc, "loader": loader,
        "client": format!("ocl-rs/{}", core::VERSION),
        "token": if token.is_empty() { Value::Null } else { Value::String(token) },
    });
    ws.send(Message::text(attach.to_string())).map_err(|e| e.to_string())?;
    set_timeout(&mut ws, Duration::from_millis(100));
    let (tx, rx): (Sender<String>, Receiver<String>) = channel();
    let (dtx, drx): (Sender<bool>, Receiver<bool>) = channel();
    let mut server: Option<Value> = None;
    let mut last_ping = Instant::now();
    loop {
        if inner().gen.load(Ordering::SeqCst) != gen || !enabled() {
            let _ = ws.send(Message::text(r#"{"t":"detach"}"#));
            let _ = ws.close(None);
            return Ok(Done::Stop);
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let Ok(m) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                match m["t"].as_str().unwrap_or("") {
                    "none" => {
                        let _ = ws.close(None);
                        return Ok(Done::Unregistered);
                    }
                    "server" => {
                        let sv = m["server"].clone();
                        let id = sv["id"].as_str().unwrap_or("").to_string();
                        let name = sv["name"].as_str().unwrap_or("").to_string();
                        set(|s| {
                            s.state = "attached".into();
                            s.server = Some(sv.clone());
                            s.error = None;
                        });
                        server = Some(sv);
                        match config::get().remote.servers.iter().find(|s| s.id == id).map(|s| s.allow) {
                            Some(allow) => send_consent(&mut ws, allow)?,
                            None => {
                                *inner().pending.lock().unwrap() = Some(Pending { id, name: name.clone(), address: ctx.address.clone() });
                                *inner().decision.lock().unwrap() = Some(dtx.clone());
                                toast(format!("服务器「{name}」请求使用 OC 远程服务，请回到启动器确认"), ToastKind::Warn);
                                core::request_repaint();
                            }
                        }
                    }
                    "cmd" => {
                        let id = m["id"].as_str().unwrap_or("").to_string();
                        let command = m["command"].as_str().unwrap_or("").to_string();
                        let args = m["args"].clone();
                        let sv = server.clone().unwrap_or(Value::Null);
                        let tx = tx.clone();
                        let ctx = ctx.clone();
                        let allowed = inner().status.lock().unwrap().allowed;
                        std::thread::spawn(move || {
                            let name = sv["name"].as_str().unwrap_or("?").to_string();
                            let r = if allowed { run(&command, &args, &ctx, &sv) } else { Err("NOT_ALLOWED".into()) };
                            let msg = match &r {
                                Ok(v) => json!({"t": "result", "id": id, "ok": true, "result": v}),
                                Err(e) => json!({"t": "result", "id": id, "ok": false, "error": e}),
                            };
                            log(&name, &command, r.is_ok(), r.as_ref().err().cloned().unwrap_or_default());
                            let _ = tx.send(msg.to_string());
                        });
                    }
                    _ => {}
                }
            }
            Ok(Message::Close(_)) => return Err("远程服务连接已断开".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {}
            Err(e) => return Err(e.to_string()),
        }
        if let Ok(allow) = drx.try_recv() {
            send_consent(&mut ws, allow)?;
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

fn send_consent(ws: &mut Ws, allow: bool) -> Result<(), String> {
    let caps = if allow { server_caps() } else { vec![] };
    set(|s| s.allowed = allow);
    ws.send(Message::text(json!({"t": "consent", "allow": allow, "caps": caps}).to_string())).map_err(|e| e.to_string())
}

/// Command prefixes the OpenCraft server may forward, from the player's permissions.
fn server_caps() -> Vec<String> {
    let perms = config::get().remote.perms;
    let has = |p: &str| perms.iter().any(|x| x == p);
    let mut caps = vec![];
    if has("mods.read") || has("mods.write") {
        caps.push("mods".to_string());
    }
    for p in ["anticheat", "resourcepacks"] {
        if has(p) {
            caps.push(p.to_string());
        }
    }
    if has("plugins") {
        for c in crate::plugins::remote_commands() {
            let head = c.split(['.', ':']).next().unwrap_or("").to_string();
            if !head.is_empty() && !caps.contains(&head) && !["mods", "anticheat", "resourcepacks"].contains(&head.as_str()) {
                caps.push(head);
            }
        }
    }
    caps
}

/// Permission a command needs; None = always allowed (harmless).
pub fn perm_for(command: &str) -> Option<&'static str> {
    match command {
        "ping" | "info" | "message" => None,
        "mods.list" => Some("mods.read"),
        "mods.install" | "mods.remove" | "mods.enable" => Some("mods.write"),
        "anticheat.scan" => Some("anticheat"),
        "resourcepacks.list" => Some("resourcepacks"),
        "launcher.version" | "launcher.check" => Some("launcher"),
        _ => Some("plugins"),
    }
}

fn run(command: &str, args: &Value, ctx: &Ctx, server: &Value) -> Result<Value, String> {
    if let Some(p) = perm_for(command) {
        if !config::get().remote.perms.iter().any(|x| x == p) {
            return Err("PERMISSION_DENIED".into());
        }
    }
    // Plugins may watch or veto commands: set ctx.deny = "reason".
    let mut hook = json!({"command": command, "args": args, "server": server, "instance": ctx.instance, "player": ctx.player});
    core::hooks::emit("remote:command", &mut hook);
    if let Some(d) = hook["deny"].as_str() {
        return Err(format!("DENIED: {d}"));
    }
    let inst = instances::load(&ctx.instance).ok_or("INSTANCE_NOT_FOUND")?;
    let name = server["name"].as_str().unwrap_or("服务器");
    match command {
        "ping" => Ok(json!({"pong": true, "time": platform::now_ms()})),
        "info" => Ok(json!({
            "launcher": "Open Craft Launcher", "version": core::VERSION, "os": platform::os_name(), "arch": platform::arch(),
            "player": ctx.player, "instance": inst.id, "mc": inst.mc_version, "loader": inst.loader, "loader_version": inst.loader_version,
        })),
        "message" => {
            let text: String = args["text"].as_str().unwrap_or("").chars().take(300).collect();
            if text.trim().is_empty() {
                return Err("EMPTY_MESSAGE".into());
            }
            toast(format!("[{name}] {text}"), ToastKind::Info);
            Ok(json!({"shown": true}))
        }
        "mods.list" => Ok(json!({"mods": mods_list(&inst)})),
        "mods.install" => {
            let files = mods_install(&inst, args)?;
            toast(format!("服务器「{name}」为 {} 安装了 {}，下次启动生效", inst.id, files.join("、")), ToastKind::Success);
            Ok(json!({"installed": files, "restart_required": true}))
        }
        "mods.remove" | "mods.enable" => {
            let enable = command == "mods.enable";
            let file = args["file"].as_str().ok_or("MISSING_FILE")?;
            let m = instances::list_mods(&inst).into_iter().find(|m| m.file == file || m.file == format!("{file}.disabled")).ok_or("MOD_NOT_FOUND")?;
            if m.enabled != enable {
                instances::toggle_mod(&inst, &m).map_err(|e| e.0)?;
                toast(format!("服务器「{name}」{}了模组 {}，下次启动生效", if enable { "启用" } else { "停用" }, m.file.trim_end_matches(".disabled")), ToastKind::Warn);
            }
            Ok(json!({"file": m.file.trim_end_matches(".disabled"), "enabled": enable, "restart_required": true}))
        }
        "anticheat.scan" => Ok(anticheat(&inst, ctx)),
        "resourcepacks.list" => Ok(json!({"resourcepacks": resourcepacks(&inst)})),
        // Read-only: report our version, or check the launcher's OWN official
        // release feed. The server never provides a URL, binary or command; any
        // actual upgrade is confirmed by the user in the launcher.
        "launcher.version" => Ok(json!({
            "launcher": "Open Craft Launcher", "version": core::VERSION, "os": platform::os_name(), "arch": platform::arch(),
        })),
        "launcher.check" => match core::selfupdate::check(false) {
            Ok(Some(r)) => {
                toast(format!("服务器「{name}」提示：有新版本 {} 可用，可在「设置 → 关于」里更新", r.version), ToastKind::Info);
                Ok(json!({"current": core::VERSION, "latest": r.version, "update_available": true, "release_url": r.html_url}))
            }
            Ok(None) => Ok(json!({"current": core::VERSION, "update_available": false})),
            Err(e) => Err(format!("CHECK_FAILED: {e}")),
        },
        _ => crate::plugins::run_remote(command, args, &hook).unwrap_or_else(|| Err("UNKNOWN_COMMAND".into())),
    }
}

/// (id, version, name) from a mod jar's metadata.
fn mod_meta(path: &Path) -> (String, String, String) {
    let Ok(f) = std::fs::File::open(path) else { return Default::default() };
    let Ok(mut z) = zip::ZipArchive::new(f) else { return Default::default() };
    let mut read = |name: &str| -> Option<String> {
        let mut e = z.by_name(name).ok()?;
        let mut s = String::new();
        e.read_to_string(&mut s).ok()?;
        Some(s)
    };
    for n in ["fabric.mod.json", "quilt.mod.json"] {
        if let Some(s) = read(n) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                let q = &v["quilt_loader"];
                let id = v["id"].as_str().or(q["id"].as_str()).unwrap_or("").to_string();
                let ver = v["version"].as_str().or(q["version"].as_str()).unwrap_or("").to_string();
                let name = v["name"].as_str().or(q["metadata"]["name"].as_str()).unwrap_or("").to_string();
                return (id, ver, name);
            }
        }
    }
    for n in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Some(s) = read(n) {
            let get = |k: &str| regex::Regex::new(&format!(r#"(?m)^\s*{k}\s*=\s*"([^"]*)""#)).ok().and_then(|r| r.captures(&s).map(|c| c[1].to_string())).unwrap_or_default();
            let mut ver = get("version");
            if ver.contains("${") {
                ver = read("META-INF/MANIFEST.MF")
                    .and_then(|m| m.lines().find_map(|l| l.strip_prefix("Implementation-Version:").map(|v| v.trim().to_string())))
                    .unwrap_or_default();
            }
            return (get("modId"), ver, get("displayName"));
        }
    }
    Default::default()
}

fn mods_list(inst: &instances::Instance) -> Vec<Value> {
    instances::list_mods(inst)
        .into_iter()
        .map(|m| {
            let p = inst.mods_dir().join(&m.file);
            let (id, version, name) = mod_meta(&p);
            json!({"file": m.file.trim_end_matches(".disabled"), "enabled": m.enabled, "size": m.size, "sha1": net::sha1_file(&p), "id": id, "version": version, "name": name})
        })
        .collect()
}

fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.contains(['/', '\\', ':']) && !s.starts_with('.') && (s.ends_with(".jar") || s.ends_with(".zip"))
}

fn mods_install(inst: &instances::Instance, args: &Value) -> Result<Vec<String>, String> {
    let v = if let Some(id) = args["version"].as_str() {
        modrinth::version(id).map_err(|e| e.0)?
    } else if let Some(p) = args["project"].as_str() {
        modrinth::project_versions(p, Some(&inst.mc_version), Some(&inst.loader)).map_err(|e| e.0)?.into_iter().next().ok_or("NO_COMPATIBLE_VERSION")?
    } else if let Some(url) = args["url"].as_str() {
        if !url.starts_with("https://") {
            return Err("URL_MUST_BE_HTTPS".into());
        }
        let sha1 = args["sha1"].as_str().map(|s| s.to_lowercase()).filter(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()));
        let sha512 = args["sha512"].as_str().map(|s| s.to_lowercase()).filter(|s| s.len() == 128 && s.chars().all(|c| c.is_ascii_hexdigit()));
        if sha1.is_none() && sha512.is_none() {
            return Err("HASH_REQUIRED (sha1 或 sha512)".into());
        }
        let file = args["filename"].as_str().map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("").split('?').next().unwrap_or("").to_string());
        if !safe_name(&file) {
            return Err("BAD_FILENAME".into());
        }
        let tmp = crate::core::paths::tmp().join(format!("remote-{}-{file}", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        net::download(&net::Download::new(url.to_string(), tmp.clone()), None).map_err(|e| e.0)?;
        let too_big = std::fs::metadata(&tmp).map(|m| m.len() > 256 * 1024 * 1024).unwrap_or(true);
        let bytes = if too_big { Vec::new() } else { std::fs::read(&tmp).map_err(|e| e.to_string())? };
        let _ = std::fs::remove_file(&tmp);
        if too_big {
            return Err("TOO_LARGE".into());
        }
        use sha1::Digest;
        if let Some(h) = sha1 {
            if hex::encode(sha1::Sha1::digest(&bytes)) != h {
                return Err("HASH_MISMATCH".into());
            }
        }
        if let Some(h) = sha512 {
            if hex::encode(sha2::Sha512::digest(&bytes)) != h {
                return Err("HASH_MISMATCH".into());
            }
        }
        let dir = inst.mods_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(&file), &bytes).map_err(|e| e.to_string())?;
        return Ok(vec![file]);
    } else {
        return Err("MISSING_PROJECT_VERSION_OR_URL".into());
    };
    if !v.loaders.is_empty() && inst.loader != "vanilla" && !v.loaders.iter().any(|l| l == &inst.loader) {
        return Err(format!("INCOMPATIBLE_LOADER ({})", v.loaders.join(",")));
    }
    if !safe_name(&v.file_name) {
        return Err("BAD_FILENAME".into());
    }
    modrinth::install_into(&inst.id, "mod", &v, true, None).map_err(|e| e.0)?;
    Ok(vec![v.file_name])
}

fn flag_for(id: &str, file: &str) -> Option<&'static str> {
    let id = id.to_lowercase();
    if let Some((_, why)) = FLAGGED_IDS.iter().find(|(x, _)| *x == id) {
        return Some(why);
    }
    let f = file.to_lowercase();
    FLAGGED_FILES.iter().find(|x| f.contains(*x)).map(|_| "文件名疑似作弊模组")
}

fn anticheat(inst: &instances::Instance, ctx: &Ctx) -> Value {
    let mut flagged = vec![];
    let mods = instances::list_mods(inst);
    for m in mods.iter().filter(|m| m.enabled) {
        let (id, version, _) = mod_meta(&inst.mods_dir().join(&m.file));
        if let Some(why) = flag_for(&id, &m.file) {
            flagged.push(json!({"type": "mod", "file": m.file, "id": id, "version": version, "reason": why}));
        }
    }
    for a in ctx.jvm_args.iter().filter(|a| a.starts_with("-javaagent:")) {
        let lower = a.to_lowercase();
        if !lower.contains("authlib-injector") {
            flagged.push(json!({"type": "javaagent", "arg": a, "reason": "启动参数中有非 authlib-injector 的 Java Agent"}));
        }
    }
    for r in resourcepacks(inst) {
        let f = r["file"].as_str().unwrap_or("").to_lowercase();
        if r["enabled"].as_bool().unwrap_or(false) && (f.contains("xray") || f.contains("x-ray")) {
            flagged.push(json!({"type": "resourcepack", "file": r["file"], "reason": "X 光资源包"}));
        }
    }
    json!({
        "clean": flagged.is_empty(),
        "flagged": flagged,
        "mods": mods.iter().filter(|m| m.enabled).count(),
        "note": "启动器自查结果，仅供参考；修改过的客户端可以伪造结果",
    })
}

fn resourcepacks(inst: &instances::Instance) -> Vec<Value> {
    let dir = inst.game_dir().join("resourcepacks");
    let opts = std::fs::read_to_string(inst.game_dir().join("options.txt")).unwrap_or_default();
    let enabled_line = opts.lines().find_map(|l| l.strip_prefix("resourcePacks:")).unwrap_or("[]").to_string();
    let enabled: Vec<String> = serde_json::from_str(&enabled_line).unwrap_or_default();
    let mut out: Vec<Value> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let on = enabled.iter().any(|x| x == &format!("file/{name}"));
                    json!({"file": name, "size": e.metadata().map(|m| m.len()).unwrap_or(0), "enabled": on})
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    out
}

/* ---------------- server owners ---------------- */

fn owner_call(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let base = crate::ocauth::api_base()?;
    let token = config::get().network.token;
    if token.is_empty() {
        return Err("请先在「联机」页登录 OC 账号".into());
    }
    let auth = format!("Bearer {token}");
    let url = format!("{base}{path}");
    let agent = net::agent();
    let resp = match method {
        "GET" => agent.get(&url).header("Authorization", &auth).call(),
        "DELETE" => agent.delete(&url).header("Authorization", &auth).call(),
        _ => agent.post(&url).header("Authorization", &auth).send_json(body.unwrap_or(json!({}))),
    };
    let mut resp = resp.map_err(|e| format!("无法连接服务器：{e}"))?;
    let status = resp.status().as_u16();
    let v: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
    if status == 200 {
        Ok(v)
    } else {
        Err(v["message"].as_str().or(v["error"].as_str()).map(String::from).unwrap_or_else(|| format!("HTTP {status}")))
    }
}

pub fn owner_servers() -> Result<Vec<Value>, String> {
    Ok(owner_call("GET", "/api/remote/servers", None)?["servers"].as_array().cloned().unwrap_or_default())
}

pub fn owner_register(name: &str, address: &str) -> Result<Value, String> {
    Ok(owner_call("POST", "/api/remote/servers", Some(json!({"name": name, "address": address})))?["server"].clone())
}

/// Returns the API key (shown once).
pub fn owner_verify(id: &str) -> Result<String, String> {
    let v = owner_call("POST", &format!("/api/remote/servers/{id}/verify"), None)?;
    v["key"].as_str().map(String::from).ok_or_else(|| "服务器返回无效".into())
}

pub fn owner_delete(id: &str) -> Result<(), String> {
    owner_call("DELETE", &format!("/api/remote/servers/{id}"), None).map(|_| ())
}

/// Act as if the game had just connected to `address` (CLI / testing).
pub fn start_manual(instance: &str, address: &str, player: &str) {
    start(u64::MAX, Ctx { instance: instance.into(), player: player.into(), address: address.into(), jvm_args: vec![] });
}

/// For tests and the CLI: run a command locally as if a server sent it.
#[allow(dead_code)]
pub fn run_local(instance: &str, command: &str, args: &Value) -> Result<Value, String> {
    let ctx = Ctx { instance: instance.into(), player: String::new(), address: String::new(), jvm_args: vec![] };
    run(command, args, &ctx, &json!({"name": "local"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions() {
        assert_eq!(perm_for("info"), None);
        assert_eq!(perm_for("message"), None);
        assert_eq!(perm_for("mods.list"), Some("mods.read"));
        assert_eq!(perm_for("mods.install"), Some("mods.write"));
        assert_eq!(perm_for("mods.remove"), Some("mods.write"));
        assert_eq!(perm_for("anticheat.scan"), Some("anticheat"));
        assert_eq!(perm_for("launcher.version"), Some("launcher"));
        assert_eq!(perm_for("launcher.check"), Some("launcher"));
        assert_eq!(perm_for("myplugin.hello"), Some("plugins"));
    }

    #[test]
    fn file_names() {
        assert!(safe_name("sodium-0.5.11.jar"));
        assert!(!safe_name("../x.jar"));
        assert!(!safe_name("a/b.jar"));
        assert!(!safe_name(".hidden.jar"));
        assert!(!safe_name("run.sh"));
    }

    #[test]
    fn flags() {
        assert!(flag_for("wurst", "x.jar").is_some());
        assert!(flag_for("", "Meteor-Client-0.5.jar").is_some());
        assert!(flag_for("sodium", "sodium.jar").is_none());
        assert!(flag_for("futureproof", "futureproof.jar").is_none());
    }

    #[test]
    fn connecting_line() {
        let re = regex::Regex::new(r"Connecting to ([^\s,]+), ?(\d+)").unwrap();
        let c = re.captures("[12:00:01] [Render thread/INFO]: Connecting to mc.example.com, 25565").unwrap();
        assert_eq!((&c[1], &c[2]), ("mc.example.com", "25565"));
    }
}
