//! Launcher self-update, done in place like PCL CE / HMCL: the new build is
//! downloaded next to the running one, started with `--apply-update`, waits
//! for the old process to exit, swaps itself in (keeping a backup to roll back
//! to) and restarts the launcher.
//!
//! It only ever talks to the launcher's own official GitHub release feed and
//! only installs the asset for this platform after checking it against the
//! release's `SHA256SUMS.txt`. Updates are started by the user (or by the
//! user's own 自动更新 setting); game servers cannot trigger them — see
//! `src/remote.rs`, whose `launcher.check` only reports versions.

use super::{net, paths, Result, Task, VERSION};
use std::path::{Path, PathBuf};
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
        // Installed from the .deb (in /usr) → .deb; AppImage or a loose binary → AppImage.
        let appimage = !installed_by_deb();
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
    let mut feed = format!("https://api.github.com/repos/{REPO}/releases?per_page=10");
    // Debug builds only: point at a local test feed (release builds ignore it).
    if cfg!(debug_assertions) {
        if let Ok(f) = std::env::var("OCL_TEST_UPDATE_FEED") {
            feed = f;
        }
    }
    let list = api(&feed)?;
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

fn installed_by_deb() -> bool {
    cfg!(target_os = "linux") && appimage_path().is_none() && std::env::current_exe().map(|p| p.starts_with("/usr/")).unwrap_or(false)
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ocl-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// What an update replaces on this install.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Swap a file (Windows .exe, AppImage, loose binary) or a macOS .app folder.
    Replace,
    /// Installed from the .deb: hand the new .deb to the system package manager.
    Deb,
}

#[derive(Clone, Debug)]
pub struct Prepared {
    pub kind: Kind,
    pub version: String,
    /// Verified new build: a file, a .app folder or a .deb.
    pub source: PathBuf,
    /// What gets replaced (the running exe / AppImage / .app).
    pub target: PathBuf,
}

/// The file or .app folder this launcher runs from, if it can be replaced.
fn replace_target() -> std::result::Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let target = if let Some(a) = appimage_path() {
        a
    } else if cfg!(target_os = "macos") {
        exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf).ok_or("不是从 .app 运行的，无法自动更新")?
    } else {
        exe
    };
    let dir = target.parent().ok_or("找不到启动器所在目录")?;
    if !dir_writable(dir) {
        return Err(format!("启动器所在目录没有写入权限（{}），请手动更新或换一个目录", dir.display()));
    }
    Ok(target)
}

/// Where the downloaded build is kept until it is swapped in.
fn staging_name(target: &Path) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let dir = target.parent().unwrap_or(Path::new("."));
    if cfg!(windows) {
        let stem = name.strip_suffix(".exe").unwrap_or(&name);
        dir.join(format!("{stem}.update.exe"))
    } else if let Some(stem) = name.strip_suffix(".AppImage") {
        dir.join(format!("{stem}.update.AppImage"))
    } else {
        dir.join(format!("{name}.update"))
    }
}

fn backup_name(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// Download directly from GitHub, verify and stage the update next to the
/// launcher. Nothing is replaced yet.
pub fn prepare(rel: &Release, task: Option<&Task>) -> Result<Prepared> {
    let asset = rel.asset.as_ref().ok_or("没有适用于当前平台的安装包")?;
    let want = asset.sha256.clone().ok_or("官方发布缺少 SHA256SUMS.txt，出于安全不会安装")?;
    let deb = installed_by_deb();
    let target = if deb { std::env::current_exe()? } else { replace_target()? };
    let dl = if deb {
        paths::ensure(paths::data().join("updates")).join(&asset.name)
    } else if cfg!(target_os = "macos") {
        paths::ensure(target.parent().unwrap().join(".ocl-update")).join(&asset.name)
    } else {
        staging_name(&target)
    };
    let _ = std::fs::remove_file(&dl);
    net::download_update(&asset.url, &dl, asset.size, task)?;
    if let Some(t) = task {
        t.check()?;
        t.stage("校验");
    }
    let got = {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        let mut f = std::fs::File::open(&dl)?;
        std::io::copy(&mut f, &mut h)?;
        hex::encode(h.finalize())
    };
    if !got.eq_ignore_ascii_case(&want) {
        let _ = std::fs::remove_file(&dl);
        return Err(format!("校验失败：{} 与官方发布的哈希不符", asset.name).into());
    }
    if deb {
        return Ok(Prepared { kind: Kind::Deb, version: rel.version.clone(), source: dl, target });
    }
    let source = if cfg!(target_os = "macos") {
        let out = dl.parent().unwrap().join("extract");
        let _ = std::fs::remove_dir_all(&out);
        let st = std::process::Command::new("ditto").arg("-x").arg("-k").arg(&dl).arg(&out).status()?;
        let _ = std::fs::remove_file(&dl);
        if !st.success() {
            return Err("解压更新包失败".into());
        }
        std::fs::read_dir(&out)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app")).ok_or("更新包里没有 .app")?
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dl, std::fs::Permissions::from_mode(0o755))?;
        }
        dl
    };
    Ok(Prepared { kind: Kind::Replace, version: rel.version.clone(), source, target })
}

