//! Client-initiated launcher self-update.
//!
//! This only ever talks to the launcher's own official GitHub release feed and
//! only downloads the asset that matches this platform, verified against the
//! release's `SHA256SUMS.txt`. It is never driven by a game server, and it does
//! not fetch or execute arbitrary code: the result is a verified installer/
//! archive the user chooses to run. See `src/remote.rs` for why the remote
//! service deliberately cannot push binaries or commands here.

use super::{net, paths, Result, Task, VERSION};
use serde_json::Value;

/// The one and only source of updates. Not configurable by servers or plugins.
pub const REPO: &str = "errormoonlight1225/OpenCraft-Launcher";

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub html_url: String,
    pub prerelease: bool,
    /// The asset matching this platform, if any.
    pub asset: Option<Asset>,
}

pub fn current() -> &'static str {
    VERSION
}

/// Parse `1.2.3`, `1.2.3-beta.1`, `v1.2.3` into (numeric parts, pre-release tag).
/// A release (no pre tag) outranks a pre-release with the same numeric core.
fn parse(v: &str) -> (Vec<u64>, Option<String>) {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (v, None),
    };
    let nums = core.split('.').map(|s| s.trim().parse::<u64>().unwrap_or(0)).collect();
    (nums, pre)
}

/// Is `latest` strictly newer than `current`?
pub fn newer(latest: &str, current: &str) -> bool {
    let (ln, lp) = parse(latest);
    let (cn, cp) = parse(current);
    let len = ln.len().max(cn.len());
    for i in 0..len {
        let a = ln.get(i).copied().unwrap_or(0);
        let b = cn.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    // Same numeric core: a release beats a pre-release; otherwise compare pre tags.
    match (lp, cp) {
        (None, Some(_)) => true,  // latest is release, current is pre
        (Some(_), None) => false, // latest is pre, current is release
        (Some(l), Some(c)) => l.as_str() > c.as_str(),
        (None, None) => false,
    }
}

/// Running from an extracted AppImage? (`APPIMAGE` points at the .AppImage file.)
pub fn appimage_path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPIMAGE").map(std::path::PathBuf::from)
}

/// The release-asset filename that fits this OS/arch/package, if we ship one.
fn wanted_asset() -> Option<&'static str> {
    let arch64 = cfg!(target_arch = "x86_64");
    let arm = cfg!(target_arch = "aarch64");
    if cfg!(target_os = "windows") {
        if arch64 {
            Some("OpenCraftLauncher-windows-x64.exe")
        } else if arm {
            Some("OpenCraftLauncher-windows-arm64.exe")
        } else {
            None
        }
    } else if cfg!(target_os = "macos") {
        Some("OpenCraftLauncher-macos-universal.zip")
    } else if cfg!(target_os = "linux") {
        // Prefer the format matching how we're installed: AppImage if we run as
        // one, otherwise the .deb. Both are offered; this just picks the default.
        let appimage = appimage_path().is_some();
        match (appimage, arch64, arm) {
            (true, true, _) => Some("OpenCraftLauncher-linux-x64.AppImage"),
            (true, _, true) => Some("OpenCraftLauncher-linux-arm64.AppImage"),
            (false, true, _) => Some("OpenCraftLauncher-linux-x64.deb"),
            (false, _, true) => Some("OpenCraftLauncher-linux-arm64.deb"),
            _ => None,
        }
    } else {
        None
    }
}

fn api(url: &str) -> Result<Value> {
    let (status, body) = net::get_raw(url, &[("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28")])?;
    if status != 200 {
        return Err(format!("GitHub API HTTP {status}").into());
    }
    Ok(serde_json::from_slice(&body)?)
}

/// Parse `sha256  filename` lines into (name -> hash).
fn parse_sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let hash = it.next()?;
            let name = it.next()?.trim_start_matches('*');
            if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                Some((name.to_string(), hash.to_lowercase()))
            } else {
                None
            }
        })
        .collect()
}

