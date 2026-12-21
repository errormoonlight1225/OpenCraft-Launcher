//! CurseForge Core API. Credentials are read locally and never sent to the CDN.
use super::{
    instances,
    modrinth::{Project, ProjectVersion},
    net, paths, Result, Task,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

const API: &str = "https://api.curseforge.com/v1";
pub const KEY_ENV: &str = "OCL_CURSEFORGE_API_KEY";
pub fn available() -> bool {
    std::env::var(KEY_ENV).is_ok_and(|s| !s.trim().is_empty())
}

fn api(path: &str, body: Option<Value>) -> Result<Value> {
    let key = std::env::var(KEY_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or("CurseForge 需要本机配置 OCL_CURSEFORGE_API_KEY 才能下载清单文件")?;
    let uri = format!("{API}/{path}");
    let mut response = if let Some(body) = body {
        net::agent()
            .post(&uri)
            .config()
            .max_redirects(0)
            .build()
            .header("x-api-key", key.trim())
            .send_json(body)?
    } else {
        net::agent()
            .get(&uri)
            .config()
            .max_redirects(0)
            .build()
            .header("x-api-key", key.trim())
            .call()?
    };
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err("CurseForge 拒绝访问，请检查 API 密钥或项目分发权限".into()),
        429 => return Err("CurseForge 限流，请稍后重试".into()),
        code => return Err(format!("CurseForge HTTP {code}").into()),
    }
    let bytes = response.body_mut().with_config().limit(32 * 1024 * 1024).read_to_vec()?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn filters(mc: Option<&str>, loader: Option<&str>) -> String {
    let mut result = String::new();
    if let Some(v) = mc.filter(|s| !s.is_empty()) {
        result.push_str(&format!("&gameVersion={}", net::url_encode(v)));
    }
    let kind = match loader {
        Some("forge") => 1,
        Some("fabric") => 4,
        Some("quilt") => 5,
        Some("neoforge") => 6,
        _ => 0,
    };
    if kind > 0 {
        result.push_str(&format!("&modLoaderType={kind}"));
    }
    result
}

pub fn website(kind: &str) -> &'static str {
    match kind {
        "modpack" => "modpacks",
        "resourcepack" => "texture-packs",
        "shader" => "shaders",
        _ => "mc-mods",
    }
}

pub fn search(q: &str, kind: &str, mc: Option<&str>, loader: Option<&str>, offset: usize) -> Result<(Vec<Project>, u64)> {
    let class = match kind {
        "modpack" => 4471,
        "resourcepack" => 12,
        "shader" => 6552,
        _ => 6,
    };
    let extra = filters(mc, if kind == "mod" { loader } else { None });
    let q = net::url_encode(q);
    let j = api(
        &format!("mods/search?gameId=432&classId={class}&searchFilter={q}&pageSize=20&index={offset}{extra}"),
        None,
    )?;
    let projects = j["data"]
        .as_array()
        .ok_or("无效的 CurseForge 搜索结果")?
        .iter()
        .filter_map(|m| {
            Some(Project {
                id: m["id"].as_u64()?.to_string(),
                slug: m["slug"].as_str()?.into(),
                title: m["name"].as_str()?.into(),
                description: m["summary"].as_str().unwrap_or_default().into(),
                author: m["authors"][0]["name"].as_str().unwrap_or_default().into(),
                downloads: m["downloadCount"].as_f64().unwrap_or_default() as u64,
                icon_url: m["logo"]["thumbnailUrl"].as_str().unwrap_or_default().into(),
                categories: m["categories"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["name"].as_str().map(String::from))
                    .collect(),
                kind: kind.into(),
            })
        })
        .collect::<Vec<_>>();
    Ok((projects, j["pagination"]["totalCount"].as_u64().unwrap_or(0).min(10000)))
}

fn version(v: &Value) -> Result<ProjectVersion> {
    let name = v["fileName"]
        .as_str()
        .filter(|s| instances::valid_name(s) && s.trim() == *s)
        .ok_or("CurseForge 文件名无效")?;
    let url = v["downloadUrl"]
        .as_str()
        .filter(|u| u.starts_with("https://"))
        .ok_or_else(|| format!("{name} 未提供官方下载地址，请在 CurseForge 页面确认作者授权"))?;
    let hash = v["hashes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|h| h["algo"] == 1)
        .and_then(|h| h["value"].as_str())
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("CurseForge 文件缺少 SHA-1")?;
    let (loaders, game_versions) = v["gameVersions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .partition(|s| matches!(s.as_str(), "Fabric" | "Forge" | "NeoForge" | "Quilt"));
    Ok(ProjectVersion {
        id: v["id"].as_u64().ok_or("无效的文件 ID")?.to_string(),
        name: v["displayName"].as_str().unwrap_or(name).into(),
        number: name.into(),
        game_versions,
        loaders,
        kind: match v["releaseType"].as_u64() {
            Some(1) => "release",
            Some(2) => "beta",
            _ => "alpha",
        }
        .into(),
        file_url: url.into(),
        file_name: name.into(),
        sha1: Some(hash.into()),
        size: v["fileLength"].as_u64().unwrap_or_default(),
        deps: v["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| d["relationType"] == 3)
            .filter_map(|d| d["modId"].as_u64().map(|i| i.to_string()))
            .collect(),
    })
}

pub fn files(project: &str, mc: Option<&str>, loader: Option<&str>) -> Result<Vec<ProjectVersion>> {
    let id = project.parse::<u64>()?;
    let j = api(&format!("mods/{id}/files?pageSize=50{}", filters(mc, loader)), None)?;
    let list = j["data"].as_array().ok_or("CurseForge 文件列表无效")?;
    let mut versions = Vec::new();
    for f in list {
        if f["modId"] != id || f["downloadUrl"].is_null() {
            continue;
        }
        versions.push(version(f)?);
    }
    if !list.is_empty() && versions.is_empty() {
        return Err("此项目没有可供第三方启动器下载的文件，请前往项目页面".into());
    }
    Ok(versions)
}

pub fn manifest_files(entries: &[Value]) -> Result<Vec<net::Download>> {
    let mut pending = HashMap::new();
    for f in entries.iter().filter(|v| v["required"] != false) {
        let project = f["projectID"].as_u64().ok_or("无效的 CurseForge 项目 ID")?;
        let id = f["fileID"].as_u64().ok_or("无效的 CurseForge 文件 ID")?;
        if pending.insert(id, project).is_some() {
            return Err("CurseForge 清单包含重复文件".into());
        }
    }
    let mut downloads = Vec::new();
    for ids in pending.keys().copied().collect::<Vec<_>>().chunks(50) {
        let j = api("mods/files", Some(json!({"fileIds":ids})))?;
        for v in j["data"].as_array().ok_or("无效的 CurseForge 响应")? {
            let id = v["id"].as_u64().ok_or("缺少文件 ID")?;
            if pending.remove(&id).is_none_or(|project| v["modId"] != project) {
                return Err("CurseForge 文件与清单不符".into());
            }
            let f = version(v)?;
            let dir = if f.file_name.to_lowercase().ends_with(".jar") {
                "mods"
            } else if f.file_name.to_lowercase().ends_with(".zip") {
                let project = v["modId"].as_u64().ok_or("缺少项目 ID")?;
                match api(&format!("mods/{project}"), None)?["data"]["classId"].as_u64() {
                    Some(12) => "resourcepacks",
                    Some(6552) => "shaderpacks",
                    _ => return Err(format!("不支持的 CurseForge 压缩文件 {}", f.file_name).into()),
                }
            } else {
                return Err(format!("不支持的整合包文件 {}", f.file_name).into());
            };
            downloads.push(net::Download {
                url: f.file_url,
                path: PathBuf::from(dir).join(f.file_name),
                sha1: f.sha1,
                size: Some(f.size),
            });
        }
    }
    if !pending.is_empty() {
        return Err(format!("CurseForge 缺少 {} 个必需文件，未安装整合包", pending.len()).into());
    }
    Ok(downloads)
}

pub fn install(target: &str, kind: &str, project: &str, v: &ProjectVersion, deps: bool, task: &Task) -> Result<()> {
    let inst = instances::load(target).ok_or("找不到目标实例")?;
    let dir = paths::ensure(inst.game_dir().join(match kind {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    }));
    let mut files_to_install = vec![v.clone()];
    let mut seen = HashSet::from([project.to_owned()]);
    let mut pos = 0;
    while deps && kind == "mod" && pos < files_to_install.len() {
        for id in files_to_install[pos].deps.clone() {
            task.check()?;
            if !seen.insert(id.clone()) {
                continue;
            }
            if seen.len() > 128 {
                return Err("前置依赖过多，请检查项目".into());
            }
            task.stage("解析 CurseForge 前置模组");
            let first = files(&id, Some(&inst.mc_version), Some(&inst.loader))?
                .into_iter()
                .next()
                .ok_or_else(|| format!("前置模组 {id} 无兼容版本"))?;
            files_to_install.push(first);
        }
        pos += 1;
    }
    task.stage("下载并校验文件");
    let items = files_to_install
        .into_iter()
        .map(|f| net::Download {
            path: dir.join(f.file_name),
            url: f.file_url,
            sha1: f.sha1,
            size: Some(f.size),
        })
        .collect();
    net::download_all(items, Some(task))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "id": 42, "modId": 23, "fileName": "demo.jar", "downloadUrl": "https://example.org/demo.jar",
            "gameVersions": ["Fabric","1.21.4"], "hashes": [{"algo":1,"value":"a".repeat(40)}],
            "dependencies": [{"modId":17,"relationType":3},{"modId":21,"relationType":2}]
        })
    }

    #[test]
    fn versions_select_only_required_dependencies() {
        let v = version(&sample()).unwrap();
        assert_eq!(v.loaders, ["Fabric"]);
        assert_eq!(v.game_versions, ["1.21.4"]);
        assert_eq!(v.deps, ["17"]);
        assert_eq!(filters(Some("1.21.4"), Some("fabric")), "&gameVersion=1.21.4&modLoaderType=4");
    }

    #[test]
    fn invalid_or_restricted_files_are_not_downloaded() {
        for (key, value) in [
            ("fileName", json!("../demo.jar")),
            ("downloadUrl", Value::Null),
            ("downloadUrl", json!("http://example.org/demo.jar")),
            ("hashes", json!([{"algo":1,"value":"bad"}])),
        ] {
            let mut v = sample();
            v[key] = value;
            assert!(version(&v).is_err());
        }
        let entry = json!({"projectID": 23, "fileID": 42});
        assert!(manifest_files(&[entry.clone(), entry]).is_err());
        assert!(manifest_files(&[json!({"required":false})]).unwrap().is_empty());
    }
}
