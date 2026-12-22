//! Persistent launcher configuration (config.json).

use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};

pub const OFFICIAL_SOURCE: &str = "https://raw.githubusercontent.com/errormoonlight1225/OpenCraft-Launcher/main/plugin-source/index.json";
pub const OFFICIAL_SOURCE_CDN: &str = "https://cdn.jsdelivr.net/gh/errormoonlight1225/OpenCraft-Launcher@main/plugin-source/index.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct GameDir {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Layout: opencraft | pcl | hmcl | prism | bakaxl (or a plugin theme id)
    pub layout: String,
    /// Theme id (layout preset or plugin theme)
    pub theme: String,
    /// "auto" | "light" | "dark"
    pub mode: String,
    pub accent: Option<String>,
    pub native_titlebar: bool,
    pub reduce_motion: bool,
    pub game_dir: String,
    /// Game folders added by the user (see core::gamedirs).
    pub game_dirs: Vec<GameDir>,
    pub java_path: String,
    pub java_auto_download: bool,
    /// 0 = automatic
    pub memory_mb: u32,
    pub jvm_args: String,
    pub game_args: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// official | bmclapi | auto
    pub mirror: String,
    pub concurrency: usize,
    /// Threads per file for large downloads (HTTP Range segments).
    pub download_threads: usize,
    pub selected_account: Option<String>,
    pub selected_instance: Option<String>,
    pub ms_client_id: String,
    /// Apply per-OS JVM / process optimisations
    pub optimize: bool,
    /// Keep the launcher open / hide / close after the game starts
    pub after_launch: String,
    pub show_snapshots: bool,
    pub show_old: bool,
    pub plugin_sources: Vec<String>,
    pub disabled_plugins: Vec<String>,
    pub network: NetworkConfig,
    /// OC remote service (servers sending commands to the launcher).
    pub remote: RemoteConfig,
    /// Prism layout: theme / icon theme / background cat (like Prism's
    /// Settings → Launcher → User Interface).
    pub prism: PrismConfig,
    pub tips: bool,
    pub background: String,
    pub dont_click_count: u32,
    pub version_isolation: bool,
    /// How many times the game was started (百宝箱 → 查看启动计数).
    pub launch_count: u64,
    /// notify | download | install_on_exit | off (PCL CE's 自动更新设置).
    pub update_mode: String,
    /// release | beta
    pub update_channel: String,
    /// Prism's 「跳过此版本」.
    pub update_skipped: String,
    /// Beta: OpenCraft Agent (AI control over MCP, F9 world download).
    pub agent: AgentConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AgentConfig {
    /// Let AI tools see and control the game through `--mcp`.
    pub mcp: bool,
    /// F9 world download in vanilla 1.18+.
    pub worlddl: bool,
    /// Version of the notice the player accepted.
    pub accepted: u32,
    /// In-game features (HUD modules, zoom, fullbright, toggle sprint).
    pub ingame: bool,
    pub hud: HudConfig,
}

/// In-game HUD settings; written to `agent/hud.json`, which a running game
/// re-reads within a second.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HudConfig {
    /// Show the HUD (right shift toggles it in game).
    pub enabled: bool,
    /// auto (follow the game's language) | en | zh
    pub lang: String,
    /// Text colour, 0xRRGGBB.
    pub color: u32,
    pub background: bool,
    pub fullbright: bool,
    pub toggle_sprint: bool,
    pub toggle_sneak: bool,
    pub zoom_factor: u32,
    /// GLFW key codes.
    pub key_zoom: i32,
    pub key_hud: i32,
    pub key_fullbright: i32,
    pub key_freelook: i32,
    pub key_waypoint: i32,
    /// Hold the key to look around without turning.
    pub freelook: bool,
    /// The mouse wheel changes the zoom while zooming.
    pub zoom_scroll: bool,
    /// Client-side time: off | day | noon | sunset | night | midnight
    pub time: String,
    /// Client-side weather: off | clear | rain | thunder
    pub weather: String,
    pub modules: Vec<HudModule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HudModule {
    pub id: String,
    pub on: bool,
    /// tl | tr | ml | mr | bl | br | tc
    pub pos: String,
}

