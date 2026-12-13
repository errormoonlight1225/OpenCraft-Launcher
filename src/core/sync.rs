//! Server modpack sync: make an instance match a manifest published by a
//! server owner (Open Craft sync manifest JSON, or a Modrinth .mrpack URL).

use super::{instances, net, paths, platform, Result, Task};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

pub struct Manifest {
    pub name: String,
    pub minecraft: Option<String>,
    pub server: Option<String>,
    pub files: Vec<(String, String, Option<String>, Option<u64>)>, // path, url, sha1, size
    pub remove: Vec<String>,
    pub exclusive: Vec<String>,
    pub overrides: Vec<(String, Vec<u8>)>,
    pub message: Option<String>,
}

pub fn read_mrpack(file: &Path) -> Result<(Value, Vec<(String, Vec<u8>)>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let mut index = String::new();
    zip.by_name("modrinth.index.json").map_err(|_| "不是有效的 .mrpack 文件")?.read_to_string(&mut index)?;
    let index: Value = serde_json::from_str(&index)?;
    let mut overrides = vec![];
    for i in 0..zip.len() {
        let mut e = zip.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().to_string();
        for prefix in ["overrides/", "client-overrides/"] {
            if let Some(rel) = name.strip_prefix(prefix) {
                let mut buf = vec![];
                e.read_to_end(&mut buf)?;
                overrides.push((rel.to_string(), buf));
                break;
            }
        }
    }
    Ok((index, overrides))
}

pub fn mrpack_files(index: &Value) -> Vec<(String, String, Option<String>, Option<u64>)> {
    index["files"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|f| f["env"]["client"].as_str() != Some("unsupported"))
        .map(|f| {
            (
                f["path"].as_str().unwrap_or_default().to_string(),
                f["downloads"][0].as_str().unwrap_or_default().to_string(),
                f["hashes"]["sha1"].as_str().map(|s| s.to_string()),
                f["fileSize"].as_u64(),
            )
        })
        .collect()
}

