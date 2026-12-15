//! Plugin sources ("repos"): a static `index.json` listing downloadable plugins.
//! The official source lives in the OpenCraft-Launcher repository under
//! `plugin-source/`.

use crate::core::{config, net, paths, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Change {
    pub version: String,
    pub date: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub subtitle: String,
    #[serde(rename = "longDescription")]
    pub long_description: String,
    pub author: String,
    pub homepage: String,
    pub tags: Vec<String>,
    pub permissions: Vec<String>,
    pub icon: String,
    pub download: String,
    pub sha256: String,
    pub size: u64,
    pub color: String,
    pub screenshots: Vec<String>,
    pub changelog: Vec<Change>,
    /// Filled in after loading: absolute URLs + source name
    #[serde(skip)]
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub url: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub featured: Vec<String>,
    pub plugins: Vec<Entry>,
    pub error: Option<String>,
}

fn join(base: &str, rel: &str) -> String {
    if rel.is_empty() || rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    url::Url::parse(base).and_then(|b| b.join(rel)).map(|u| u.to_string()).unwrap_or_else(|_| rel.to_string())
}

fn fetch_one(url: &str) -> Result<(String, Value)> {
    let mut urls = vec![url.to_string()];
    if url == config::OFFICIAL_SOURCE {
        urls.push(config::OFFICIAL_SOURCE_CDN.to_string());
    }
    let mut last = String::new();
    for u in urls {
        match net::get_raw(&u, &[("Cache-Control", "no-cache")]) {
            Ok((200, b)) => match serde_json::from_slice(&b) {
                Ok(v) => return Ok((u, v)),
                Err(e) => last = format!("索引格式错误：{e}"),
            },
            Ok((s, _)) => last = format!("HTTP {s}"),
            Err(e) => last = e.0,
        }
    }
    Err(last.into())
}

pub fn load(url: &str) -> Source {
    match fetch_one(url) {
        Ok((base, v)) => {
            let mut plugins: Vec<Entry> = serde_json::from_value(v["plugins"].clone()).unwrap_or_default();
            let name = v["name"].as_str().unwrap_or(url).to_string();
            for p in &mut plugins {
                p.icon = join(&base, &p.icon);
                p.download = join(&base, &p.download);
                p.screenshots = p.screenshots.iter().map(|s| join(&base, s)).collect();
                p.source = name.clone();
            }
            let _ = std::fs::create_dir_all(paths::cache());
            Source {
                url: url.to_string(),
                description: v["description"].as_str().unwrap_or("").into(),
                icon: join(&base, v["icon"].as_str().unwrap_or("")),
                featured: v["featured"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                name,
                plugins,
                error: None,
            }
        }
        Err(e) => Source { url: url.to_string(), name: url.to_string(), error: Some(e.0), ..Default::default() },
    }
}

pub fn load_all() -> Vec<Source> {
    let urls = config::get().plugin_sources;
    let handles: Vec<_> = urls.into_iter().map(|u| std::thread::spawn(move || load(&u))).collect();
    handles.into_iter().filter_map(|h| h.join().ok()).collect()
}

/// Download, verify and install a plugin from a source entry.
pub fn install(e: &Entry) -> Result<String> {
    let tmp = paths::tmp().join(format!("{}.ocplugin", e.id));
    let _ = std::fs::remove_file(&tmp);
    // Multi-threaded download (segments for large plugins).
    net::download(&net::Download::new(e.download.clone(), tmp.clone()), None)?;
    let bytes = std::fs::read(&tmp)?;
    if !e.sha256.is_empty() && !net::sha256_bytes(&bytes).eq_ignore_ascii_case(&e.sha256) {
        let _ = std::fs::remove_file(&tmp);
        return Err("插件校验失败（sha256 不匹配）".into());
    }
    let r = super::install_local(&tmp);
    let _ = std::fs::remove_file(&tmp);
    r
}
