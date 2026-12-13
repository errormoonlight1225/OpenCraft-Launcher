//! Built-in mod loaders: Fabric, Quilt, Forge, NeoForge.

use super::{install, java, net, paths, versions, Result, Task};
use serde_json::{json, Value};
use std::io::Read;

#[derive(Debug, Clone)]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
    /// Loader-specific full coordinate (Forge "1.20.1-47.2.0", ...)
    pub full: String,
}

pub const LOADERS: [(&str, &str, &str); 5] = [
    ("vanilla", "原版", "不安装任何加载器"),
    ("fabric", "Fabric", "轻量、模块化的模组加载器"),
    ("quilt", "Quilt", "Fabric 的社区分支，兼容大多数 Fabric 模组"),
    ("forge", "Forge", "历史最悠久、模组最多的加载器"),
    ("neoforge", "NeoForge", "社区主导的 Forge 继任者"),
];

fn neo_mc_of(v: &str) -> Option<String> {
    let mut it = v.split(|c| c == '.' || c == '-');
    let a: u32 = it.next()?.parse().ok()?;
    let b: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    if a >= 25 {
        return Some(format!("{a}.{b}"));
    }
    Some(if b > 0 { format!("1.{a}.{b}") } else { format!("1.{a}") })
}

/// Available loader versions for a Minecraft version (newest first).
pub fn versions_for(loader: &str, mc: &str) -> Result<Vec<LoaderVersion>> {
    let enc = net::url_encode(mc);
    match loader {
        "fabric" | "quilt" => {
            let url = if loader == "fabric" { format!("https://meta.fabricmc.net/v2/versions/loader/{enc}") } else { format!("https://meta.quiltmc.org/v3/versions/loader/{enc}") };
            let list = net::get_json(&url)?;
            Ok(list
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|e| {
                    let v = e["loader"]["version"].as_str().unwrap_or_default().to_string();
                    let stable = e["loader"]["stable"].as_bool().unwrap_or(!v.contains("beta") && !v.contains("pre"));
                    LoaderVersion { full: v.clone(), version: v, stable }
                })
                .collect())
        }
        "forge" => {
            let meta = net::get_json("https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json")
                .or_else(|_| net::get_json("https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json"))?;
            let promos = net::get_json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json").unwrap_or(Value::Null);
            let rec = promos["promos"][format!("{mc}-recommended")].as_str().map(|s| s.to_string());
            let latest = promos["promos"][format!("{mc}-latest")].as_str().map(|s| s.to_string());
            let mut list: Vec<LoaderVersion> = meta[mc]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str())
                .map(|full| {
                    let ver = full.strip_prefix(&format!("{mc}-")).unwrap_or(full).to_string();
                    let base = ver.split('-').next().unwrap_or("").to_string();
                    let stable = Some(&base) == rec.as_ref() || (rec.is_none() && Some(&base) == latest.as_ref());
                    LoaderVersion { version: ver, stable, full: full.to_string() }
                })
                .collect();
            list.reverse();
            Ok(list)
        }
        "neoforge" => {
            let api = "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged";
            if mc == "1.20.1" {
                let j = net::get_json(&format!("{api}/forge"))?;
                let mut l: Vec<LoaderVersion> = j["versions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|v| v.starts_with("1.20.1-"))
                    .map(|v| LoaderVersion { version: v[7..].to_string(), stable: true, full: v.to_string() })
                    .collect();
                l.reverse();
                return Ok(l);
            }
            let j = net::get_json(&format!("{api}/neoforge"))?;
            let mut l: Vec<LoaderVersion> = j["versions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|v| neo_mc_of(v).as_deref() == Some(mc))
                .map(|v| LoaderVersion { version: v.to_string(), stable: !v.contains("beta") && !v.contains("alpha"), full: v.to_string() })
                .collect();
            l.reverse();
            Ok(l)
        }
        _ => Ok(vec![]),
    }
}

/// Install a loader and return the version id it created.
pub fn install_loader(loader: &str, mc: &str, lv: &LoaderVersion, task: Option<&Task>) -> Result<String> {
    if let Some(t) = task {
        t.stage(&format!("安装 {} {}", super::instances::loader_name(loader), lv.version));
    }
    match loader {
        "fabric" | "quilt" => {
            let url = if loader == "fabric" {
                format!("https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json", net::url_encode(mc), net::url_encode(&lv.version))
            } else {
                format!("https://meta.quiltmc.org/v3/versions/loader/{}/{}/profile/json", net::url_encode(mc), net::url_encode(&lv.version))
            };
            let profile = net::get_json(&url)?;
            versions::save_version_json(&profile)
        }
        "forge" => {
            let full = &lv.full;
            let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{full}/forge-{full}-installer.jar");
            install_from_installer(&url, mc, &format!("Forge {}", lv.version), "https://maven.minecraftforge.net/", task)
        }
        "neoforge" => {
            let (artifact, full) = if mc == "1.20.1" { ("forge", lv.full.clone()) } else { ("neoforge", lv.full.clone()) };
            let url = format!("https://maven.neoforged.net/releases/net/neoforged/{artifact}/{full}/{artifact}-{full}-installer.jar");
            install_from_installer(&url, mc, &format!("NeoForge {}", lv.version), "https://maven.neoforged.net/releases/", task)
        }
        _ => Ok(mc.to_string()),
    }
}