pub fn fetch_manifest(url: &str) -> Result<Manifest> {
    if url.to_lowercase().split('?').next().unwrap_or("").ends_with(".mrpack") {
        let tmp = paths::tmp().join(format!("sync-{:08x}.mrpack", rand::random::<u32>()));
        net::download(&net::Download::new(url, &tmp), None)?;
        let r = read_mrpack(&tmp);
        let _ = std::fs::remove_file(&tmp);
        let (index, overrides) = r?;
        return Ok(Manifest {
            name: index["name"].as_str().unwrap_or("Modpack").into(),
            minecraft: index["dependencies"]["minecraft"].as_str().map(|s| s.into()),
            server: None,
            files: mrpack_files(&index),
            remove: vec![],
            exclusive: vec![],
            overrides,
            message: None,
        });
    }
    let (s, m) = net::get_json_with(url, &[])?;
    if s != 200 {
        return Err(format!("无法获取同步清单 (HTTP {s})").into());
    }
    let files = m["files"].as_array().ok_or("同步清单无效（缺少 files）")?;
    let base = url::Url::parse(url).map_err(|e| e.to_string())?;
    let base = match m["baseUrl"].as_str().filter(|s| !s.is_empty()) {
        Some(b) => base.join(b).map_err(|e| e.to_string())?,
        None => base,
    };
    Ok(Manifest {
        name: m["name"].as_str().unwrap_or(base.host_str().unwrap_or("Server")).into(),
        minecraft: m["minecraft"].as_str().map(|s| s.into()),
        server: m["server"].as_str().map(|s| s.into()),
        files: files
            .iter()
            .map(|f| {
                let p = f["path"].as_str().unwrap_or_default().to_string();
                let u = f["url"].as_str().unwrap_or(&p).to_string();
                let full = base.join(&u).map(|x| x.to_string()).unwrap_or(u);
                (p, full, f["sha1"].as_str().map(|s| s.into()), f["size"].as_u64())
            })
            .collect(),
        remove: m["remove"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        exclusive: match &m["exclusive"] {
            Value::Bool(true) => vec!["mods".into()],
            Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            _ => vec![],
        },
        overrides: vec![],
        message: m["message"].as_str().map(|s| s.into()),
    })
}

pub struct SyncResult {
    pub name: String,
    pub downloaded: usize,
    pub removed: usize,
    pub disabled: usize,
    pub message: Option<String>,
}

pub fn sync_instance(id: &str, url: Option<&str>, task: Option<&Task>) -> Result<SyncResult> {
    let inst = instances::load(id).ok_or("找不到实例")?;
    let src = url.map(String::from).unwrap_or(inst.settings.sync_url.clone());
    if src.is_empty() {
        return Err("没有设置同步地址".into());
    }
    let dir = paths::ensure(inst.game_dir());
    let m = fetch_manifest(&src)?;
    let mut items = vec![];
    let mut now = HashSet::new();
    let mut downloaded = 0;
    for (p, u, sha1, size) in &m.files {
        let target = paths::safe_join(&dir, p).ok_or_else(|| format!("清单中的路径不安全：{p}"))?;
        if !target.exists() {
            downloaded += 1;
        }
        now.insert(p.replace('\\', "/"));
        items.push(net::Download { url: u.clone(), path: target, sha1: sha1.clone(), size: *size });
    }
    net::download_all(items, task)?;
    for (p, data) in &m.overrides {
        if let Some(t) = paths::safe_join(&dir, p) {
            if let Some(pp) = t.parent() {
                std::fs::create_dir_all(pp)?;
            }
            std::fs::write(t, data)?;
        }
    }
    let state_file = dir.join(".ocl-sync.json");
    let state: Value = std::fs::read_to_string(&state_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({"managed": []}));
    let mut removed = 0;
    let prev: Vec<String> = state["managed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for rel in prev.iter().filter(|r| !now.contains(*r)).chain(m.remove.iter()) {
        if let Some(t) = paths::safe_join(&dir, rel) {
            if t.exists() {
                let _ = if t.is_dir() { std::fs::remove_dir_all(&t) } else { std::fs::remove_file(&t) };
                removed += 1;
            }
        }
    }
    let mut disabled = 0;
    for folder in &m.exclusive {
        let Some(fdir) = paths::safe_join(&dir, folder) else { continue };
        if let Ok(rd) = std::fs::read_dir(&fdir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let rel = format!("{folder}/{name}");
                if now.contains(&rel) || name.ends_with(".disabled") || name.starts_with('.') || !e.path().is_file() {
                    continue;
                }
                let _ = std::fs::rename(e.path(), fdir.join(format!("{name}.disabled")));
                disabled += 1;
            }
        }
    }
    std::fs::write(&state_file, serde_json::to_vec_pretty(&json!({"managed": now.iter().collect::<Vec<_>>(), "source": src, "at": platform::now_ms(), "name": m.name}))?)?;
    let server = m.server.clone();
    instances::update(id, |s| {
        s.sync_url = src.clone();
        s.last_sync = platform::now_ms();
        if s.server.is_empty() {
            if let Some(sv) = server {
                s.server = sv;
            }
        }
    })?;
    Ok(SyncResult { name: m.name, downloaded, removed, disabled, message: m.message })
}

/// Build a manifest for the given folders of an instance (for server owners).
pub fn build_manifest(dir: &Path, name: &str, folders: &[&str], base_url: &str, minecraft: &str, server: &str) -> Result<Value> {
    let mut files = vec![];
    fn walk(root: &Path, d: &Path, out: &mut Vec<Value>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, out);
                } else if !p.to_string_lossy().ends_with(".disabled") {
                    let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    let url: Vec<String> = rel.split('/').map(net::url_encode).map(|s| s.replace('+', "%20")).collect();
                    out.push(json!({"path": rel, "url": url.join("/"), "sha1": net::sha1_file(&p), "size": size}));
                }
            }
        }
    }
    for f in folders {
        walk(dir, &dir.join(f), &mut files);
    }
    Ok(json!({"format": "opencraft-sync", "version": 1, "name": name, "minecraft": minecraft, "server": server, "baseUrl": base_url, "exclusive": ["mods"], "files": files}))
}
