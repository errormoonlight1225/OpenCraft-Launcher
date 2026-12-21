//! Building the command line, starting the game and watching the process.

use super::{accounts, config, hooks, install, instances, java, paths, platform, sync, versions, Result, Task};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

pub const CP_SEP: &str = if cfg!(windows) { ";" } else { ":" };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warn,
    Error,
    Debug,
}

pub struct GameProcess {
    pub id: u64,
    pub instance: String,
    /// Player name the game was started with.
    pub player: String,
    /// Server given on the command line (quick play), if any.
    pub server: Option<String>,
    pub pid: u32,
    pub started: u64,
    child: Mutex<Option<Child>>,
    pub log: Mutex<Vec<(Level, String)>>,
    pub exit: Mutex<Option<i32>>,
    pub crash: Mutex<Option<CrashReport>>,
    pub window_shown: std::sync::atomic::AtomicBool,
}

impl GameProcess {
    pub fn kill(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
    pub fn running(&self) -> bool {
        self.exit.lock().unwrap().is_none()
    }
}

#[derive(Clone, Debug)]
pub struct CrashReport {
    pub reasons: Vec<String>,
    pub report_file: Option<PathBuf>,
    pub tail: Vec<String>,
}

/// Something that wants to see game output as it arrives (line = None: the game exited).
type LineObserver = Box<dyn Fn(&Arc<GameProcess>, Option<&str>) + Send + Sync>;
static OBSERVERS: OnceLock<Mutex<Vec<LineObserver>>> = OnceLock::new();

pub fn observe(f: impl Fn(&Arc<GameProcess>, Option<&str>) + Send + Sync + 'static) {
    OBSERVERS.get_or_init(|| Mutex::new(vec![])).lock().unwrap().push(Box::new(f));
}

fn notify(gp: &Arc<GameProcess>, line: Option<&str>) {
    if let Some(o) = OBSERVERS.get() {
        for f in o.lock().unwrap().iter() {
            f(gp, line);
        }
    }
}

static PROCS: OnceLock<Mutex<Vec<Arc<GameProcess>>>> = OnceLock::new();
pub fn processes() -> Vec<Arc<GameProcess>> {
    PROCS.get_or_init(|| Mutex::new(vec![])).lock().unwrap().clone()
}
pub fn clear_finished() {
    PROCS.get_or_init(|| Mutex::new(vec![])).lock().unwrap().retain(|p| p.running());
}

pub struct Options {
    pub server: Option<String>,
    pub demo: bool,
}

fn substitute(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = s.to_string();
    if out.contains("${") {
        for (k, v) in vars {
            let pat = format!("${{{k}}}");
            if out.contains(&pat) {
                out = out.replace(&pat, v);
            }
        }
    }
    out
}

fn collect_args(list: Option<&Value>, arch: &str, features: &Value, vars: &HashMap<&str, String>) -> Vec<String> {
    let mut out = vec![];
    for a in list.and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        match &a {
            Value::String(s) => out.push(substitute(s, vars)),
            Value::Object(_) => {
                if !platform::rules_allow(a.get("rules"), arch, features) {
                    continue;
                }
                match &a["value"] {
                    Value::String(s) => out.push(substitute(s, vars)),
                    Value::Array(v) => out.extend(v.iter().filter_map(|x| x.as_str()).map(|s| substitute(s, vars))),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

/// Per-OS JVM tuning (G1 flags, platform quirks).
pub fn optimized_jvm_args(java_major: u32, mem_mb: u32, loader: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "-XX:+UseG1GC",
        "-XX:+ParallelRefProcEnabled",
        "-XX:MaxGCPauseMillis=200",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+DisableExplicitGC",
        "-XX:G1NewSizePercent=30",
        "-XX:G1MaxNewSizePercent=40",
        "-XX:G1ReservePercent=20",
        "-XX:G1MixedGCCountTarget=4",
        "-XX:InitiatingHeapOccupancyPercent=15",
        "-XX:G1MixedGCLiveThresholdPercent=90",
        "-XX:SurvivorRatio=32",
        "-XX:+PerfDisableSharedMem",
        "-XX:MaxTenuringThreshold=1",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    v.push(if mem_mb >= 12288 { "-XX:G1HeapRegionSize=16M".into() } else { "-XX:G1HeapRegionSize=8M".into() });
    if java_major >= 17 {
        v.push("-XX:+UseStringDeduplication".into());
    }
    match platform::os_name() {
        "linux" => {
            if java_major >= 11 {
                v.push("-XX:+UseTransparentHugePages".into());
            }
        }
        "osx" => {
            // Forge's early progress window crashes on macOS.
            if loader == "forge" || loader == "neoforge" {
                v.push("-Dfml.earlyprogresswindow=false".into());
            }
        }
        "windows" => {
            v.push("-Dsun.stdout.encoding=UTF-8".into());
        }
        _ => {}
    }
    v
}

fn split_args(s: &str) -> Vec<String> {
    // Simple shell-like split honouring double quotes.
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    for c in s.chars() {
        match c {
            '"' => q = !q,
            c if c.is_whitespace() && !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub struct Prepared {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub player: String,
}

/// Install everything and build the command line for an instance.
pub fn prepare(id: &str, opts: &Options, task: Option<&Task>) -> Result<Prepared> {
    let inst = instances::load(id).ok_or("找不到实例")?;
    let cfg = config::get();
    let game_dir = paths::ensure(inst.game_dir());

    if !inst.settings.sync_url.is_empty() {
        if let Some(t) = task {
            t.stage("同步服务器模组");
        }
        if let Err(e) = sync::sync_instance(id, None, task) {
            log::warn!("sync failed: {e}");
            if let Some(t) = task {
                t.detail(format!("同步失败：{e}"));
            }
        }
    }

    if let Some(t) = task {
        t.stage("解析版本");
    }
    let version = versions::resolve(id)?;
    let prepared = install::install(&version, &game_dir, task)?;
    let arch = prepared.arch.clone();

    if let Some(t) = task {
        t.stage("准备 Java");
    }
    let java_bin = java::resolve(&version, &arch, Some(&inst.settings.java_path), task)?;
    let java_major = java::probe(&java_bin).map(|j| j.major).unwrap_or(8);

    if let Some(t) = task {
        t.stage("登录账户");
    }
    let auth = accounts::launch_auth(cfg.selected_account.as_deref())?;

    if let Some(t) = task {
        t.stage("解压本地库");
    }
    let natives = paths::natives(id);
    install::extract_natives(&prepared.natives, &natives)?;

    let mut cp: Vec<String> = prepared.classpath.iter().map(|p| p.display().to_string()).collect();
    if prepared.client_jar.exists() {
        cp.push(prepared.client_jar.display().to_string());
    }

    let width = if inst.settings.width > 0 { inst.settings.width } else { cfg.width };
    let height = if inst.settings.height > 0 { inst.settings.height } else { cfg.height };
    let assets_index = version.pointer("/assetIndex/id").and_then(|v| v.as_str()).or(version["assets"].as_str()).unwrap_or("legacy").to_string();
    let game_assets = {
        let virt = paths::assets().join("virtual").join(&assets_index);
        if virt.exists() {
            virt
        } else if assets_index == "pre-1.6" || assets_index == "legacy" && game_dir.join("resources").exists() {
            game_dir.join("resources")
        } else {
            paths::assets()
        }
    };
    let server = opts.server.clone().or_else(|| Some(inst.settings.server.clone()).filter(|s| !s.is_empty()));
    let quick_play = version.pointer("/arguments/game").map(|g| g.to_string().contains("quickPlayMultiplayer")).unwrap_or(false);

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", auth.name.clone());
    vars.insert("version_name", id.to_string());
    vars.insert("game_directory", game_dir.display().to_string());
    vars.insert("assets_root", paths::assets().display().to_string());
    vars.insert("game_assets", game_assets.display().to_string());
    vars.insert("assets_index_name", assets_index);
    vars.insert("auth_uuid", auth.uuid.clone());
    vars.insert("auth_access_token", auth.access_token.clone());
    vars.insert("auth_session", format!("token:{}:{}", auth.access_token, auth.uuid));
    vars.insert("auth_xuid", if auth.xuid.is_empty() { "0".into() } else { auth.xuid.clone() });
    vars.insert("clientid", "0".into());
    vars.insert("user_type", auth.user_type.clone());
    vars.insert("user_properties", "{}".into());
    vars.insert("version_type", "OpenCraft".into());
    vars.insert("natives_directory", natives.display().to_string());
    vars.insert("launcher_name", "OpenCraftLauncher".into());
    vars.insert("launcher_version", super::VERSION.into());
    vars.insert("classpath", cp.join(CP_SEP));
    vars.insert("classpath_separator", CP_SEP.into());
    vars.insert("library_directory", paths::libraries().display().to_string());
    vars.insert("primary_jar", prepared.client_jar.display().to_string());
    vars.insert("resolution_width", width.to_string());
    vars.insert("resolution_height", height.to_string());
    vars.insert("quickPlayMultiplayer", server.clone().unwrap_or_default());
    vars.insert("quick_play_multiplayer", server.clone().unwrap_or_default());
    vars.insert("quickPlayPath", game_dir.join("quickPlay.json").display().to_string());
    vars.insert("quick_play_path", game_dir.join("quickPlay.json").display().to_string());

    let features = json!({
        "has_custom_resolution": !cfg.fullscreen,
        "is_quick_play_multiplayer": quick_play && server.is_some(),
        "is_demo_user": opts.demo,
    });

    let mem = if inst.settings.memory_mb > 0 {
        inst.settings.memory_mb
    } else if cfg.memory_mb > 0 {
        cfg.memory_mb
    } else {
        config::auto_memory_mb()
    };

    let mut jvm: Vec<String> = vec![format!("-Xmx{mem}m"), format!("-Xms{}m", (mem / 2).clamp(256, 2048).min(mem))];
    if cfg.optimize {
        jvm.extend(optimized_jvm_args(java_major, mem, &inst.loader));
    }
    if let Some(arg) = version.pointer("/logging/client/argument").and_then(|v| v.as_str()) {
        if let Some(p) = &prepared.log_config {
            jvm.push(arg.replace("${path}", &p.display().to_string()));
        }
    }
    jvm.push("-Dfile.encoding=UTF-8".into());
    jvm.push("-Dstdout.encoding=UTF-8".into());
    jvm.push("-Dstderr.encoding=UTF-8".into());
    jvm.push("-Dlog4j2.formatMsgNoLookups=true".into());
    jvm.extend(auth.jvm.clone());
    if let Some(a) = super::agent::jvm_arg(&inst, &version, &game_dir, task) {
        jvm.push(a);
    }
    jvm.extend(split_args(&cfg.jvm_args));
    jvm.extend(split_args(&inst.settings.jvm_args));

    let mut game: Vec<String>;
    if version.get("arguments").is_some() {
        let vjvm = collect_args(version.pointer("/arguments/jvm"), &arch, &features, &vars);
        if !vjvm.iter().any(|a| a.starts_with("-Djava.library.path")) {
            jvm.push(format!("-Djava.library.path={}", natives.display()));
        }
        jvm.extend(vjvm);
        game = collect_args(version.pointer("/arguments/game"), &arch, &features, &vars);
    } else {
        if platform::os_name() == "osx" {
            jvm.push("-XstartOnFirstThread".into());
        }
        if platform::os_name() == "windows" {
            jvm.push("-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump".into());
        }
        if arch == "ia32" {
            jvm.push("-Xss1M".into());
        }
        jvm.push(format!("-Djava.library.path={}", natives.display()));
        jvm.push("-cp".into());
        jvm.push(cp.join(CP_SEP));
        game = version["minecraftArguments"].as_str().unwrap_or("").split_whitespace().map(|s| substitute(s, &vars)).collect();
        if !cfg.fullscreen {
            game.extend(["--width".into(), width.to_string(), "--height".into(), height.to_string()]);
        }
    }
    if cfg.fullscreen {
        game.push("--fullscreen".into());
    }
    if let Some(s) = &server {
        if !quick_play {
            let (h, p) = s.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map(|(h, p)| (h.to_string(), p.to_string())).unwrap_or((s.clone(), "25565".into()));
            game.extend(["--server".into(), h, "--port".into(), p]);
        }
    }
    game.extend(split_args(&cfg.game_args));
    game.extend(split_args(&inst.settings.game_args));

    // Plugins can rewrite the command line.
    let mut ctx = json!({
        "instance": id, "minecraft": inst.mc_version, "loader": inst.loader,
        "java": java_bin.display().to_string(), "java_major": java_major, "memory_mb": mem, "jvm": jvm, "game": game, "game_dir": game_dir.display().to_string(),
        "main_class": version["mainClass"],
    });
    hooks::emit("launch:before", &mut ctx);
    let jvm: Vec<String> = ctx["jvm"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or(jvm);
    let game: Vec<String> = ctx["game"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or(game);
    let main_class = ctx["main_class"].as_str().unwrap_or("net.minecraft.client.main.Main").to_string();
    let java_bin = ctx["java"].as_str().map(PathBuf::from).unwrap_or(java_bin);

    let mut args = jvm;
    args.push(main_class);
    args.extend(game);

    let mut env = vec![];
    if cfg.optimize && platform::os_name() == "linux" {
        env.push(("__GL_THREADED_OPTIMIZATIONS".into(), "1".into()));
        env.push(("mesa_glthread".into(), "true".into()));
    }
    Ok(Prepared { java: java_bin, args, cwd: game_dir, env, player: auth.name.clone() })
}

fn classify(line: &str) -> Level {
    let l = line.to_ascii_uppercase();
    if l.contains("/ERROR]") || l.contains("[ERROR]") || l.contains("EXCEPTION") || l.starts_with("\tAT ") || l.contains("/FATAL]") {
        Level::Error
    } else if l.contains("/WARN]") || l.contains("[WARN]") {
        Level::Warn
    } else if l.contains("/DEBUG]") {
        Level::Debug
    } else {
        Level::Info
    }
}

/// Turns log4j's XMLLayout output (used by the official log configs) back
/// into readable "[time] [thread/LEVEL]: message" lines.
#[derive(Default)]
struct Log4jXml {
    in_event: bool,
    head: String,
    body: String,
    in_cdata: bool,
}

fn xml_attr(s: &str, name: &str) -> String {
    let key = format!("{name}=\"");
    s.find(&key).and_then(|i| s[i + key.len()..].split('"').next()).unwrap_or("").to_string()
}

impl Log4jXml {
    fn feed(&mut self, line: String) -> Vec<String> {
        let t = line.trim_start();
        if !self.in_event {
            if t.starts_with("<log4j:Event") {
                self.in_event = true;
                self.head = t.to_string();
                self.body.clear();
                return vec![];
            }
            return vec![line];
        }
        if self.in_cdata {
            if let Some(i) = line.find("]]>") {
                self.body.push('\n');
                self.body.push_str(&line[..i]);
                self.in_cdata = false;
            } else {
                self.body.push('\n');
                self.body.push_str(&line);
            }
            return vec![];
        }
        if let Some(i) = t.find("<![CDATA[") {
            let rest = &t[i + 9..];
            if !self.body.is_empty() {
                self.body.push('\n');
            }
            match rest.find("]]>") {
                Some(j) => self.body.push_str(&rest[..j]),
                None => {
                    self.body.push_str(rest);
                    self.in_cdata = true;
                }
            }
            return vec![];
        }
        if t.starts_with("</log4j:Event>") {
            self.in_event = false;
            let ts: u64 = xml_attr(&self.head, "timestamp").parse().unwrap_or(0);
            let secs = (ts / 1000) % 86400;
            let prefix = format!("[{:02}:{:02}:{:02}] [{}/{}]: ", secs / 3600, secs / 60 % 60, secs % 60, xml_attr(&self.head, "thread"), xml_attr(&self.head, "level"));
            let body = std::mem::take(&mut self.body);
            let mut out = vec![];
            for (n, l) in body.trim_end().lines().enumerate() {
                out.push(if n == 0 { format!("{prefix}{l}") } else { l.to_string() });
            }
            return out;
        }
        vec![]
    }
}

/// Launch an instance (runs inside a task).
pub fn launch(id: &str, opts: Options, task: &Task) -> Result<Arc<GameProcess>> {
    let p = prepare(id, &opts, Some(task))?;
    task.check()?;
    task.stage("启动游戏");
    let mut cmd = java::command(&p.java);
    cmd.args(&p.args).current_dir(&p.cwd).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    for (k, v) in &p.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    if config::get().optimize {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000 | 0x00008000); // CREATE_NO_WINDOW | ABOVE_NORMAL_PRIORITY_CLASS
    }
    cmd.env_remove(super::curseforge::KEY_ENV);
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 Java：{e}"))?;
    super::config::update(|c| c.launch_count += 1);
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let gp = Arc::new(GameProcess {
        id: SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
        instance: id.to_string(),
        player: p.player.clone(),
        server: opts.server.clone(),
        pid,
        started: platform::now_ms(),
        child: Mutex::new(Some(child)),
        log: Mutex::new(vec![(Level::Info, format!("[OpenCraft] {} {}", p.java.display(), redact(&p.args).join(" ")))]),
        exit: Mutex::new(None),
        crash: Mutex::new(None),
        window_shown: std::sync::atomic::AtomicBool::new(false),
    });
    PROCS.get_or_init(|| Mutex::new(vec![])).lock().unwrap().push(gp.clone());
    let _ = instances::update(id, |s| s.last_played = platform::now_ms());

    let readers: Vec<_> = [stdout.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), stderr.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)]
        .into_iter()
        .flatten()
        .map(|r| {
            let gp = gp.clone();
            std::thread::spawn(move || {
                let mut xml = Log4jXml::default();
                for raw in BufReader::new(r).lines().map_while(|l| l.ok()) {
                    for line in xml.feed(raw) {
                        if line.contains("Backend library: LWJGL") || line.contains("OpenAL initialized") || line.contains("Created: ") && line.contains("-atlas") {
                            gp.window_shown.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                        notify(&gp, Some(&line));
                        let mut l = gp.log.lock().unwrap();
                        l.push((classify(&line), line));
                        if l.len() > 20000 {
                            l.drain(0..5000);
                        }
                    }
                }
            })
        })
        .collect();

    let gp2 = gp.clone();
    let gdir = p.cwd.clone();
    let inst_id = id.to_string();
    std::thread::spawn(move || {
        let code = loop {
            let r = gp2.child.lock().unwrap().as_mut().map(|c| c.try_wait());
            match r {
                Some(Ok(Some(st))) => break st.code().unwrap_or(-1),
                Some(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(300)),
                _ => break -1,
            }
        };
        for r in readers {
            let _ = r.join();
        }
        let secs = (platform::now_ms() - gp2.started) / 1000;
        let _ = instances::update(&inst_id, |s| s.play_time += secs);
        if code != 0 {
            let tail: Vec<String> = gp2.log.lock().unwrap().iter().rev().take(400).map(|(_, l)| l.clone()).collect::<Vec<_>>().into_iter().rev().collect();
            *gp2.crash.lock().unwrap() = Some(analyze_crash(&gdir, &tail, gp2.started));
        }
        *gp2.exit.lock().unwrap() = Some(code);
        notify(&gp2, None);
        let mut ctx = json!({"instance": inst_id, "code": code, "seconds": secs});
        hooks::emit("game:exit", &mut ctx);
        super::request_repaint();
    });
    let mut ctx = json!({"instance": id, "pid": pid});
    hooks::emit("launch:after", &mut ctx);
    Ok(gp)
}

fn redact(args: &[String]) -> Vec<String> {
    let mut out = args.to_vec();
    for i in 0..out.len() {
        if out[i] == "--accessToken" && i + 1 < out.len() {
            out[i + 1] = "******".into();
        }
    }
    out
}

/// Known crash causes from the log tail and the newest crash report.
pub fn analyze_crash(game_dir: &Path, tail: &[String], since: u64) -> CrashReport {
    let mut text = tail.join("\n");
    let mut report_file = None;
    if let Ok(rd) = std::fs::read_dir(game_dir.join("crash-reports")) {
        let newest = rd
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?.modified().ok()?;
                let ms = m.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
                (ms >= since).then_some((ms, e.path()))
            })
            .max_by_key(|(t, _)| *t);
        if let Some((_, p)) = newest {
            if let Ok(s) = std::fs::read_to_string(&p) {
                text.push('\n');
                text.push_str(&s);
            }
            report_file = Some(p);
        }
    }
    let rules: &[(&str, &str)] = &[
        ("java.lang.OutOfMemoryError", "内存不足：请在设置中调高游戏内存，或关闭部分模组"),
        ("Could not reserve enough space for", "无法分配内存：可能使用了 32 位 Java，或内存设置超过了可用内存"),
        ("UnsupportedClassVersionError", "Java 版本过低：此版本或模组需要更新的 Java"),
        ("class file version", "Java 版本不匹配：请更换 Java 版本"),
        ("Unrecognized VM option", "JVM 参数错误：请检查自定义 JVM 参数"),
        ("Pixel format not accelerated", "显卡驱动不支持 OpenGL：请更新显卡驱动"),
        ("GLFW error 65542", "显卡驱动不支持 OpenGL：请更新显卡驱动"),
        ("EXCEPTION_ACCESS_VIOLATION", "本地代码崩溃：通常与显卡驱动或不兼容的模组有关"),
        ("Incompatible mods found", "模组不兼容（Fabric/Quilt）：请查看日志中列出的模组"),
        ("Mod resolution failed", "模组依赖解析失败：缺少前置模组或版本不匹配"),
        ("Missing or unsupported mandatory dependencies", "缺少前置模组：请安装日志中提到的依赖"),
        ("DuplicateModsFoundException", "存在重复的模组，请删除多余的副本"),
        ("Found duplicate mods", "存在重复的模组，请删除多余的副本"),
        ("ModLoadingException", "模组加载失败：请查看崩溃报告中提到的模组"),
        ("Mixin apply failed", "Mixin 注入失败：某个模组与当前版本或其他模组不兼容"),
        ("java.lang.NoSuchMethodError", "方法不存在：通常是模组与游戏/加载器版本不匹配"),
        ("java.lang.ClassNotFoundException", "找不到类：可能缺少前置模组或文件损坏"),
        ("Failed to load native library", "本地库加载失败：可尝试删除 natives 文件夹后重试"),
        ("Address already in use", "端口被占用"),
    ];
    let mut reasons: Vec<String> = rules.iter().filter(|(k, _)| text.contains(k)).map(|(_, v)| v.to_string()).collect();
    if let Some(c) = regex::Regex::new(r"Description: (.+)").ok().and_then(|r| r.captures(&text)) {
        reasons.push(format!("崩溃描述：{}", &c[1]));
    }
    if reasons.is_empty() {
        reasons.push("未能自动识别原因，请查看日志或崩溃报告".into());
    }
    reasons.dedup();
    CrashReport { reasons, report_file, tail: tail.iter().rev().take(60).rev().cloned().collect() }
}

/// Write a launch script (.bat / .sh) for an instance.
pub fn export_script(id: &str, out: &Path) -> Result<()> {
    let p = prepare(id, &Options { server: None, demo: false }, None)?;
    let q = |s: &str| {
        if cfg!(windows) {
            format!("\"{}\"", s.replace('"', "\\\""))
        } else {
            format!("'{}'", s.replace('\'', "'\\''"))
        }
    };
    let args = redact(&p.args);
    let body = if cfg!(windows) {
        format!(
            "@echo off\r\nchcp 65001 >nul\r\ncd /d {}\r\n{} {}\r\npause\r\n",
            q(&p.cwd.display().to_string()),
            q(&p.java.display().to_string()),
            args.iter().map(|a| q(a)).collect::<Vec<_>>().join(" ")
        )
    } else {
        format!("#!/bin/sh\ncd {}\nexec {} {}\n", q(&p.cwd.display().to_string()), q(&p.java.display().to_string()), args.iter().map(|a| q(a)).collect::<Vec<_>>().join(" "))
    };
    std::fs::write(out, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn log4j_xml() {
        let mut x = super::Log4jXml::default();
        let mut out = vec![];
        for l in [
            r#"<log4j:Event logger="a" timestamp="3723000" level="WARN" thread="Render thread">"#,
            "  <log4j:Message><![CDATA[hello]]></log4j:Message>",
            "  <log4j:Throwable><![CDATA[java.lang.X: y",
            "\tat foo",
            "]]></log4j:Throwable>",
            "</log4j:Event>",
            "plain",
        ] {
            out.extend(x.feed(l.to_string()));
        }
        assert_eq!(out[0], "[01:02:03] [Render thread/WARN]: hello");
        assert_eq!(out[1], "java.lang.X: y");
        assert_eq!(out[2], "\tat foo");
        assert_eq!(out.last().unwrap(), "plain");
    }
}