/// The program to run for `--apply-update`: the new build itself.
fn helper_exe(p: &Prepared) -> PathBuf {
    if p.source.is_dir() {
        p.source.join("Contents/MacOS/opencraft-launcher")
    } else {
        p.source.clone()
    }
}

/// Start swapping in a prepared update. The caller must exit the launcher
/// right after this returns Ok (the helper waits for this process to end).
pub fn apply(p: &Prepared, restart: bool) -> Result<()> {
    super::config::flush();
    match p.kind {
        Kind::Replace => {
            std::process::Command::new(helper_exe(p))
                .arg("--apply-update")
                .arg(std::process::id().to_string())
                .arg(&p.target)
                .arg(&p.source)
                .arg(if restart { "1" } else { "0" })
                .spawn()?;
            Ok(())
        }
        Kind::Deb => {
            // pkexec shows the system's password prompt; apt installs the .deb.
            let st = std::process::Command::new("pkexec").args(["apt-get", "install", "-y", "--allow-downgrades"]).arg(&p.source).status();
            match st {
                Ok(s) if s.success() => {
                    let _ = std::fs::remove_file(&p.source);
                    if restart {
                        std::process::Command::new(&p.target).arg("--update-finished").spawn()?;
                    }
                    Ok(())
                }
                Ok(_) => Err("安装被取消或失败".into()),
                Err(_) => {
                    paths::open_path(&p.source);
                    Err("没有找到 pkexec，已用系统软件安装器打开新版本，请手动完成安装".into())
                }
            }
        }
    }
}

fn wait_for_exit(pid: u32) {
    #[cfg(unix)]
    for _ in 0..600 {
        if unsafe { libc::kill(pid as i32, 0) } != 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 60_000);
            CloseHandle(h);
        }
        // Windows keeps the exe locked for a moment after exit.
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

fn remove_any(p: &Path) -> bool {
    if p.is_dir() {
        std::fs::remove_dir_all(p).is_ok()
    } else {
        std::fs::remove_file(p).is_ok() || !p.exists()
    }
}

