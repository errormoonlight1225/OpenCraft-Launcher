//! Modrinth: search mods / modpacks / resource packs / shaders, install them.

use super::{instances, loaders, net, paths, sync, versions, Result, Task};
use serde_json::Value;

const API: &str = "https://api.modrinth.com/v2";

#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: String,
    pub categories: Vec<String>,
    pub kind: String,
}

pub fn search(query: &str, kind: &str, mc: Option<&str>, loader: Option<&str>, offset: usize) -> Result<(Vec<Project>, u64)> {
    let mut facets = vec![format!("[\"project_type:{kind}\"]")];
    if let Some(v) = mc.filter(|s| !s.is_empty()) {
        facets.push(format!("[\"versions:{v}\"]"));
    }
    if let Some(l) = loader.filter(|s| !s.is_empty() && *s != "vanilla") {
        if kind == "mod" || kind == "modpack" {
            facets.push(format!("[\"categories:{l}\"]"));
        }
    }
    let url = format!(
        "{API}/search?query={}&limit=20&offset={offset}&index={}&facets={}",
        net::url_encode(query),
        if query.is_empty() { "downloads" } else { "relevance" },
        net::url_encode(&format!("[{}]", facets.join(",")))
    );
    let j = net::get_json(&url)?;
    let hits = j["hits"].as_array().cloned().unwrap_or_default();
    Ok((
        hits.iter()
            .map(|h| Project {
                id: h["project_id"].as_str().unwrap_or_default().into(),
                slug: h["slug"].as_str().unwrap_or_default().into(),
                title: h["title"].as_str().unwrap_or_default().into(),
                description: h["description"].as_str().unwrap_or_default().into(),
                author: h["author"].as_str().unwrap_or_default().into(),
                downloads: h["downloads"].as_u64().unwrap_or(0),
                icon_url: h["icon_url"].as_str().unwrap_or_default().into(),
                categories: h["categories"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                kind: h["project_type"].as_str().unwrap_or(kind).into(),
            })
            .collect(),
        j["total_hits"].as_u64().unwrap_or(0),
    ))
}

#[derive(Debug, Clone)]
pub struct ProjectVersion {
    pub id: String,
    pub name: String,
    pub number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub kind: String,
    pub file_url: String,
    pub file_name: String,
    pub sha1: Option<String>,
    pub size: u64,
    pub deps: Vec<String>,
}

pub fn project_versions(id: &str, mc: Option<&str>, loader: Option<&str>) -> Result<Vec<ProjectVersion>> {
    let mut url = format!("{API}/project/{id}/version?");
    if let Some(v) = mc.filter(|s| !s.is_empty()) {
        url.push_str(&format!("game_versions={}&", net::url_encode(&format!("[\"{v}\"]"))));
    }
    if let Some(l) = loader.filter(|s| !s.is_empty() && *s != "vanilla") {
        url.push_str(&format!("loaders={}&", net::url_encode(&format!("[\"{l}\"]"))));
    }
    let j = net::get_json(&url)?;
    Ok(j.as_array().cloned().unwrap_or_default().iter().map(parse_version).collect())
}

/// One version by its Modrinth version id.
pub fn version(id: &str) -> Result<ProjectVersion> {
    let j = net::get_json(&format!("{API}/version/{}", net::url_encode(id)))?;
    if j["id"].as_str().is_none() {
        return Err("找不到这个 Modrinth 版本".into());
    }
    Ok(parse_version(&j))
}

fn parse_version(v: &Value) -> ProjectVersion {
    let files = v["files"].as_array().cloned().unwrap_or_default();
    let f = files.iter().find(|f| f["primary"].as_bool().unwrap_or(false)).or(files.first()).cloned().unwrap_or(Value::Null);
    ProjectVersion {
        id: v["id"].as_str().unwrap_or_default().into(),
        name: v["name"].as_str().unwrap_or_default().into(),
        number: v["version_number"].as_str().unwrap_or_default().into(),
        game_versions: v["game_versions"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        loaders: v["loaders"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        kind: v["version_type"].as_str().unwrap_or("release").into(),
        file_url: f["url"].as_str().unwrap_or_default().into(),
        file_name: f["filename"].as_str().unwrap_or_default().into(),
        sha1: f["hashes"]["sha1"].as_str().map(String::from),
        size: f["size"].as_u64().unwrap_or(0),
        deps: v["dependencies"].as_array().map(|a| a.iter().filter(|d| d["dependency_type"] == "required").filter_map(|d| d["project_id"].as_str().map(String::from)).collect()).unwrap_or_default(),
    }
}

fn folder_for(kind: &str) -> &'static str {
    match kind {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        "datapack" => "datapacks",
        _ => "mods",
    }
}

/// Install a project version into an instance, with required dependencies.
pub fn install_into(inst_id: &str, kind: &str, v: &ProjectVersion, with_deps: bool, task: Option<&Task>) -> Result<()> {
    let inst = instances::load(inst_id).ok_or("找不到实例")?;
    let dir = paths::ensure(inst.game_dir().join(folder_for(kind)));
    let mut items = vec![net::Download { url: v.file_url.clone(), path: dir.join(&v.file_name), sha1: v.sha1.clone(), size: Some(v.size) }];
    if with_deps && kind == "mod" {
        let existing: Vec<String> = instances::list_mods(&inst).iter().map(|m| m.file.to_lowercase()).collect();
        for dep in &v.deps {
            if let Ok(list) = project_versions(dep, Some(&inst.mc_version), Some(&inst.loader)) {
                if let Some(d) = list.first() {
                    if !existing.iter().any(|e| e.starts_with(&d.file_name.to_lowercase())) {
                        items.push(net::Download { url: d.file_url.clone(), path: dir.join(&d.file_name), sha1: d.sha1.clone(), size: Some(d.size) });
                    }
                }
            }
        }
    }
    net::download_all(items, task)
}

/// Create a new instance from a .mrpack file.
pub fn install_mrpack(file: &std::path::Path, name: &str, task: &Task) -> Result<String> {
    task.stage("读取整合包");
    let (index, overrides) = sync::read_mrpack(file)?;
    let deps = &index["dependencies"];
    let mc = deps["minecraft"].as_str().ok_or("整合包缺少 Minecraft 版本")?.to_string();
    let (loader, lv) = if let Some(v) = deps["fabric-loader"].as_str() {
        ("fabric", v)
    } else if let Some(v) = deps["quilt-loader"].as_str() {
        ("quilt", v)
    } else if let Some(v) = deps["neoforge"].as_str() {
        ("neoforge", v)
    } else if let Some(v) = deps["forge"].as_str() {
        ("forge", v)
    } else {
        ("vanilla", "")
    };
    let name = if name.trim().is_empty() { index["name"].as_str().unwrap_or("Modpack").to_string() } else { name.trim().to_string() };
    let base = if loader == "vanilla" {
        versions::get_version_json(&mc)?;
        mc.clone()
    } else {
        let full = match loader {
            "forge" => format!("{mc}-{lv}"),
            "neoforge" if mc == "1.20.1" => format!("1.20.1-{lv}"),
            _ => lv.to_string(),
        };
        loaders::install_loader(loader, &mc, &loaders::LoaderVersion { version: lv.to_string(), stable: true, full }, Some(task))?
    };
    let id = instances::create_from(&base, &name)?;
    instances::update(&id, |s| s.isolation = Some(true))?;
    let dir = paths::version_dir(&id);
    task.stage("下载整合包文件");
    let items: Vec<net::Download> = sync::mrpack_files(&index).into_iter().filter_map(|(p, u, sha1, size)| paths::safe_join(&dir, &p).map(|t| net::Download { url: u, path: t, sha1, size })).collect();
    net::download_all(items, Some(task))?;
    for (p, data) in overrides {
        if let Some(t) = paths::safe_join(&dir, &p) {
            if let Some(pp) = t.parent() {
                std::fs::create_dir_all(pp)?;
            }
            std::fs::write(t, data)?;
        }
    }
    Ok(id)
}
