//! Client packs are assembled outside the instance directory. Never import
//! a launcher's account files, custom actions, Java flags or version JSON.
use super::{curseforge, instances, loaders, net, paths, sync, Result, Task};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

struct Pack {
    name: String,
    mc: String,
    loader: String,
    version: String,
    prefixes: Vec<String>,
    downloads: Vec<net::Download>,
}
fn safe_component(s: &str) -> bool {
    instances::valid_name(s) && s.trim() == s && !s.ends_with('.') && !s.chars().any(char::is_control)
}
fn game_path(s: &str) -> Result<PathBuf> {
    let s = s.replace('\\', "/");
    if !s.split('/').all(safe_component)
        || (!s.contains('/') && !matches!(s.as_str(), "options.txt" | "optionsof.txt" | "optionsshaders.txt"))
        || matches!(
            s.split('/').next().unwrap().to_ascii_lowercase().as_str(),
            "versions"
                | "assets"
                | "libraries"
                | "logs"
                | "crash-reports"
                | "natives"
                | "runtime"
                | "saves"
                | "screenshots"
                | "backups"
        )
    {
        return Err(format!("整合包中的路径无效或保留给启动器使用：{s}").into());
    }
    Ok(PathBuf::from(s))
}
fn parse_manifest(z: &mut ZipArchive<File>, name: &str) -> Result<Value> {
    let mut f = z.by_name(name)?;
    if f.size() > 16 * 1024 * 1024 {
        return Err("整合包清单过大".into());
    }
    let mut buf = String::new();
    let size = f.size();
    if f.by_ref().take(size + 1).read_to_string(&mut buf)? as u64 != size {
        return Err("整合包清单长度不符".into());
    }
    Ok(serde_json::from_str(&buf)?)
}
fn required(v: &Value) -> Result<String> {
    v.as_str()
        .filter(|s| safe_component(s))
        .map(String::from)
        .ok_or_else(|| "整合包的版本号缺失或无效".into())
}
fn loader_id(id: &str) -> Result<&'static str> {
    match id {
        "forge" | "net.minecraftforge" => Ok("forge"),
        "neoforge" | "net.neoforged" => Ok("neoforge"),
        "fabric" | "fabric-loader" | "net.fabricmc.fabric-loader" => Ok("fabric"),
        "quilt" | "quilt-loader" | "org.quiltmc.quilt-loader" => Ok("quilt"),
        _ => Err(format!("暂不支持整合包中的加载器 {id}").into()),
    }
}
fn read(z: &mut ZipArchive<File>, fallback: &str) -> Result<Pack> {
    if z.len() > 65536 {
        return Err("整合包文件数量超过上限".into());
    }
    let mut info = Pack {
        name: fallback.to_owned(),
        mc: String::new(),
        loader: "vanilla".into(),
        version: String::new(),
        prefixes: vec![],
        downloads: vec![],
    };
    let names = z.file_names().map(String::from).collect::<HashSet<_>>();
    if names.contains("modrinth.index.json") {
        let j = parse_manifest(z, "modrinth.index.json")?;
        if j["game"] != "minecraft" || j["formatVersion"] != 1 || !j["files"].is_array() {
            return Err("不支持的 Modrinth 整合包格式".into());
        }
        info.name = j["name"].as_str().unwrap_or(fallback).into();
        info.prefixes = vec!["overrides/".into(), "client-overrides/".into()];
        let deps = &j["dependencies"];
        info.mc = required(&deps["minecraft"])?;
        for (key, value) in deps.as_object().ok_or("缺少依赖信息")? {
            if key == "minecraft" {
                continue;
            }
            if !info.version.is_empty() {
                return Err("整合包包含多个加载器".into());
            }
            info.loader = loader_id(key)?.into();
            info.version = required(value)?;
        }
        for (path, url, sha1, size) in sync::mrpack_files(&j) {
            if !url.starts_with("https://")
                || !sha1
                    .as_ref()
                    .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(format!("{} 缺少 HTTPS 下载地址或 SHA-1 校验值", path).into());
            }
            info.downloads.push(net::Download {
                url,
                path: game_path(&path)?,
                sha1,
                size,
            });
        }
    } else if names.contains("manifest.json") {
        let j = parse_manifest(z, "manifest.json")?;
        if j["manifestType"] != "minecraftModpack" || j["manifestVersion"] != 1 {
            return Err("不支持的 CurseForge 清单格式".into());
        }
        info.mc = required(&j["minecraft"]["version"])?;
        info.name = j["name"].as_str().unwrap_or(fallback).into();
        let prefix = j["overrides"].as_str().unwrap_or("overrides").trim_end_matches('/');
        if !safe_component(prefix) {
            return Err("无效的 overrides 目录".into());
        }
        info.prefixes.push(format!("{prefix}/"));
        if let Some(entries) = j["minecraft"]["modLoaders"].as_array() {
            if let Some(primary) = entries.iter().find(|e| e["primary"] == true).or(entries.first()) {
                let id = required(&primary["id"])?;
                let (kind, ver) = id.split_once('-').ok_or("无效的加载器标识")?;
                info.loader = loader_id(&kind.to_ascii_lowercase())?.into();
                info.version = ver.to_owned();
            }
        }
        info.downloads = curseforge::manifest_files(j["files"].as_array().ok_or("缺少文件列表")?)?;
    } else {
        let candidates: Vec<_> = names
            .iter()
            .filter(|s| s.as_str() == "mmc-pack.json" || s.ends_with("/mmc-pack.json"))
            .collect();
        if candidates.len() != 1 {
            return Err("无法识别整合包，请选择 Modrinth、CurseForge 或单个 MultiMC / Prism 实例压缩包".into());
        }
        let manifest = candidates[0];
        let prefix = manifest.strip_suffix("mmc-pack.json").unwrap();
        let j = parse_manifest(z, manifest)?;
        info.prefixes = vec![format!("{prefix}.minecraft/"), format!("{prefix}minecraft/")];
        for c in j["components"].as_array().ok_or("缺少 MultiMC 组件")? {
            let uid = c["uid"].as_str().ok_or("无效的 MultiMC 组件")?;
            match uid {
                "net.minecraft" => info.mc = required(&c["version"])?,
                "org.lwjgl" | "org.lwjgl3" | "net.fabricmc.intermediary" | "org.quiltmc.hashed" => (),
                _ => {
                    if !info.version.is_empty() {
                        return Err("暂不支持多个加载器的实例".into());
                    }
                    info.loader = loader_id(uid)?.into();
                    info.version = required(&c["version"])?;
                }
            }
        }
    }
    if !safe_component(&info.mc) || (info.loader != "vanilla" && !safe_component(&info.version)) {
        return Err("整合包的游戏或加载器版本无效".into());
    }
    let mut seen = HashSet::new();
    if info
        .downloads
        .iter()
        .any(|d| !seen.insert(d.path.to_string_lossy().to_ascii_lowercase()))
    {
        return Err("整合包中包含重复的下载路径".into());
    }
    Ok(info)
}

