//! Version manifest, version JSON download and inheritance resolution.

use super::{net, paths, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(rename = "releaseTime", default)]
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Manifest {
    #[serde(default)]
    pub latest: Map<String, Value>,
    pub versions: Vec<ManifestEntry>,
}

impl Manifest {
    pub fn latest_release(&self) -> Option<&str> {
        self.latest.get("release").and_then(|v| v.as_str())
    }
    pub fn latest_snapshot(&self) -> Option<&str> {
        self.latest.get("snapshot").and_then(|v| v.as_str())
    }
    pub fn find(&self, id: &str) -> Option<&ManifestEntry> {
        self.versions.iter().find(|v| v.id == id)
    }
}

static MANIFEST: Mutex<Option<Manifest>> = Mutex::new(None);

fn cache_file() -> std::path::PathBuf {
    paths::cache().join("version_manifest_v2.json")
}

/// Cached manifest (memory → disk); `refresh` forces a network fetch.
pub fn manifest(refresh: bool) -> Result<Manifest> {
    if !refresh {
        if let Some(m) = MANIFEST.lock().unwrap().clone() {
            return Ok(m);
        }
    }
    match net::get_text(MANIFEST_URL) {
        Ok(text) => {
            let m: Manifest = serde_json::from_str(&text)?;
            let _ = std::fs::create_dir_all(paths::cache());
            let _ = std::fs::write(cache_file(), text);
            *MANIFEST.lock().unwrap() = Some(m.clone());
            Ok(m)
        }
        Err(e) => {
            let text = std::fs::read_to_string(cache_file()).map_err(|_| e.clone())?;
            let m: Manifest = serde_json::from_str(&text)?;
            *MANIFEST.lock().unwrap() = Some(m.clone());
            Ok(m)
        }
    }
}

pub fn cached_manifest() -> Option<Manifest> {
    MANIFEST.lock().unwrap().clone()
}

pub fn read_version_json(id: &str) -> Option<Value> {
    let s = std::fs::read_to_string(paths::version_json(id)).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn save_version_json(v: &Value) -> Result<String> {
    let id = v.get("id").and_then(|x| x.as_str()).ok_or("version json without id")?.to_string();
    let p = paths::version_json(&id);
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(&p, serde_json::to_vec_pretty(v)?)?;
    Ok(id)
}

/// Local version JSON, downloading vanilla versions from the manifest when absent.
pub fn get_version_json(id: &str) -> Result<Value> {
    if let Some(v) = read_version_json(id) {
        return Ok(v);
    }
    let m = manifest(false)?;
    let entry = match m.find(id) {
        Some(e) => e.clone(),
        None => manifest(true)?.find(id).cloned().ok_or_else(|| format!("未知版本 {id}"))?,
    };
    let d = net::Download { url: entry.url.clone(), path: paths::version_json(id), sha1: Some(entry.sha1.clone()), size: None };
    net::download(&d, None)?;
    read_version_json(id).ok_or_else(|| format!("无法读取版本 {id}").into())
}

/// Merge a child version (e.g. Fabric profile) onto its parent.
pub fn merge(child: &Value, parent: &Value) -> Value {
    let mut out = parent.clone();
    let o = out.as_object_mut().unwrap();
    for (k, v) in child.as_object().unwrap() {
        match k.as_str() {
            "libraries" | "arguments" | "inheritsFrom" => {}
            _ => {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    // Libraries: child first, so loader-provided versions win.
    let mut libs: Vec<Value> = child.get("libraries").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    libs.extend(parent.get("libraries").and_then(|v| v.as_array()).cloned().unwrap_or_default());
    o.insert("libraries".into(), Value::Array(libs));
    // Arguments: parent first.
    if child.get("arguments").is_some() || parent.get("arguments").is_some() {
        let mut args = Map::new();
        for key in ["game", "jvm"] {
            let mut list: Vec<Value> = parent.pointer(&format!("/arguments/{key}")).and_then(|v| v.as_array()).cloned().unwrap_or_default();
            list.extend(child.pointer(&format!("/arguments/{key}")).and_then(|v| v.as_array()).cloned().unwrap_or_default());
            args.insert(key.into(), Value::Array(list));
        }
        o.insert("arguments".into(), Value::Object(args));
    }
    // Fields that should come from the parent when the child lacks them.
    for k in ["downloads", "assetIndex", "assets", "javaVersion", "logging", "mainClass", "type", "releaseTime"] {
        if child.get(k).is_none() {
            if let Some(v) = parent.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
    }
    let jar = child
        .get("jar")
        .and_then(|v| v.as_str())
        .or_else(|| parent.get("jar").and_then(|v| v.as_str()))
        .or_else(|| parent.get("id").and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string();
    o.insert("jar".into(), json!(jar));
    o.insert("id".into(), child.get("id").cloned().unwrap_or(Value::Null));
    out
}

/// Fully resolved version (inheritance flattened).
pub fn resolve(id: &str) -> Result<Value> {
    let mut v = get_version_json(id)?;
    let mut depth = 0;
    while let Some(parent) = v.get("inheritsFrom").and_then(|x| x.as_str()).map(|s| s.to_string()) {
        depth += 1;
        if depth > 8 {
            return Err("inheritsFrom 层级过深".into());
        }
        let p = get_version_json(&parent)?;
        v = merge(&v, &p);
        if let Some(pp) = p.get("inheritsFrom") {
            v.as_object_mut().unwrap().insert("inheritsFrom".into(), pp.clone());
        } else {
            v.as_object_mut().unwrap().remove("inheritsFrom");
        }
    }
    if v.get("jar").is_none() {
        let id = v["id"].as_str().unwrap_or_default().to_string();
        v.as_object_mut().unwrap().insert("jar".into(), json!(id));
    }
    Ok(v)
}

/// The vanilla Minecraft version an installed version is based on.
pub fn base_mc_version(id: &str) -> Option<String> {
    let mut cur = read_version_json(id)?;
    for _ in 0..8 {
        match cur.get("inheritsFrom").and_then(|v| v.as_str()) {
            Some(p) => match read_version_json(p) {
                Some(v) => cur = v,
                None => return Some(p.to_string()),
            },
            None => break,
        }
    }
    // Some launchers store the real version in "clientVersion" / jar name.
    if let Some(cv) = cur.get("clientVersion").and_then(|v| v.as_str()) {
        return Some(cv.to_string());
    }
    if let Some(j) = cur.get("jar").and_then(|v| v.as_str()) {
        return Some(j.to_string());
    }
    cur.get("id").and_then(|v| v.as_str()).map(|s| s.to_string())
}

/// Version ids installed in the game directory.
pub fn installed() -> Vec<String> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(paths::versions()) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            if paths::version_json(&id).exists() {
                out.push(id);
            }
        }
    }
    out.sort();
    out
}
