//! Import one trusted PCL CE or HMCL game directory into an independent copy.
use super::{gamedirs, instances::InstanceSettings, paths, platform, Result, Task};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Plan {
    pub source: PathBuf,
    pub versions: Vec<String>,
    pub files: Vec<(PathBuf, u64)>,
    pub skipped: Vec<PathBuf>,
    pub bytes: u64,
}

fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return true;
        } // junctions too
    }
    m.is_symlink()
}

fn skip(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let root = rel.components().count() == 1;
    if root
        && !matches!(
            name.as_str(),
            "versions"
                | "libraries"
                | "assets"
                | "mods"
                | "config"
                | "saves"
                | "screenshots"
                | "shaderpacks"
                | "resourcepacks"
                | "texturepacks"
                | "server-resource-packs"
                | "servers.dat"
                | "servers.dat_old"
                | "realms_persistence.json"
                | "hotbar.nbt"
                | "journeymap"
                | "xaero"
                | "xaeroworldmap"
                | "xaerowaypoints"
                | "schematics"
                | "backups"
                | "defaultconfigs"
                | "kubejs"
                | "scripts"
                | "replay_recordings"
                | "data"
                | "datapacks"
                | "downloads"
                | "resources"
                | "patchouli_books"
                | "local"
                | "global_packs"
                | "modpacks"
                | "emotes"
                | "figura"
                | "voxelmap"
        )
        && !(name.starts_with("options") && name.ends_with(".txt"))
    {
        return true;
    }
    matches!(
        name.as_str(),
        "launcher_accounts.json"
            | "launcher_profiles.json"
            | "accounts.json"
            | "usercache.json"
            | "usernamecache.json"
            | "profilekeys"
            | "session.lock"
            | "authlib-injector"
            | "pcl"
            | "hmcl"
            | ".hmcl"
            | "hmclversion.cfg"
            | "hmcl.json"
            | "opencraft.json"
            | "logs"
            | "crash-reports"
            | "natives"
            | ".git"
            | ".env"
            | "webcache"
            | "cookies"
    ) || name.ends_with("-natives")
        || name.ends_with(".key")
        || name.ends_with(".pem")
        || name.ends_with(".exe")
        || name.ends_with(".dll")
        || name.ends_with(".part")
        || name.contains("accesstoken")
        || name.contains("refresh_token")
        || name.starts_with("tokens.")
        || name.starts_with("credentials.")
        || name.starts_with("passwords.")
}

pub fn scan(input: &Path) -> Result<Plan> {
    let source = gamedirs::resolve(input)?.canonicalize()?;
    let versions = source.join("versions");
    if !versions.is_dir() || link(&fs::symlink_metadata(&versions)?) {
        return Err(
            "未找到 versions。请选择 PCL CE / HMCL 游戏目录或包含 .minecraft 的文件夹".into(),
        );
    }
    let mut plan = Plan {
        source,
        ..Default::default()
    };
    let mut dirs = vec![PathBuf::new()];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(plan.source.join(&dir))? {
            let item = item?;
            let rel = dir.join(item.file_name());
            let meta = fs::symlink_metadata(item.path())?;
            if link(&meta) || skip(&rel) || (!meta.is_file() && !meta.is_dir()) {
                plan.skipped.push(rel);
            } else if meta.is_dir() {
                dirs.push(rel);
            } else {
                if rel.starts_with("versions") && rel.components().count() == 3 {
                    let id = dir.file_name().unwrap().to_string_lossy();
                    if item.file_name() == std::ffi::OsStr::new(&format!("{id}.json")) {
                        plan.versions.push(id.into_owned());
                    }
                }
                plan.bytes += meta.len();
                plan.files.push((rel, meta.len()));
            }
        }
    }
    plan.versions.sort();
    if plan.files.is_empty() {
        return Err("没有可导入的游戏文件".into());
    }
    Ok(plan)
}

fn read_small(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || link(&meta) || meta.len() > 1 << 20 {
        return None;
    }
    fs::read_to_string(path).ok()
}

// Translate portable settings only. Never import launch hooks, JVM arguments,
// absolute Java paths or authentication state from another launcher.
fn settings(dir: &Path, copied: &Path) -> InstanceSettings {
    let isolated = ["saves", "options.txt", "mods", "config", "servers.dat"]
        .iter()
        .any(|f| copied.join(f).exists());
    let mut s = InstanceSettings {
        isolation: Some(isolated),
        ..Default::default()
    };
    if let Some(v) = read_small(&dir.join("hmclversion.cfg"))
        .and_then(|data| serde_json::from_str::<serde_json::Value>(&data).ok())
    {
        if let Some(n) = v["maxMemory"]
            .as_u64()
            .filter(|n| (256..=1_048_576).contains(n))
        {
            s.memory_mb = n as u32;
        }
        for (field, dest) in [("width", &mut s.width), ("height", &mut s.height)] {
            if let Some(n) = v[field].as_u64().filter(|n| (1..=32768).contains(n)) {
                *dest = n as u32;
            }
        }
        s.notes = v["description"].as_str().unwrap_or_default().to_owned();
        s.favorite = v["favorite"].as_bool().unwrap_or(false);
    }
    let pcl = dir.join("PCL");
    if fs::symlink_metadata(&pcl).is_ok_and(|m| m.is_dir() && !link(&m)) {
        if let Some(data) = read_small(&pcl.join("Setup.ini")) {
            for line in data.trim_start_matches('\u{feff}').lines() {
                if let Some((k, v)) = line.split_once([':', '=']) {
                    let v = v.trim();
                    match k.trim() {
                        "DisplayDesc" => s.notes = v.to_owned(),
                        "DisplayStar" => s.favorite = v.eq_ignore_ascii_case("true") || v == "1",
                        "VersionArgumentIndie" if v == "1" => s.isolation = Some(true),
                        "VersionArgumentIndie" if v == "2" => s.isolation = Some(false),
                        _ => {}
                    }
                }
            }
        }
    }
    s
}

