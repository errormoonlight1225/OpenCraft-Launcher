//! Instances are version folders in `.minecraft/versions` (PCL / HMCL style),
//! with launcher settings stored in `versions/<id>/opencraft.json`.

use super::{config, paths, versions, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstanceSettings {
    pub group: String,
    pub icon: String,
    /// None = follow global setting
    pub isolation: Option<bool>,
    pub java_path: String,
    pub memory_mb: u32,
    pub jvm_args: String,
    pub game_args: String,
    pub server: String,
    pub sync_url: String,
    pub last_sync: u64,
    pub play_time: u64,
    pub last_played: u64,
    pub favorite: bool,
    pub notes: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct Instance {
    pub id: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: String,
    pub kind: String,
    pub settings: InstanceSettings,
}

impl Instance {
    pub fn dir(&self) -> PathBuf {
        paths::version_dir(&self.id)
    }
    pub fn isolated(&self) -> bool {
        self.settings.isolation.unwrap_or_else(|| {
            // Modded instances are isolated by default; vanilla follows the global switch.
            config::get().version_isolation || self.loader != "vanilla"
        })
    }
    /// Directory the game runs in (saves, mods, config, ...).
    pub fn game_dir(&self) -> PathBuf {
        if self.isolated() {
            self.dir()
        } else {
            paths::game()
        }
    }
    pub fn mods_dir(&self) -> PathBuf {
        self.game_dir().join("mods")
    }
    pub fn display_loader(&self) -> String {
        if self.loader == "vanilla" {
            format!("原版 {}", self.mc_version)
        } else {
            format!("{} {} · {}", loader_name(&self.loader), self.loader_version, self.mc_version)
        }
    }
    pub fn save(&self) -> Result<()> {
        save_settings(&self.id, &self.settings)
    }
}

pub fn loader_name(id: &str) -> &str {
    match id {
        "fabric" => "Fabric",
        "quilt" => "Quilt",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "optifine" => "OptiFine",
        "liteloader" => "LiteLoader",
        _ => "原版",
    }
}

fn settings_path(id: &str) -> PathBuf {
    paths::version_dir(id).join("opencraft.json")
}

pub fn save_settings(id: &str, s: &InstanceSettings) -> Result<()> {
    std::fs::write(settings_path(id), serde_json::to_vec_pretty(s)?)?;
    Ok(())
}

/// Detect the loader of a version json by its libraries / main class.
pub fn detect_loader(v: &Value) -> (String, String) {
    let libs: Vec<&str> = v["libraries"].as_array().map(|a| a.iter().filter_map(|l| l["name"].as_str()).collect()).unwrap_or_default();
    let find = |prefix: &str| libs.iter().find(|n| n.starts_with(prefix)).map(|n| n.rsplit(':').next().unwrap_or("").to_string());
    if let Some(ver) = find("net.fabricmc:fabric-loader:") {
        return ("fabric".into(), ver);
    }
    if let Some(ver) = find("org.quiltmc:quilt-loader:") {
        return ("quilt".into(), ver);
    }
    if let Some(ver) = find("net.neoforged:neoforge:").or_else(|| find("net.neoforged.fancymodloader:")) {
        let ver = libs.iter().find(|n| n.starts_with("net.neoforged:neoforge:")).map(|n| n.rsplit(':').next().unwrap_or("").to_string()).unwrap_or(ver);
        return ("neoforge".into(), ver);
    }
    if libs.iter().any(|n| n.starts_with("net.neoforged:forge:")) {
        let ver = find("net.neoforged:forge:").unwrap_or_default();
        return ("neoforge".into(), ver.split('-').nth(1).unwrap_or(&ver).to_string());
    }
    if let Some(ver) = find("net.minecraftforge:forge:").or_else(|| find("net.minecraftforge:fmlloader:")) {
        let short = ver.split('-').nth(1).unwrap_or(&ver).to_string();
        return ("forge".into(), short);
    }
    if libs.iter().any(|n| n.starts_with("optifine:OptiFine")) {
        return ("optifine".into(), find("optifine:OptiFine:").unwrap_or_default());
    }
    if v["mainClass"].as_str().map(|m| m.contains("launchwrapper")).unwrap_or(false) && v["minecraftArguments"].as_str().map(|a| a.contains("FMLTweaker")).unwrap_or(false) {
        return ("forge".into(), String::new());
    }
    ("vanilla".into(), String::new())
}

pub fn load(id: &str) -> Option<Instance> {
    let v = versions::read_version_json(id)?;
    let (loader, loader_version) = {
        // Look through the inheritance chain for loader libraries.
        let mut l = detect_loader(&v);
        if l.0 == "vanilla" {
            if let Ok(r) = versions::resolve(id) {
                l = detect_loader(&r);
            }
        }
        l
    };
    let settings: InstanceSettings = std::fs::read_to_string(settings_path(id)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    Some(Instance {
        id: id.to_string(),
        mc_version: versions::base_mc_version(id).unwrap_or_else(|| id.to_string()),
        loader,
        loader_version,
        kind: v["type"].as_str().unwrap_or("release").to_string(),
        settings,
    })
}

/// All instances, most recently played first.
pub fn list() -> Vec<Instance> {
    let mut out: Vec<Instance> = versions::installed().iter().filter_map(|id| load(id)).collect();
    // Hide bare vanilla parents that only exist as dependencies of other versions,
    // unless they were played directly or are the only thing installed.
    let parents: std::collections::HashSet<String> =
        out.iter().filter(|i| i.loader != "vanilla" || versions::read_version_json(&i.id).map(|v| v.get("inheritsFrom").is_some()).unwrap_or(false)).map(|i| i.mc_version.clone()).collect();
    out.retain(|i| !(parents.contains(&i.id) && i.settings.last_played == 0 && i.loader == "vanilla" && !settings_path(&i.id).exists()));
    out.sort_by(|a, b| b.settings.last_played.cmp(&a.settings.last_played).then(a.id.cmp(&b.id)));
    out
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) && name != "." && name != ".."
}

pub(super) fn profile_for(base_id: &str, name: &str) -> Result<Value> {
    let mut v = versions::get_version_json(base_id)?;
    let o = v.as_object_mut().ok_or("游戏版本信息无效")?;
    if o.get("inheritsFrom").is_none() {
        // Vanilla: inherit from it instead of copying, so the jar is shared.
        let mut child = serde_json::Map::new();
        child.insert("id".into(), name.into());
        child.insert("inheritsFrom".into(), base_id.into());
        child.insert("type".into(), o.get("type").cloned().unwrap_or("release".into()));
        child.insert("mainClass".into(), o.get("mainClass").cloned().unwrap_or_default());
        child.insert("releaseTime".into(), o.get("releaseTime").cloned().unwrap_or_default());
        v = Value::Object(child);
    } else {
        o.insert("id".into(), name.into());
        // Keep the jar of the parent chain.
        o.remove("jar");
    }
    Ok(v)
}

/// Create an instance named `name` from an installed version `base` (copying
/// its JSON with a new id, inheriting from the vanilla version).
pub fn create_from(base_id: &str, name: &str) -> Result<String> {
    if !valid_name(name) {
        return Err("实例名称无效".into());
    }
    if base_id == name {
        return Ok(name.to_string());
    }
    if paths::version_json(name).exists() {
        return Err(format!("已存在名为 {name} 的实例").into());
    }
    let v = profile_for(base_id, name)?;
    let is_loader_copy = v.get("inheritsFrom").is_some() && v["id"] == name && base_id != name;
    versions::save_version_json(&v)?;
    // The loader's own version folder (e.g. "fabric-loader-0.16-1.21") is just
    // an intermediate step; drop it if nothing but its JSON/jar lives there.
    if is_loader_copy && versions::read_version_json(base_id).map(|b| b.get("inheritsFrom").is_some()).unwrap_or(false) {
        let dir = paths::version_dir(base_id);
        let only_files = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().all(|e| e.path().is_file() && e.path().extension().map(|x| x == "json" || x == "jar").unwrap_or(false) && e.file_name() != "opencraft.json"))
            .unwrap_or(false);
        if only_files {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    Ok(name.to_string())
}

pub fn rename(id: &str, new_name: &str) -> Result<()> {
    if !valid_name(new_name) {
        return Err("实例名称无效".into());
    }
    let dir = paths::version_dir(id);
    let new_dir = paths::version_dir(new_name);
    if new_dir.exists() {
        return Err("目标名称已存在".into());
    }
    let mut v = versions::read_version_json(id).ok_or("找不到版本 JSON")?;
    // Vanilla versions that others inherit from must keep their id.
    if v.get("inheritsFrom").is_none() && v.get("downloads").is_some() {
        if v.get("jar").is_none() {
            v.as_object_mut().unwrap().insert("jar".into(), id.into());
        }
    }
    std::fs::rename(&dir, &new_dir)?;
    v.as_object_mut().unwrap().insert("id".into(), new_name.into());
    let _ = std::fs::remove_file(new_dir.join(format!("{id}.json")));
    let old_jar = new_dir.join(format!("{id}.jar"));
    if old_jar.exists() {
        let _ = std::fs::rename(&old_jar, new_dir.join(format!("{new_name}.jar")));
        v.as_object_mut().unwrap().remove("jar");
    }
    std::fs::write(paths::version_json(new_name), serde_json::to_vec_pretty(&v)?)?;
    let _ = std::fs::remove_dir_all(new_dir.join(format!("{id}-natives")));
    Ok(())
}

pub fn delete(id: &str) -> Result<()> {
    std::fs::remove_dir_all(paths::version_dir(id))?;
    Ok(())
}

pub fn update(id: &str, f: impl FnOnce(&mut InstanceSettings)) -> Result<()> {
    let mut s: InstanceSettings = std::fs::read_to_string(settings_path(id)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    f(&mut s);
    save_settings(id, &s)
}

#[derive(Debug, Clone)]
pub struct ModFile {
    pub file: String,
    pub enabled: bool,
    pub size: u64,
}

pub fn list_mods(inst: &Instance) -> Vec<ModFile> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(inst.mods_dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if lower.ends_with(".jar") || lower.ends_with(".zip") || lower.ends_with(".jar.disabled") || lower.ends_with(".zip.disabled") {
                out.push(ModFile { enabled: !lower.ends_with(".disabled"), size: e.metadata().map(|m| m.len()).unwrap_or(0), file: name });
            }
        }
    }
    out.sort_by(|a, b| a.file.to_lowercase().cmp(&b.file.to_lowercase()));
    out
}

pub fn toggle_mod(inst: &Instance, m: &ModFile) -> Result<()> {
    let p = inst.mods_dir().join(&m.file);
    let np = if m.enabled { inst.mods_dir().join(format!("{}.disabled", m.file)) } else { inst.mods_dir().join(m.file.trim_end_matches(".disabled")) };
    std::fs::rename(p, np)?;
    Ok(())
}

pub fn list_saves(inst: &Instance) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(inst.game_dir().join("saves"))
        .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    v.sort();
    v
}