fn unpack(z: &mut ZipArchive<File>, prefixes: &[String], dir: &Path, task: Option<&Task>) -> Result<()> {
    let mut bytes = 0u64;
    for prefix in prefixes {
        for i in 0..z.len() {
            if let Some(task) = task {
                task.check()?;
            }
            let mut f = z.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let Some(path) = f.name().strip_prefix(prefix) else {
                continue;
            };
            let root = path.split('/').next().unwrap();
            // MultiMC packs often include a complete game directory. Only copy content.
            if !matches!(
                root,
                "options.txt"
                    | "optionsof.txt"
                    | "optionsshaders.txt"
                    | "mods"
                    | "config"
                    | "resourcepacks"
                    | "shaderpacks"
                    | "kubejs"
                    | "scripts"
                    | "defaultconfigs"
                    | "datapacks"
                    | "patchouli_books"
                    | "global_packs"
                    | "openloader"
                    | "resources"
                    | "fancymenu"
                    | "menu"
                    | "coremods"
            ) {
                if path.split(['/', '\\']).any(|c| c == "..") {
                    return Err("整合包路径越界".into());
                }
                continue;
            }
            let out = dir.join(game_path(path)?);
            bytes = bytes.checked_add(f.size()).ok_or("整合包过大")?;
            if bytes > 8 * 1024 * 1024 * 1024 || f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
                return Err("整合包超过 8 GiB 或包含符号链接".into());
            }
            fs::create_dir_all(out.parent().unwrap())?;
            let size = f.size();
            if io::copy(&mut f.by_ref().take(size + 1), &mut File::create(out)?)? != size {
                return Err("损坏的整合包文件".into());
            }
        }
    }
    Ok(())
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub fn install(file: &Path, custom_name: &str, task: &Task) -> Result<String> {
    task.stage("读取整合包");
    let mut z = ZipArchive::new(File::open(file)?)?;
    let mut info = read(&mut z, file.file_stem().and_then(|s| s.to_str()).unwrap_or("Modpack"))?;
    if info.name.trim().eq_ignore_ascii_case(&info.mc) {
        info.name = format!("{} - 整合包", info.mc);
    }
    let name = if custom_name.trim().is_empty() {
        info.name.trim()
    } else {
        custom_name.trim()
    };
    if !safe_component(name) || name.eq_ignore_ascii_case("opencraft") {
        return Err("实例名称无效，请填写一个新名称".into());
    }
    let versions = paths::versions();
    fs::create_dir_all(&versions)?;
    let target = versions.join(name);
    let check = || -> Result<()> {
        if versions != paths::versions() {
            return Err("游戏目录已经切换，请重新导入".into());
        }
        if target.symlink_metadata().is_ok() || info.mc.eq_ignore_ascii_case(name) {
            return Err(format!("「{name}」与已有目录或基础版本重名，请填写新名称").into());
        }
        Ok(())
    };
    check()?;
    let temp = versions.join(format!(".ocl-pack-{:016x}", rand::random::<u64>()));
    fs::create_dir(&temp)?;
    let stage = Stage(temp);
    task.stage("下载整合包文件");
    for d in &mut info.downloads {
        d.path = stage.0.join(&d.path);
    }
    net::download_all(info.downloads, Some(task))?;
    task.stage("解压客户端文件");
    unpack(&mut z, &info.prefixes, &stage.0, Some(task))?;
    check()?;
    task.check()?;
    let mc = &info.mc;
    let lv = &info.version;
    let base = if info.loader == "vanilla" {
        mc.clone()
    } else {
        let full = match info.loader.as_str() {
            "forge" => format!("{mc}-{lv}"),
            "neoforge" if mc == "1.20.1" => format!("1.20.1-{lv}"),
            _ => lv.to_owned(),
        };
        loaders::install_loader(
            &info.loader,
            mc,
            &loaders::LoaderVersion {
                version: lv.clone(),
                stable: true,
                full,
            },
            Some(task),
        )?
    };
    let profile = instances::profile_for(&base, name)?;
    fs::write(stage.0.join(format!("{name}.json")), serde_json::to_vec_pretty(&profile)?)?;
    fs::write(stage.0.join("opencraft.json"), br#"{"isolation":true}"#)?;
    task.check()?;
    check()?;
    fs::rename(&stage.0, target)?;
    Ok(name.into())
}

fn write_pack(file: File, inst: &instances::Instance, root: &Path, task: Option<&Task>) -> Result<usize> {
    let mut deps = json!({"minecraft":inst.mc_version});
    if inst.loader != "vanilla" {
        let key = match inst.loader.as_str() {
            "forge" | "neoforge" => inst.loader.clone(),
            "fabric" | "quilt" => format!("{}-loader", inst.loader),
            _ => return Err("此加载器无法导出为 Modrinth 整合包".into()),
        };
        if inst.loader_version.is_empty() {
            return Err("无法识别加载器版本".into());
        }
        deps[key] = json!(inst.loader_version);
    }
    let index = json!({"formatVersion":1,"game":"minecraft","versionId":"1.0.0","name":inst.id,"files":[],"dependencies":deps});
    let mut z = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("modrinth.index.json", opts)?;
    z.write_all(&serde_json::to_vec_pretty(&index)?)?;
    let mut count = 0;
    for (folder, ext) in [("mods", "jar"), ("resourcepacks", "zip"), ("shaderpacks", "zip")] {
        let src = root.join(folder);
        if !src.try_exists()? || !src.symlink_metadata()?.is_dir() {
            continue;
        }
        for item in fs::read_dir(src)? {
            if let Some(task) = task {
                task.check()?;
            }
            let entry = item?;
            let path = entry.path();
            if !entry.file_type()?.is_file() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_str().filter(|s| safe_component(s)).ok_or("文件名不适用于跨平台导出")?;
            z.start_file(format!("overrides/{folder}/{name}"), opts)?;
            io::copy(&mut File::open(path)?, &mut z)?;
            count += 1;
        }
    }
    z.finish()?.sync_all()?;
    Ok(count)
}
pub fn export(inst: &instances::Instance, task: &Task) -> Result<(PathBuf, usize)> {
    if !safe_component(&inst.id) {
        return Err("实例名称不适用于导出".into());
    }
    task.stage("导出本地整合包");
    let path = paths::ensure(paths::data().join("exports")).join(format!("{}-{}.mrpack", inst.id, super::platform::now_ms()));
    let file = File::create_new(&path)?;
    match write_pack(file, inst, &inst.game_dir(), Some(task)) {
        Ok(n) => Ok((path, n)),
        Err(e) => {
            let _ = fs::remove_file(path);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(entries: &[(&str, &str)]) -> (Stage, ZipArchive<File>) {
        let stage = Stage(std::env::temp_dir().join(format!("ocl-test-{:016x}", rand::random::<u64>())));
        fs::create_dir(&stage.0).unwrap();
        let file = stage.0.join("pack.zip");
        let mut z = ZipWriter::new(File::create_new(&file).unwrap());
        for &(name, text) in entries {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        (stage, ZipArchive::new(File::open(file).unwrap()).unwrap())
    }

    #[test]
    fn paths_stay_in_the_instance() {
        for path in [
            "mods/../x",
            "mods/..\\x",
            "/etc/a",
            "C:/x",
            "opencraft.json",
            "versions/a",
            "saves/world/level.dat",
        ] {
            assert!(game_path(path).is_err(), "{path}");
        }
        assert!(game_path("mods/新 模组.jar").is_ok());
    }

    #[test]
    fn only_client_files_are_imported_and_client_overrides_win() {
        let (s, mut z) = sample(&[
            (
                "modrinth.index.json",
                r#"{"game":"minecraft","formatVersion":1,"files":[{"env":{"client":"unsupported"}}],"dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.0"}}"#,
            ),
            ("client-overrides/config/game.cfg", "client"),
            ("overrides/config/game.cfg", "common"),
            ("overrides/saves/world/level.dat", "private"),
            ("overrides/opencraft.json", "settings"),
            ("server-overrides/mods/server.jar", "server"),
        ]);
        let info = read(&mut z, "test").unwrap();
        assert_eq!(info.loader, "fabric");
        assert_eq!(info.version, "0.16.0");
        assert!(info.downloads.is_empty());
        unpack(&mut z, &info.prefixes, &s.0, None).unwrap();
        assert_eq!(fs::read_to_string(s.0.join("config/game.cfg")).unwrap(), "client");
        for path in ["saves", "opencraft.json", "mods"] {
            assert!(!s.0.join(path).exists());
        }
    }

    #[test]
    fn prism_loader_and_curseforge_primary_loader() {
        for (file, manifest, expected) in [
            (
                "Prism/mmc-pack.json",
                r#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"org.lwjgl3"},{"uid":"net.neoforged","version":"21.1.1"}]}"#,
                "neoforge",
            ),
            (
                "manifest.json",
                r#"{"manifestType":"minecraftModpack","manifestVersion":1,"minecraft":{"version":"1.21.1","modLoaders":[{"id":"forge-52.0.0"},{"id":"fabric-0.16.0","primary":true}]},"files":[]}"#,
                "fabric",
            ),
        ] {
            let (_s, mut z) = sample(&[(file, manifest)]);
            let info = read(&mut z, "demo").unwrap();
            assert_eq!(info.loader, expected);
            assert_eq!(info.mc, "1.21.1");
        }
    }

    #[test]
    fn export_and_reimport_only_enabled_content() {
        let (s, _z) = sample(&[("empty", "")]);
        let instance = instances::Instance {
            id: "测试".into(),
            mc_version: "1.20.1".into(),
            loader: "quilt".into(),
            loader_version: "0.26.0".into(),
            kind: "release".into(),
            settings: Default::default(),
        };
        for file in [
            "mods/a.jar",
            "mods/b.jar.disabled",
            "resourcepacks/x.zip",
            "shaderpacks/y.zip",
            "accounts.json",
            "config/token.txt",
            "saves/world/level.dat",
        ] {
            let path = s.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        let path = s.0.join("out.mrpack");
        assert_eq!(write_pack(File::create_new(&path).unwrap(), &instance, &s.0, None).unwrap(), 3);
        let mut z = ZipArchive::new(File::open(path).unwrap()).unwrap();
        assert_eq!(z.len(), 4);
        let info = read(&mut z, "unused").unwrap();
        assert_eq!(info.name, instance.id);
        assert_eq!(info.loader, instance.loader);
        assert_eq!(info.version, instance.loader_version);
        let dir = s.0.join("import");
        unpack(&mut z, &info.prefixes, &dir, None).unwrap();
        for name in ["mods/a.jar", "shaderpacks/y.zip", "resourcepacks/x.zip"] {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), name);
        }
    }
}