impl Plan {
    fn copy_to(&self, dest: &Path, task: Option<&Task>) -> Result<()> {
        let mut buf = vec![0u8; 256 * 1024];
        let mut done = 0;
        for (i, (rel, size)) in self.files.iter().enumerate() {
            if let Some(t) = task {
                t.check()?;
                t.detail(format!(
                    "{} / {} · {}",
                    i + 1,
                    self.files.len(),
                    rel.file_name().unwrap().to_string_lossy()
                ));
            }
            let src = self.source.join(rel);
            if link(&fs::symlink_metadata(&src)?) || !src.canonicalize()?.starts_with(&self.source)
            {
                return Err("源文件位置已变化，请重新预览".into());
            }
            let path = dest.join(rel);
            fs::create_dir_all(path.parent().unwrap())?;
            let mut input = fs::File::open(src)?;
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            let mut copied = 0;
            loop {
                if let Some(t) = task {
                    t.check()?;
                }
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n])?;
                copied += n as u64;
                done += n as u64;
                if let Some(t) = task {
                    t.progress(Some(done as f32 / self.bytes.max(1) as f32));
                }
            }
            if copied != *size {
                return Err(format!("文件在导入期间发生变化：{}", rel.display()).into());
            }
        }
        for id in &self.versions {
            let rel = Path::new("versions").join(id);
            let s = settings(&self.source.join(&rel), &dest.join(&rel));
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dest.join(rel).join("opencraft.json"))?;
            out.write_all(&serde_json::to_vec_pretty(&s)?)?;
        }
        if let Some(t) = task {
            t.check()?;
        }
        Ok(())
    }

    pub fn import(self, task: &Task) -> Result<PathBuf> {
        let parent = paths::data().join("imports");
        fs::create_dir_all(&parent)?;
        if parent.canonicalize()?.starts_with(&self.source) {
            return Err("导入目录位于源文件夹内部，请更换源目录".into());
        }
        let dest = parent.join(format!("Minecraft-{}", platform::now_ms()));
        fs::create_dir(&dest)?;
        let run = || -> Result<()> {
            self.copy_to(&dest, Some(task))?;
            gamedirs::add(&dest)?;
            Ok(())
        };
        if let Err(e) = run() {
            // Only remove the fresh directory created by this task.
            let _ = fs::remove_dir_all(&dest);
            return Err(e);
        }
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_and_shared_instances_no_credentials_or_overwrite() {
        let root = std::env::temp_dir().join(format!(
            "ocl-migration-{}-{}",
            std::process::id(),
            platform::now_ms()
        ));
        let source = root.join(".minecraft");
        let dest = root.join("copy");
        for (path, data) in [
            ("versions/A/A.json", "{}"),
            (
                "versions/A/PCL/Setup.ini",
                "DisplayStar:True\nDisplayDesc:生存",
            ),
            ("versions/A/saves/home/level.dat", "world"),
            ("versions/B/B.json", "{}"),
            (
                "versions/B/hmclversion.cfg",
                r#"{"maxMemory":3072,"width":960,"javaDir":"C:/old"}"#,
            ),
            ("saves/shared/level.dat", "ok"),
            ("servers.dat", "servers"),
            ("launcher_accounts.json", "skip"),
            ("versions/A/profilekeys/key", "skip"),
            ("versions/B/config/tokens.json", "skip"),
            ("mods/m.jar", "mod"),
            ("assets/indexes/test.json", "{}"),
        ] {
            let p = source.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, source.join("saves/outside")).unwrap();
        let plan = scan(&root).unwrap();
        assert_eq!(plan.versions, ["A", "B"]);
        plan.copy_to(&dest, None).unwrap();
        assert!(plan.copy_to(&dest, None).is_err());
        for path in [
            "saves/shared/level.dat",
            "servers.dat",
            "mods/m.jar",
            "versions/A/saves/home/level.dat",
            "assets/indexes/test.json",
        ] {
            assert_eq!(
                fs::read(dest.join(path)).unwrap(),
                fs::read(source.join(path)).unwrap()
            );
        }
        for path in [
            "launcher_accounts.json",
            "versions/A/profilekeys",
            "saves/outside",
            "versions/B/config/tokens.json",
            "versions/A/PCL",
        ] {
            assert!(!dest.join(path).exists());
        }
        let cfg = |v: &str| {
            serde_json::from_slice::<InstanceSettings>(
                &fs::read(dest.join(format!("versions/{v}/opencraft.json"))).unwrap(),
            )
            .unwrap()
        };
        assert!(cfg("A").favorite && cfg("A").isolation == Some(true));
        assert_eq!(cfg("A").notes, "生存");
        assert_eq!(cfg("B").memory_mb, 3072);
        assert!(cfg("B").java_path.is_empty() && cfg("B").isolation == Some(false));
        fs::remove_dir_all(root).unwrap();
    }
}