/// Every HUD module, in drawing order, with its default state and place.
pub const HUD_MODULES: &[(&str, bool, &str)] = &[
    ("death", false, "tr"),
    ("health", false, "tr"),
    ("durability", false, "tr"),
    ("session", false, "br"),
    ("block", false, "tc"),
    ("crosshair", false, "tc"),
    ("fps", true, "tl"),
    ("cps", true, "tl"),
    ("ping", false, "tl"),
    ("keystrokes", true, "tl"),
    ("coords", true, "tl"),
    ("toggles", true, "tl"),
    ("clock", false, "tl"),
    ("server", false, "tl"),
    ("speed", false, "tl"),
    ("day", false, "tl"),
    ("memory", false, "tl"),
    ("reach", false, "tl"),
    ("combo", false, "tl"),
    ("saturation", false, "tl"),
    ("items", false, "tl"),
    ("packs", false, "tl"),
    ("waypoints", true, "tl"),
    ("effects", true, "ml"),
    ("armor", true, "mr"),
    ("target", false, "mr"),
    ("compass", false, "tc"),
];

impl Default for HudConfig {
    fn default() -> Self {
        HudConfig {
            enabled: true,
            lang: "auto".into(),
            color: 0xFFFFFF,
            background: true,
            fullbright: false,
            toggle_sprint: false,
            toggle_sneak: false,
            zoom_factor: 4,
            key_zoom: 67,
            key_hud: 344,
            key_fullbright: 71,
            key_freelook: 342,
            key_waypoint: 66,
            freelook: true,
            zoom_scroll: true,
            time: "off".into(),
            weather: "off".into(),
            modules: HUD_MODULES.iter().map(|(id, on, pos)| HudModule { id: id.to_string(), on: *on, pos: pos.to_string() }).collect(),
        }
    }
}