fn swap(target: &Path, source: &Path) -> std::result::Result<PathBuf, String> {
    let backup = backup_name(target);
    remove_any(&backup);
    let mut moved = false;
    for _ in 0..50 {
        if std::fs::rename(target, &backup).is_ok() {
            moved = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if !moved {
        return Err(format!("无法移动旧版本：{}", target.display()));
    }
    let r = if source.is_dir() {
        std::fs::rename(source, target).map_err(|e| e.to_string())
    } else {
        std::fs::copy(source, target).map(|_| ()).map_err(|e| e.to_string()).and_then(|_| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            Ok(())
        })
    };
    if let Err(e) = r {
        // Roll back.
        remove_any(target);
        let _ = std::fs::rename(&backup, target);
        return Err(format!("替换文件失败：{e}"));
    }
    Ok(backup)
}

fn relaunch(target: &Path, args: &[std::ffi::OsString]) {
    let r = if target.is_dir() {
        std::process::Command::new("open").arg("-n").arg(target).arg("--args").args(args).spawn()
    } else {
        std::process::Command::new(target).args(args).spawn()
    };
    if let Err(e) = r {
        log::error!("relaunch failed: {e}");
    }
}

// In an extracted AppImage current_exe() is the inner binary. The pinned
// runtime supervises it directly. Verify the actual parent executable as
// well as both paths so forged APPIMAGE/APPDIR values alone cannot authorize
// copying a different file.
#[cfg(target_os = "linux")]
fn running_staged_appimage(me: &Path, source: &Path, target: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    let Some(dir) = std::env::var_os("APPDIR") else { return false };
    let inner = PathBuf::from(dir).join("usr/bin/opencraft-launcher");
    if staging_name(target) != source
        || appimage_path().as_deref() != Some(source)
        || inner.canonicalize().ok().as_deref() != Some(me)
    {
        return false;
    }
    let parent = format!("/proc/{}/exe", unsafe { libc::getppid() });
    match (source.symlink_metadata(), std::fs::metadata(parent)) {
        (Ok(file), Ok(runtime)) => file.is_file() && file.dev() == runtime.dev() && file.ino() == runtime.ino(),
        _ => false,
    }
}

/// Entry point of the new build started with
/// `--apply-update <old pid> <target> <source> <restart 0|1>`.
pub fn apply_helper(args: &[String]) -> Option<i32> {
    let i = args.iter().position(|a| a == "--apply-update")?;
    let (Some(pid), Some(target), Some(source), restart) = (args.get(i + 1).and_then(|p| p.parse::<u32>().ok()), args.get(i + 2), args.get(i + 3), args.get(i + 4).map(|r| r == "1").unwrap_or(true)) else {
        return Some(2);
    };
    let (target, source) = (PathBuf::from(target), PathBuf::from(source));
    // Only ever swap in *this* program: the running exe must be the source
    // (or live inside the source .app or AppImage). Stops the flag from being used to
    // copy arbitrary files around.
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    let src = source.canonicalize().ok();
    let ok = match (&me, &src) {
        #[cfg(target_os = "linux")]
        (Some(me), Some(src)) if src == &source && running_staged_appimage(me, src, &target) => true,
        (Some(me), Some(src)) => me == src || (src.is_dir() && me.starts_with(src)),
        _ => false,
    };
    if !ok {
        eprintln!("--apply-update: source is not this program");
        return Some(2);
    }
    wait_for_exit(pid);
    let result = swap(&target, &source);
    if restart {
        let args: Vec<std::ffi::OsString> = match &result {
            Ok(backup) => vec!["--update-finished".into(), source.clone().into(), backup.clone().into()],
            Err(e) => vec!["--update-failed".into(), e.into()],
        };
        relaunch(&target, &args);
    }
    Some(if result.is_ok() { 0 } else { 1 })
}

/// Message for the first frame after an update restart: Ok(new version) or Err(reason).
static AFTER_UPDATE: std::sync::Mutex<Option<std::result::Result<String, String>>> = std::sync::Mutex::new(None);

pub fn take_after_update() -> Option<std::result::Result<String, String>> {
    AFTER_UPDATE.lock().unwrap().take()
}

/// Handle `--update-finished <staged> <backup>` / `--update-failed <reason>`
/// at start-up: remember the message and clean up the leftovers.
pub fn after_restart(args: &[String]) {
    if let Some(i) = args.iter().position(|a| a == "--update-failed") {
        let why = args.get(i + 1).cloned().unwrap_or_default();
        *AFTER_UPDATE.lock().unwrap() = Some(Err(why));
        return;
    }
    let Some(i) = args.iter().position(|a| a == "--update-finished") else {
        // 自动下载并安装更新 swaps on exit without restarting, so a normal
        // start sweeps that update's staged build and backup (never while an
        // update is being applied: the helper is gone by the time we run).
        if let Ok(target) = replace_target() {
            let junk = [staging_name(&target), backup_name(&target)];
            if junk.iter().any(|p| p.exists()) {
                std::thread::spawn(move || {
                    // Leave anything touched in the last minutes alone: another
                    // instance may be downloading or applying it right now.
                    let fresh = |p: &Path| p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() < 300);
                    for p in junk {
                        if p.exists() && !fresh(&p) {
                            remove_any(&p);
                        }
                    }
                });
            }
        }
        return;
    };
    *AFTER_UPDATE.lock().unwrap() = Some(Ok(VERSION.to_string()));
    // Only delete our own leftovers (staged build, .old backup, mac staging dir).
    let ours = |p: &Path| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        n.ends_with(".old") || n.contains(".update") || p.ancestors().any(|a| a.file_name().is_some_and(|f| f == ".ocl-update"))
    };
    let mut junk: Vec<PathBuf> = args[i + 1..].iter().take(2).map(PathBuf::from).filter(|p| ours(p)).collect();
    if let Some(stage) = junk.iter().find_map(|p| p.ancestors().find(|a| a.file_name().is_some_and(|f| f == ".ocl-update")).map(Path::to_path_buf)) {
        junk.push(stage);
    }
    std::thread::spawn(move || {
        // The helper may still be exiting; retry for a few seconds.
        for _ in 0..30 {
            junk.retain(|p| p.exists() && !remove_any(p));
            if junk.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    });
}