/// Check the official release feed. Returns `Some` only when a strictly newer
/// release exists. `include_prerelease` controls whether beta tags count.
pub fn check(include_prerelease: bool) -> Result<Option<Release>> {
    // Latest stable first; fall back to the full list when betas are wanted.
    let list = api(&format!("https://api.github.com/repos/{REPO}/releases?per_page=10"))?;
    let arr = list.as_array().cloned().unwrap_or_default();
    let rel = arr.iter().find(|r| {
        !r["draft"].as_bool().unwrap_or(false) && (include_prerelease || !r["prerelease"].as_bool().unwrap_or(false))
    });
    let Some(rel) = rel else { return Ok(None) };

    let tag = rel["tag_name"].as_str().unwrap_or("").to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if !newer(&version, current()) {
        return Ok(None);
    }

    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    // Load the checksum manifest if present.
    let sums = assets
        .iter()
        .find(|a| a["name"].as_str() == Some("SHA256SUMS.txt"))
        .and_then(|a| a["browser_download_url"].as_str())
        .and_then(|u| net::get_text(u).ok())
        .map(|t| parse_sums(&t))
        .unwrap_or_default();

    let asset = wanted_asset().and_then(|want| {
        assets.iter().find(|a| a["name"].as_str() == Some(want)).map(|a| {
            let name = want.to_string();
            let sha256 = sums.iter().find(|(n, _)| n == &name).map(|(_, h)| h.clone());
            Asset {
                sha256,
                url: a["browser_download_url"].as_str().unwrap_or("").to_string(),
                size: a["size"].as_u64().unwrap_or(0),
                name,
            }
        })
    });

    Ok(Some(Release {
        version,
        tag,
        notes: rel["body"].as_str().unwrap_or("").to_string(),
        html_url: rel["html_url"].as_str().unwrap_or("").to_string(),
        prerelease: rel["prerelease"].as_bool().unwrap_or(false),
        asset,
    }))
}

/// Download the matching asset into `updates/` and verify its SHA-256.
/// Returns the path to the verified file for the user to run/install.
pub fn download(rel: &Release, task: Option<&Task>) -> Result<std::path::PathBuf> {
    let asset = rel.asset.as_ref().ok_or("没有适用于当前平台的安装包")?;
    let dir = paths::ensure(paths::data().join("updates"));
    let dest = dir.join(&asset.name);

    let mut d = net::Download::new(asset.url.clone(), dest.clone());
    if asset.size > 0 {
        d.size = Some(asset.size);
    }
    net::download(&d, task)?;

    if let Some(want) = asset.sha256.as_ref() {
        let bytes = std::fs::read(&dest)?;
        let got = net::sha256_bytes(&bytes);
        if !got.eq_ignore_ascii_case(want) {
            let _ = std::fs::remove_file(&dest);
            return Err(format!("校验失败：{} 与官方发布的哈希不符", asset.name).into());
        }
    } else {
        return Err("官方发布缺少 SHA256SUMS.txt，出于安全未安装".into());
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_ordering() {
        assert!(newer("0.1.1", "0.1.0"));
        assert!(newer("1.0.0", "0.9.9"));
        assert!(newer("1.0.0", "1.0.0-beta.1")); // release beats its own beta
        assert!(newer("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(!newer("1.0.0-beta.1", "1.0.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.1"));
        assert!(newer("1.2.0", "1.1.9"));
        // four-part versions
        assert!(newer("1.0.0.1", "1.0.0-beta.1"));
        assert!(newer("1.0.0.2", "1.0.0.1"));
        assert!(!newer("1.0.0.1", "1.0.0.1"));
        assert!(newer("1.0.1", "1.0.0.1"));
    }

    #[test]
    fn sums_parse() {
        let t = "abc  file.txt\n\
                 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  OpenCraftLauncher-linux-x64.AppImage\n";
        let s = parse_sums(t);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "OpenCraftLauncher-linux-x64.AppImage");
    }
}