fn read_entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
    let mut e = zip.by_name(name).ok()?;
    let mut buf = vec![];
    e.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Forge / NeoForge via their official installer.
///  - legacy installers (≤ 1.12.2): unpack versionInfo + universal jar
///  - modern installers: run `--installClient` headless against the game dir
fn install_from_installer(url: &str, mc: &str, label: &str, maven: &str, task: Option<&Task>) -> Result<String> {
    let dir = paths::ensure(paths::tmp().join("installers"));
    let jar = dir.join(url.rsplit('/').next().unwrap_or("installer.jar"));
    if let Some(t) = task {
        t.detail(format!("{label}: 下载安装器"));
    }
    net::download(&net::Download::new(url, &jar), task)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&jar)?)?;
    let profile: Value = serde_json::from_slice(&read_entry(&mut zip, "install_profile.json").ok_or("安装器无效：缺少 install_profile.json")?)?;

    if let (Some(info), Some(inst)) = (profile.get("versionInfo"), profile.get("install")) {
        let mut info = info.clone();
        let target = paths::libraries().join(super::platform::maven_path(inst["path"].as_str().unwrap_or_default()).unwrap_or_default());
        std::fs::create_dir_all(target.parent().unwrap())?;
        let data = read_entry(&mut zip, inst["filePath"].as_str().unwrap_or_default()).ok_or("安装器无效：缺少 universal jar")?;
        std::fs::write(&target, data)?;
        if let Some(libs) = info["libraries"].as_array_mut() {
            for l in libs {
                let is_forge = l["name"].as_str().map(|n| n.starts_with("net.minecraftforge:")).unwrap_or(false);
                if l.get("url").is_none() && is_forge {
                    l["url"] = json!(maven);
                }
            }
        }
        // The vanilla jar must exist too.
        let vanilla = versions::resolve(mc)?;
        install::install(&vanilla, &paths::game(), task)?;
        return versions::save_version_json(&info);
    }

    let version_json: Option<Value> = read_entry(&mut zip, "version.json").and_then(|b| serde_json::from_slice(&b).ok());
    let version_id = version_json.as_ref().and_then(|v| v["id"].as_str()).or(profile["version"].as_str()).ok_or("安装器无效：没有版本号")?.to_string();
    drop(zip);

    // The installer wants the vanilla client and a launcher profile file.
    let vanilla = versions::resolve(mc)?;
    let prepared = install::install(&vanilla, &paths::game(), task)?;
    let game = paths::game();
    let profiles = game.join("launcher_profiles.json");
    if !profiles.exists() {
        std::fs::write(&profiles, r#"{"profiles":{},"selectedProfile":"","clientToken":"","authenticationDatabase":{}}"#)?;
    }
    let java_bin = java::resolve(&vanilla, &prepared.arch, None, task)?;
    let java_bin = {
        let s = java_bin.to_string_lossy().to_string();
        std::path::PathBuf::from(s.replace("javaw.exe", "java.exe"))
    };
    if let Some(t) = task {
        t.stage(&format!("{label}: 运行安装器"));
    }
    let mut cmd = java::command(&java_bin);
    cmd.arg("-jar").arg(&jar).arg("--installClient").arg(&game).current_dir(&dir);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let tail = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::<String>::new()));
    let t2 = tail.clone();
    let err_thread = std::thread::spawn(move || {
        use std::io::BufRead;
        for l in std::io::BufReader::new(stderr).lines().map_while(|l| l.ok()) {
            let mut t = t2.lock().unwrap();
            t.push_back(l);
            if t.len() > 40 {
                t.pop_front();
            }
        }
    });
    {
        use std::io::BufRead;
        for l in std::io::BufReader::new(stdout).lines().map_while(|l| l.ok()) {
            if let Some(t) = task {
                t.detail(format!("{label}: {}", l.chars().take(100).collect::<String>()));
                if t.cancelled() {
                    let _ = child.kill();
                }
            }
            let mut tl = tail.lock().unwrap();
            tl.push_back(l);
            if tl.len() > 40 {
                tl.pop_front();
            }
        }
    }
    let status = child.wait()?;
    let _ = err_thread.join();
    let _ = std::fs::remove_file(&jar);
    if status.success() && paths::version_json(&version_id).exists() {
        Ok(version_id)
    } else {
        let t: Vec<String> = tail.lock().unwrap().iter().rev().take(3).cloned().collect();
        Err(format!("{label} 安装器失败 ({status})：{}", t.join(" | ")).into())
    }
}
