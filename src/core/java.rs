//! Java runtimes: detection, Mojang runtime download, Temurin fallback.

use super::{config, net, paths, platform, Result, Task};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const RUNTIME_MANIFEST: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

#[derive(Debug, Clone)]
pub struct JavaInfo {
    pub path: PathBuf,
    pub version: String,
    pub major: u32,
    pub arch: String,
    pub vendor: String,
}

fn mojang_platform(arch: &str) -> Option<&'static str> {
    match (platform::os_name(), arch) {
        ("windows", "x64") => Some("windows-x64"),
        ("windows", "ia32") => Some("windows-x86"),
        ("windows", "arm64") => Some("windows-arm64"),
        ("osx", "arm64") => Some("mac-os-arm64"),
        ("osx", _) => Some("mac-os"),
        ("linux", "x64") => Some("linux"),
        ("linux", "ia32") => Some("linux-i386"),
        _ => None,
    }
}

pub fn java_bin_in(home: &Path) -> Option<PathBuf> {
    [home.join("bin").join(EXE), home.join("Contents/Home/bin").join(EXE), home.join("jre.bundle/Contents/Home/bin").join(EXE)]
        .into_iter()
        .find(|p| p.is_file())
}

fn parse_major(v: &str) -> u32 {
    if let Some(r) = v.strip_prefix("1.") {
        return r.split(|c: char| !c.is_ascii_digit()).next().and_then(|s| s.parse().ok()).unwrap_or(0);
    }
    v.split(|c: char| !c.is_ascii_digit()).next().and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn norm_arch(a: &str) -> String {
    match a {
        "amd64" | "x86_64" | "x64" => "x64",
        "aarch64" | "arm64" => "arm64",
        "x86" | "i386" | "i686" => "ia32",
        "" => "unknown",
        o => o,
    }
    .to_string()
}

static PROBES: Mutex<Option<HashMap<PathBuf, Option<JavaInfo>>>> = Mutex::new(None);

pub fn command(bin: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    c
}

/// Run `java -XshowSettings:properties -version` and parse it.
pub fn probe(bin: &Path) -> Option<JavaInfo> {
    if let Some(m) = PROBES.lock().unwrap().as_ref() {
        if let Some(r) = m.get(bin) {
            return r.clone();
        }
    }
    let out = command(bin).args(["-XshowSettings:properties", "-version"]).output().ok();
    let r = out.and_then(|o| {
        let s = format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let grab = |re: &str| regex::Regex::new(re).ok()?.captures(&s).map(|c| c[1].trim().to_string());
        let ver = grab(r"java\.version = (.+)").or_else(|| grab(r#"version "([^"]+)""#))?;
        Some(JavaInfo {
            path: bin.to_path_buf(),
            major: parse_major(&ver),
            version: ver,
            arch: norm_arch(&grab(r"os\.arch = (.+)").unwrap_or_default()),
            vendor: grab(r"java\.vendor = (.+)").unwrap_or_default(),
        })
    });
    PROBES.lock().unwrap().get_or_insert_with(HashMap::new).insert(bin.to_path_buf(), r.clone());
    r
}

fn read_dir(p: impl AsRef<Path>) -> Vec<PathBuf> {
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Find Java installations on this machine.
pub fn detect() -> Vec<JavaInfo> {
    let mut cands: Vec<PathBuf> = vec![];
    let mut add = |p: Option<PathBuf>| {
        if let Some(p) = p {
            if p.is_file() && !cands.contains(&p) {
                cands.push(p);
            }
        }
    };
    if let Ok(h) = std::env::var("JAVA_HOME") {
        add(java_bin_in(Path::new(&h)));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            add(Some(d.join(EXE)));
        }
    }
    let mut homes: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(base) = std::env::var(var) {
                for vendor in ["Java", "Eclipse Adoptium", "Eclipse Foundation", "Zulu", "Microsoft", "BellSoft", "Amazon Corretto", "AdoptOpenJDK"] {
                    homes.extend(read_dir(Path::new(&base).join(vendor)));
                }
            }
        }
        if let Some(a) = dirs::config_dir() {
            for c in read_dir(a.join(".minecraft").join("runtime")) {
                for p in read_dir(&c) {
                    homes.extend(read_dir(&p));
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        homes.extend(read_dir("/Library/Java/JavaVirtualMachines"));
        if let Some(h) = dirs::home_dir() {
            homes.extend(read_dir(h.join("Library/Java/JavaVirtualMachines")));
        }
        homes.push("/opt/homebrew/opt/openjdk".into());
        homes.push("/usr/local/opt/openjdk".into());
        for v in [8, 11, 17, 21, 25] {
            homes.push(format!("/opt/homebrew/opt/openjdk@{v}").into());
            homes.push(format!("/usr/local/opt/openjdk@{v}").into());
        }
    } else {
        for d in ["/usr/lib/jvm", "/usr/java", "/opt/java", "/usr/lib64/jvm"] {
            homes.extend(read_dir(d));
        }
        if let Some(h) = dirs::home_dir() {
            homes.extend(read_dir(h.join(".sdkman/candidates/java")));
        }
    }
    for h in homes {
        add(java_bin_in(&h));
    }
    for comp in read_dir(paths::runtimes()) {
        for plat in read_dir(&comp) {
            add(java_bin_in(&plat).or_else(|| find_recursive(&plat, 3)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<JavaInfo> = cands
        .into_iter()
        .filter(|c| seen.insert(std::fs::canonicalize(c).unwrap_or(c.clone())))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|c| probe(&c))
        .collect();
    out.sort_by(|a, b| b.major.cmp(&a.major));
    out
}

fn find_recursive(dir: &Path, depth: u32) -> Option<PathBuf> {
    if let Some(b) = java_bin_in(dir) {
        return Some(b);
    }
    if depth == 0 {
        return None;
    }
    read_dir(dir).into_iter().filter(|p| p.is_dir()).find_map(|p| find_recursive(&p, depth - 1))
}

fn managed_dir(component: &str, key: &str) -> PathBuf {
    paths::runtimes().join(component).join(key)
}

fn install_mojang(component: &str, key: &str, task: Option<&Task>) -> Result<PathBuf> {
    let all = net::get_json(RUNTIME_MANIFEST)?;
    let list = all.pointer(&format!("/{key}/{component}")).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let first = list.first().ok_or_else(|| format!("Mojang 没有为 {key} 提供 {component}"))?;
    let manifest = net::get_json(first.pointer("/manifest/url").and_then(|v| v.as_str()).unwrap_or_default())?;
    let dir = managed_dir(component, key);
    let mut files = vec![];
    let mut links = vec![];
    let mut exes = vec![];
    if let Some(m) = manifest["files"].as_object() {
        for (rel, e) in m {
            let Some(target) = paths::safe_join(&dir, rel) else { continue };
            match e["type"].as_str() {
                Some("directory") => {
                    std::fs::create_dir_all(&target)?;
                }
                Some("link") => links.push((target, e["target"].as_str().unwrap_or_default().to_string())),
                Some("file") => {
                    let raw = &e["downloads"]["raw"];
                    files.push(net::Download { url: raw["url"].as_str().unwrap_or_default().into(), path: target.clone(), sha1: raw["sha1"].as_str().map(|s| s.into()), size: raw["size"].as_u64() });
                    if e["executable"].as_bool().unwrap_or(false) {
                        exes.push(target);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(t) = task {
        t.stage(&format!("下载 Java 运行时 ({component})"));
    }
    net::download_all(files, task)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in exes {
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755));
        }
        for (target, link) in links {
            let _ = std::fs::remove_file(&target);
            if let Some(p) = target.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::os::unix::fs::symlink(link, &target);
        }
    }
    #[cfg(not(unix))]
    let _ = (exes, links);
    std::fs::write(dir.join(".ocl-complete"), platform::now_ms().to_string())?;
    java_bin_in(&dir).ok_or_else(|| "下载的运行时中没有 java".into())
}

fn temurin_dir(major: u32, arch: &str) -> PathBuf {
    paths::runtimes().join(format!("temurin-{major}")).join(format!("{}-{arch}", platform::os_name()))
}

fn install_temurin(major: u32, arch: &str, task: Option<&Task>) -> Result<PathBuf> {
    let os = match platform::os_name() {
        "windows" => "windows",
        "osx" => "mac",
        _ => "linux",
    };
    let a = match arch {
        "x64" => "x64",
        "arm64" => "aarch64",
        "ia32" => "x86",
        "arm" => "arm",
        _ => return Err(format!("Temurin 不支持 {arch}").into()),
    };
    let dir = temurin_dir(major, arch);
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let archive = paths::tmp().join(format!("temurin-{major}-{a}.{ext}"));
    let mut ok = false;
    let mut last = String::new();
    for image in ["jre", "jdk"] {
        let url = format!("https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{a}/{image}/hotspot/normal/eclipse");
        if let Some(t) = task {
            t.stage(&format!("下载 Temurin {major} {image}"));
        }
        match net::download(&net::Download::new(url, &archive), task) {
            Ok(()) => {
                ok = true;
                break;
            }
            Err(e) => last = e.0,
        }
    }
    if !ok {
        return Err(last.into());
    }
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    if let Some(t) = task {
        t.stage("解压 Java");
    }
    if ext == "zip" {
        super::install::unzip(&archive, &dir, None)?;
    } else {
        let f = std::fs::File::open(&archive)?;
        tar::Archive::new(flate2::read::GzDecoder::new(f)).unpack(&dir)?;
    }
    let _ = std::fs::remove_file(&archive);
    std::fs::write(dir.join(".ocl-complete"), "1")?;
    find_recursive(&dir, 4).ok_or_else(|| "压缩包中没有 java".into())
}

/// Pick a Java for a resolved version.
pub fn resolve(version: &Value, arch: &str, explicit: Option<&str>, task: Option<&Task>) -> Result<PathBuf> {
    let explicit = explicit.map(|s| s.to_string()).filter(|s| !s.is_empty()).or_else(|| Some(config::get().java_path).filter(|s| !s.is_empty()));
    if let Some(p) = explicit {
        let p = PathBuf::from(p);
        if !p.exists() {
            return Err(format!("找不到设置的 Java：{}", p.display()).into());
        }
        return Ok(p);
    }
    let major = version.pointer("/javaVersion/majorVersion").and_then(|v| v.as_u64()).unwrap_or(8) as u32;
    let component = version.pointer("/javaVersion/component").and_then(|v| v.as_str()).unwrap_or("jre-legacy").to_string();
    let key = mojang_platform(arch);
    if let Some(k) = key {
        let d = managed_dir(&component, k);
        if d.join(".ocl-complete").exists() {
            if let Some(b) = java_bin_in(&d) {
                return Ok(b);
            }
        }
    }
    let td = temurin_dir(major, arch);
    if td.join(".ocl-complete").exists() {
        if let Some(b) = find_recursive(&td, 4) {
            return Ok(b);
        }
    }
    // Prefer an exact system match before downloading.
    let found: Vec<JavaInfo> = detect().into_iter().filter(|j| j.arch == arch || j.arch == "unknown").collect();
    if let Some(j) = found.iter().find(|j| j.major == major) {
        return Ok(j.path.clone());
    }
    if config::get().java_auto_download {
        if let Some(k) = key {
            match install_mojang(&component, k, task) {
                Ok(p) => return Ok(p),
                Err(e) => log::warn!("Mojang runtime unavailable: {e}"),
            }
        }
        match install_temurin(major, arch, task) {
            Ok(p) => return Ok(p),
            Err(e) => log::warn!("Temurin download failed: {e}"),
        }
    }
    if major >= 16 {
        if let Some(j) = found.iter().filter(|j| j.major > major).min_by_key(|j| j.major) {
            return Ok(j.path.clone());
        }
    }
    Err(format!("没有找到合适的 Java {major} ({arch})。请开启自动下载 Java 或手动安装 Java {major}。").into())
}