impl HudConfig {
    /// Modules in the saved order, followed by any added in a later version.
    pub fn modules(&self) -> Vec<HudModule> {
        let mut out: Vec<HudModule> = self.modules.iter().filter(|m| HUD_MODULES.iter().any(|(id, ..)| *id == m.id)).cloned().collect();
        for (id, on, pos) in HUD_MODULES {
            if !out.iter().any(|m| m.id == *id) {
                out.push(HudModule { id: id.to_string(), on: *on, pos: pos.to_string() });
            }
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrismConfig {
    /// system | fusion | dark | bright | custom:<folder in themes/>
    pub theme: String,
    /// colored | bold | fill | flat | light | dark
    pub icons: String,
    /// "" (built-in cat), "none", or the name of an image / folder in catpacks/
    pub cat: String,
    /// 0-100
    pub cat_opacity: u8,
    /// Toggled by the cat button in the toolbar.
    pub cat_hidden: bool,
}

impl Default for PrismConfig {
    fn default() -> Self {
        Self { theme: "system".into(), icons: "colored".into(), cat: String::new(), cat_opacity: 100, cat_hidden: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub enabled: bool,
    pub accepted_terms: u32,
    pub server: String,
    pub nickname: String,
    pub force_relay: bool,
    /// OC session token (from /api/auth/*); empty = not signed in
    pub token: String,
    /// Signed-in account: display name and kind (oc | mojang | ygg)
    pub user_name: String,
    pub user_kind: String,
}

/// OC remote service settings. Off by default; the player accepts the
/// disclaimer, picks which kinds of commands are allowed, and trusts servers
/// one by one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteConfig {
    pub enabled: bool,
    pub accepted_disclaimer: u32,
    /// Allowed permissions, see `remote::PERMS`.
    pub perms: Vec<String>,
    /// Servers the player answered for: id → allowed or not.
    pub servers: Vec<RemoteServer>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RemoteServer {
    pub id: String,
    pub name: String,
    pub address: String,
    pub allow: bool,
    pub since: u64,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self { enabled: false, accepted_disclaimer: 0, perms: vec!["mods.read".into(), "anticheat".into(), "resourcepacks".into()], servers: vec![] }
    }
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self { enabled: false, accepted_terms: 0, server: String::new(), nickname: String::new(), force_relay: false, token: String::new(), user_name: String::new(), user_kind: String::new() }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            layout: "opencraft".into(),
            theme: "opencraft".into(),
            mode: "light".into(),
            accent: None,
            native_titlebar: false,
            reduce_motion: false,
            game_dir: String::new(),
            game_dirs: Vec::new(),
            java_path: String::new(),
            java_auto_download: true,
            memory_mb: 0,
            jvm_args: String::new(),
            game_args: String::new(),
            width: 854,
            height: 480,
            fullscreen: false,
            mirror: "auto".into(),
            concurrency: 32,
            download_threads: 8,
            selected_account: None,
            selected_instance: None,
            ms_client_id: String::new(),
            optimize: true,
            after_launch: "keep".into(),
            show_snapshots: false,
            show_old: false,
            plugin_sources: vec![OFFICIAL_SOURCE.into()],
            disabled_plugins: vec![],
            network: NetworkConfig::default(),
            remote: RemoteConfig::default(),
            prism: PrismConfig::default(),
            tips: true,
            background: String::new(),
            dont_click_count: 0,
            launch_count: 0,
            update_mode: "notify".into(),
            update_channel: "release".into(),
            update_skipped: String::new(),
            agent: AgentConfig::default(),
            version_isolation: true,
        }
    }
}

static CFG: OnceLock<RwLock<Config>> = OnceLock::new();

fn cell() -> &'static RwLock<Config> {
    CFG.get_or_init(|| {
        let c: Config = std::fs::read_to_string(super::paths::config_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        super::paths::set_game(if c.game_dir.is_empty() { None } else { Some(c.game_dir.clone().into()) });
        RwLock::new(c)
    })
}

pub fn get() -> Config {
    cell().read().unwrap().clone()
}

pub fn update(f: impl FnOnce(&mut Config)) {
    {
        let mut c = cell().write().unwrap();
        f(&mut c);
        super::paths::set_game(if c.game_dir.is_empty() { None } else { Some(c.game_dir.clone().into()) });
    }
    // Writing is batched: a slider being dragged changes the config on every
    // frame, and a synchronous file write per frame made the UI stutter.
    DIRTY.store(true, std::sync::atomic::Ordering::SeqCst);
    start_saver();
}

static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn start_saver() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_millis(300));
            flush();
        });
    });
}

/// Write pending changes now (called on exit; the saver thread calls it too).
pub fn flush() {
    if DIRTY.swap(false, std::sync::atomic::Ordering::SeqCst) {
        let c = cell().read().unwrap().clone();
        save(&c);
    }
}

fn save(c: &Config) {
    let p = super::paths::config_file();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(c).unwrap()).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// Microsoft OAuth client id: config → env → compile-time.
pub fn ms_client_id() -> Option<String> {
    let c = get().ms_client_id;
    if !c.trim().is_empty() {
        return Some(c.trim().to_string());
    }
    if let Ok(v) = std::env::var("OCL_MS_CLIENT_ID") {
        if !v.is_empty() {
            return Some(v);
        }
    }
    option_env!("OCL_MS_CLIENT_ID").filter(|s| !s.is_empty()).map(|s| s.to_string())
}

/// Automatic heap size based on physical memory.
pub fn auto_memory_mb() -> u32 {
    let total = super::platform::total_memory_mb();
    let free = super::platform::free_memory_mb();
    let want = if total >= 32768 {
        8192
    } else if total >= 16384 {
        6144
    } else if total >= 8192 {
        4096
    } else if total >= 4096 {
        2048
    } else {
        1024
    };
    // Don't take more than ~70% of what is free right now, but at least 1 GiB.
    want.min(((free as f64 * 0.7) as u64).max(1024) as u32).max(1024)
}