/* ---------------- shared controller (used by every layout's UI) ---------------- */

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Latest,
    Available,
    Downloading,
    /// Downloaded and verified; installs on 重启安装 (or on exit).
    Ready,
    Failed(String),
}

#[derive(Clone)]
pub struct UpdateState {
    pub phase: Phase,
    pub release: Option<Release>,
    pub task: Option<std::sync::Arc<Task>>,
    pub prepared: Option<Prepared>,
    /// The check was started automatically at launch (show the prompt once).
    pub auto: bool,
    /// The user closed the prompt for this session.
    pub dismissed: bool,
    /// Show the layout's update prompt (launch check / menu check), not just
    /// the status on the settings page.
    pub prompt: bool,
    pub background: bool,
}

static STATE: std::sync::Mutex<UpdateState> = std::sync::Mutex::new(UpdateState { phase: Phase::Idle, release: None, task: None, prepared: None, auto: false, dismissed: false, prompt: false, background: false });
static EXIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn state() -> UpdateState {
    STATE.lock().unwrap().clone()
}

fn set(f: impl FnOnce(&mut UpdateState)) {
    f(&mut STATE.lock().unwrap());
    super::request_repaint();
}

/// The UI polls this and closes the window when set (after 重启安装).
pub fn exit_requested() -> bool {
    EXIT.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn background() {
    set(|s| { if !s.dismissed && s.task.is_some() { s.background = true; } });
}

pub fn show_details() {
    set(|s| {
        s.background = false;
        s.dismissed = false;
        s.auto = false;
        s.prompt = true;
    });
}

pub fn cancel_download() {
    let mut s = STATE.lock().unwrap();
    if s.phase != Phase::Downloading { return; }
    if let Some(task) = &s.task {
        task.cancel();
        super::tasks::dismiss(task.id);
    }
    s.phase = Phase::Available;
    s.background = false;
    s.dismissed = true;
    drop(s);
    super::toast("已取消更新下载", super::ToastKind::Info);
}

pub fn dismiss() {
    set(|s| { s.dismissed = true; s.background = false; });
}

/// Prism's 「跳过此版本」.
pub fn skip_version() {
    if let Some(v) = state().release.map(|r| r.version) {
        super::config::update(|c| c.update_skipped = v);
    }
    dismiss();
}

/// Check the feed in the background. `auto` = launched at start-up (silent on
/// errors, honours 跳过此版本); `prompt` = pop the layout's update prompt.
pub fn start_check(auto: bool, prompt: bool) {
    let st = state();
    let busy = matches!(st.phase, Phase::Checking | Phase::Downloading) || st.task.is_some_and(|t| !t.state().done);
    if busy {
        return;
    }
    set(|s| {
        s.phase = Phase::Checking;
        s.background = false;
        s.task = None;
        s.release = None;
        s.prepared = None;
        s.auto = auto;
        s.prompt = prompt;
        s.dismissed = false;
    });
    std::thread::spawn(move || {
        let c = super::config::get();
        let r = check(c.update_channel == "beta");
        let skipped = |r: &Release| auto && r.version == c.update_skipped;
        match r {
            Ok(Some(rel)) if !skipped(&rel) => {
                set(|s| {
                    s.phase = Phase::Available;
                    s.release = Some(rel);
                });
                if auto && matches!(c.update_mode.as_str(), "download" | "install_on_exit") {
                    start_download();
                }
            }
            Ok(_) => set(|s| s.phase = Phase::Latest),
            Err(e) => set(|s| s.phase = if auto { Phase::Idle } else { Phase::Failed(format!("检查更新失败：{e}")) }),
        }
    });
}

/// Register the task under the state lock before the worker can finish.
pub fn start_download() {
    let mut s = STATE.lock().unwrap();
    let Some(rel) = s.release.clone() else { return };
    if !matches!(s.phase, Phase::Available | Phase::Failed(_)) { return; }
    if s.task.as_ref().is_some_and(|t| !t.state().done) {
        super::toast("正在结束上次下载，请稍后重试", super::ToastKind::Info);
        return;
    }
    s.phase = Phase::Downloading;
    s.background = !s.prompt || s.dismissed
        || (s.auto && matches!(super::config::get().update_mode.as_str(), "download" | "install_on_exit"));
    s.dismissed = false;
    s.prepared = None;
    s.task = Some(super::tasks::spawn(format!("下载启动器更新 {}", rel.version), move |t| {
        t.stage("下载");
        let result = prepare(&rel, Some(t));
        let mut s = STATE.lock().unwrap();
        if t.cancelled() {
            // Even a cancellation during verification must not arm an install.
            if let Ok(p) = result {
                remove_any(&p.source);
            }
            return Ok(());
        }
        let notify = s.background;
        let result = match result {
            Ok(p) => {
                s.phase = Phase::Ready;
                s.prepared = Some(p);
                s.dismissed = false;
                if notify {
                    super::toast(format!("{} 已下载并校验，点击左下角查看更新", rel.version), super::ToastKind::Success);
                }
                Ok(())
            }
            Err(e) => {
                s.phase = Phase::Failed(e.0.clone());
                if notify {
                    super::toast("更新下载失败，可在左下角查看详情并重试", super::ToastKind::Error);
                }
                Err(e)
            }
        };
        drop(s);
        super::request_repaint();
        result
    }));
    drop(s);
    super::request_repaint();
}

/// 重启安装: swap in the prepared build and restart. On success the window closes.
/// Runs at most once at a time: the UI may call it again on the next frames
/// while the window is closing.
pub fn install_now() {
    use std::sync::atomic::Ordering::SeqCst;
    static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if exit_requested() || INSTALLING.swap(true, SeqCst) {
        return;
    }
    let Some(p) = state().prepared.clone() else {
        INSTALLING.store(false, SeqCst);
        return;
    };
    match apply(&p, true) {
        Ok(()) => EXIT.store(true, SeqCst),
        Err(e) => {
            set(|s| {
                s.phase = Phase::Failed(e.0);
                s.prepared = None;
            });
            INSTALLING.store(false, SeqCst);
        }
    }
    super::request_repaint();
}

/// On exit with 「自动下载并安装更新」: install without restarting.
pub fn install_on_exit() {
    if super::config::get().update_mode != "install_on_exit" || exit_requested() {
        return;
    }
    if let Some(p) = state().prepared.filter(|p| p.kind == Kind::Replace) {
        let _ = apply(&p, false);
    }
}

/// Progress of the running download: fraction (None = indeterminate, e.g.
/// while verifying) and a 「阶段 · 详情」 line.
pub fn progress() -> Option<(Option<f32>, String)> {
    let t = state().task?;
    let s = t.state();
    let text = if s.detail.is_empty() { s.stage } else { format!("{} · {}", s.stage, s.detail) };
    Some((s.progress, text))
}

/// Release notes without the download table / markdown noise, for dialogs.
pub fn notes_text(r: &Release) -> String {
    let mut out = Vec::new();
    for l in r.notes.lines() {
        let t = l.trim();
        if t.starts_with('|') || t.starts_with("macOS 版没有公证") {
            continue;
        }
        let t = t.trim_start_matches('#').trim().replace("**", "").replace('`', "");
        if (t == "下载" || t == format!("Open Craft Launcher {}", r.version)) && out.is_empty() {
            continue;
        }
        let t = match t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            Some(rest) => format!("• {rest}"),
            None => t,
        };
        out.push(t);
    }
    let s = out.join("\n");
    let s = s.trim().to_string();
    if s.is_empty() { "暂未上传更新日志".into() } else { s }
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
