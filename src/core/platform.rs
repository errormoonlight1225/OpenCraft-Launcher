//! OS / arch detection, Mojang rule evaluation, maven coordinates, offline UUIDs.

use serde_json::Value;
use std::cmp::Ordering;

/// Mojang OS name for the running system.
pub fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Node-style arch name (x64 / arm64 / ia32 / arm).
pub fn arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "ia32"
    } else if cfg!(target_arch = "arm") {
        "arm"
    } else {
        "unknown"
    }
}

pub fn os_display() -> String {
    let os = match os_name() {
        "windows" => "Windows",
        "osx" => "macOS",
        _ => "Linux",
    };
    format!("{} {}", os, arch())
}

/// OS version string used for `os.version` rules (best effort).
/// Looked up once: on macOS/Windows it spawns a process, and the UI asks
/// for it every frame.
pub fn os_version() -> String {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(os_version_uncached).clone()
}

fn os_version_uncached() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = std::process::Command::new("sw_vers").arg("-productVersion").output() {
            return String::from_utf8_lossy(&o.stdout).trim().to_string();
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
            return s.trim().to_string();
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(o) = std::process::Command::new("cmd").args(["/C", "ver"]).creation_flags(0x08000000).output() {
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            if let Some(c) = regex::Regex::new(r"(\d+\.\d+)").unwrap().captures(&s) {
                return c[1].to_string();
            }
        }
    }
    String::new()
}

/// Arch as Mojang rules spell it ("x86" for 32-bit, "arm64", ...).
fn rule_arch(arch: &str) -> &str {
    match arch {
        "ia32" => "x86",
        "x64" => "x86_64",
        a => a,
    }
}

/// Evaluate a `rules` array. Last matching rule wins; no rules → allowed.
pub fn rules_allow(rules: Option<&Value>, arch: &str, features: &Value) -> bool {
    let Some(Value::Array(rules)) = rules else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        let mut matches = true;
        if let Some(os) = r.get("os") {
            if let Some(n) = os.get("name").and_then(|v| v.as_str()) {
                if n != os_name() {
                    matches = false;
                }
            }
            if let Some(a) = os.get("arch").and_then(|v| v.as_str()) {
                let ra = rule_arch(arch);
                if a != ra && !(a == "x86" && arch == "ia32") {
                    matches = false;
                }
            }
            if let Some(v) = os.get("version").and_then(|v| v.as_str()) {
                if let Ok(re) = regex::Regex::new(v) {
                    if !re.is_match(&os_version()) {
                        matches = false;
                    }
                }
            }
        }
        if let Some(Value::Object(fs)) = r.get("features") {
            for (k, v) in fs {
                let have = features.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
                if Some(have) != v.as_bool() {
                    matches = false;
                }
            }
        }
        if matches {
            allowed = r.get("action").and_then(|v| v.as_str()) == Some("allow");
        }
    }
    allowed
}

#[derive(Debug, Clone, PartialEq)]
pub struct Maven {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
    pub ext: String,
}

/// Parse `group:artifact:version[:classifier][@ext]`.
pub fn parse_maven(name: &str) -> Option<Maven> {
    let (coords, ext) = match name.split_once('@') {
        Some((c, e)) => (c, e.to_string()),
        None => (name, "jar".to_string()),
    };
    let parts: Vec<&str> = coords.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    Some(Maven {
        group: parts[0].to_string(),
        artifact: parts[1].to_string(),
        version: parts[2].to_string(),
        classifier: parts.get(3).map(|s| s.to_string()),
        ext,
    })
}

/// Relative path of a maven artifact (forward slashes).
pub fn maven_path(name: &str) -> Option<String> {
    let m = parse_maven(name)?;
    let file = match &m.classifier {
        Some(c) => format!("{}-{}-{}.{}", m.artifact, m.version, c, m.ext),
        None => format!("{}-{}.{}", m.artifact, m.version, m.ext),
    };
    Some(format!("{}/{}/{}/{}", m.group.replace('.', "/"), m.artifact, m.version, file))
}

/// Java's UUID.nameUUIDFromBytes("OfflinePlayer:" + name), without dashes.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut h: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    hex::encode(h)
}

pub fn dashed_uuid(u: &str) -> String {
    let u = u.replace('-', "");
    if u.len() != 32 {
        return u;
    }
    format!("{}-{}-{}-{}-{}", &u[0..8], &u[8..12], &u[12..16], &u[16..20], &u[20..])
}

/// Compare dotted versions numerically ("1.20.10" > "1.20.9").
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa: Vec<&str> = a.split(|c: char| c == '.' || c == '-').collect();
    let pb: Vec<&str> = b.split(|c: char| c == '.' || c == '-').collect();
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or("0");
        let y = pb.get(i).copied().unwrap_or("0");
        let o = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            _ => x.cmp(y),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

/// Total physical memory in MiB (looked up once).
pub fn total_memory_mb() -> u64 {
    static V: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *V.get_or_init(total_memory_uncached)
}

fn total_memory_uncached() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            for l in s.lines() {
                if let Some(rest) = l.strip_prefix("MemTotal:") {
                    let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().unwrap_or(0);
                    return kb / 1024;
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output() {
            let b: u64 = String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0);
            return b / 1048576;
        }
    }
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            return st.ullTotalPhys / 1048576;
        }
    }
    8192
}

/// Available physical memory in MiB (best effort; refreshed at most every 2 s
/// because the UI asks every frame).
pub fn free_memory_mb() -> u64 {
    static V: std::sync::Mutex<Option<(std::time::Instant, u64)>> = std::sync::Mutex::new(None);
    let mut g = V.lock().unwrap_or_else(|e| e.into_inner());
    match *g {
        Some((t, v)) if t.elapsed() < std::time::Duration::from_secs(2) => v,
        _ => {
            let v = free_memory_uncached();
            *g = Some((std::time::Instant::now(), v));
            v
        }
    }
}

fn free_memory_uncached() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            for l in s.lines() {
                if let Some(rest) = l.strip_prefix("MemAvailable:") {
                    let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().unwrap_or(0);
                    return kb / 1024;
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            return st.ullAvailPhys / 1048576;
        }
    }
    total_memory_mb() / 2
}

pub fn cpu_count() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline() {
        // Known value: Notch → b50ad385829d3141a2167e7d7539ba7f
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }
    #[test]
    fn maven() {
        assert_eq!(maven_path("org.lwjgl:lwjgl:3.3.1:natives-linux").unwrap(), "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-linux.jar");
        assert_eq!(maven_path("a.b:c:1@zip").unwrap(), "a/b/c/1/c-1.zip");
    }
    #[test]
    fn cmp() {
        assert_eq!(compare_versions("1.20.10", "1.20.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.8", "1.8.0"), Ordering::Equal);
    }
}
