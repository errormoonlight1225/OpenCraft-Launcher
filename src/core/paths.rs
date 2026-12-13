//! Launcher data locations.
//!
//! Data lives in the per-user application data directory unless a file named
//! `portable` (or a folder `OpenCraftData`) sits next to the executable, in
//! which case everything is kept beside the launcher (PCL-style portable mode).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DATA: OnceLock<PathBuf> = OnceLock::new();
static GAME: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

pub fn data() -> PathBuf {
    DATA.get_or_init(|| {
        if let Ok(d) = std::env::var("OCL_DATA_DIR") {
            return PathBuf::from(d);
        }
        let exe = exe_dir();
        if exe.join("portable").exists() || exe.join("OpenCraftData").is_dir() {
            return exe.join("OpenCraftData");
        }
        dirs::data_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))).join("OpenCraftLauncher")
    })
    .clone()
}

pub fn ensure(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref().to_path_buf();
    let _ = std::fs::create_dir_all(&p);
    p
}

/// The shared `.minecraft` directory.
pub fn game() -> PathBuf {
    if let Some(g) = GAME.read().unwrap().clone() {
        return g;
    }
    data().join(".minecraft")
}

pub fn set_game(dir: Option<PathBuf>) {
    *GAME.write().unwrap() = dir.filter(|d| !d.as_os_str().is_empty());
}

/// Well-known `.minecraft` locations of the official launcher, offered as presets.
pub fn official_game_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        dirs::config_dir().unwrap_or_default().join(".minecraft")
    } else if cfg!(target_os = "macos") {
        dirs::data_dir().unwrap_or_default().join("minecraft")
    } else {
        dirs::home_dir().unwrap_or_default().join(".minecraft")
    }
}

pub fn versions() -> PathBuf {
    game().join("versions")
}
pub fn version_dir(id: &str) -> PathBuf {
    versions().join(id)
}
pub fn version_json(id: &str) -> PathBuf {
    version_dir(id).join(format!("{id}.json"))
}
pub fn version_jar(id: &str) -> PathBuf {
    version_dir(id).join(format!("{id}.jar"))
}
pub fn libraries() -> PathBuf {
    game().join("libraries")
}
pub fn assets() -> PathBuf {
    game().join("assets")
}
pub fn runtimes() -> PathBuf {
    data().join("runtime")
}
/// Prism layout: custom themes (Prism-compatible theme.json folders).
pub fn themes() -> PathBuf {
    data().join("themes")
}
/// Prism layout: background cat packs.
pub fn catpacks() -> PathBuf {
    data().join("catpacks")
}
pub fn plugins() -> PathBuf {
    data().join("plugins")
}
pub fn plugin_data() -> PathBuf {
    data().join("plugin-data")
}
pub fn cache() -> PathBuf {
    data().join("cache")
}
pub fn tmp() -> PathBuf {
    ensure(data().join("tmp"))
}
pub fn logs() -> PathBuf {
    data().join("logs")
}
pub fn config_file() -> PathBuf {
    data().join("config.json")
}
pub fn accounts_file() -> PathBuf {
    data().join("accounts.json")
}
pub fn natives(id: &str) -> PathBuf {
    version_dir(id).join(format!("{id}-natives"))
}

/// Reject relative paths that escape `base` (zip-slip / manifest guard).
pub fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/') || rel.contains(':') {
        return None;
    }
    let mut out = base.to_path_buf();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => out.push(p),
        }
    }
    Some(out)
}

pub fn open_path(p: &Path) {
    let _ = std::fs::create_dir_all(p);
    let _ = open::that_detached(p);
}

pub fn dir_size(p: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                total += if m.is_dir() { dir_size(&e.path()) } else { m.len() };
            }
        }
    }
    total
}
