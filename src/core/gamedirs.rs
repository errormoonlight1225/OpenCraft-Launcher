//! Game folders (`.minecraft` directories), like PCL's folder list and HMCL's
//! 游戏目录: the launcher's own folder, the official launcher's one, and any
//! folders the user added. The selected one is `config.game_dir`.

use super::{config, paths};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub struct Dir {
    pub name: String,
    pub path: PathBuf,
    /// Added by the user (can be removed from the list).
    pub custom: bool,
}

static CHANGED: AtomicBool = AtomicBool::new(false);

/// True once after the selected folder changed (the UI reloads its lists).
pub fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

fn same(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    a == b || c(a) == c(b)
}

fn default_name(p: &Path) -> String {
    let n = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    // ".minecraft" says little: use the folder that contains it.
    if n.eq_ignore_ascii_case(".minecraft") || n.eq_ignore_ascii_case("minecraft") {
        if let Some(parent) = p.parent().and_then(|x| x.file_name()) {
            return parent.to_string_lossy().to_string();
        }
    }
    if n.is_empty() {
        p.display().to_string()
    } else {
        n
    }
}

/// Every folder to offer, current one included even if it is not in the list.
pub fn all() -> Vec<Dir> {
    let c = config::get();
    let mut v = vec![Dir { name: "启动器文件夹".into(), path: paths::data().join(".minecraft"), custom: false }];
    let official = paths::official_game_dir();
    if official.join("versions").is_dir() {
        v.push(Dir { name: "官方启动器文件夹".into(), path: official, custom: false });
    }
    for d in &c.game_dirs {
        let p = PathBuf::from(&d.path);
        if !v.iter().any(|x| same(&x.path, &p)) {
            v.push(Dir { name: if d.name.trim().is_empty() { default_name(&p) } else { d.name.clone() }, path: p, custom: true });
        }
    }
    let cur = paths::game();
    if !v.iter().any(|x| same(&x.path, &cur)) {
        v.push(Dir { name: default_name(&cur), path: cur, custom: false });
    }
    v
}

pub fn is_current(p: &Path) -> bool {
    same(p, &paths::game())
}

/// The `.minecraft` folder that `p` stands for: the folder itself, the
/// `.minecraft` inside it (PCL / HMCL portable folders), or the game folder
/// a `versions` folder or a single version folder belongs to.
pub fn resolve(p: &Path) -> Result<PathBuf, String> {
    if !p.is_dir() {
        return Err(if p.exists() { "请选择文件夹，而不是文件".into() } else { "文件夹不存在".into() });
    }
    if p.join("instance.cfg").exists() || p.join("mmc-pack.json").exists() {
        return Err("这是 Prism / MultiMC 的实例文件夹，请在 Prism / MultiMC 里导出成整合包（.mrpack）后再导入".into());
    }
    if p.join("versions").is_dir() {
        return Ok(p.to_path_buf());
    }
    for sub in [".minecraft", "minecraft"] {
        if p.join(sub).join("versions").is_dir() {
            return Ok(p.join(sub));
        }
    }
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if name.eq_ignore_ascii_case("versions") {
        if let Some(parent) = p.parent() {
            return Ok(parent.to_path_buf());
        }
    }
    // A single version folder: <game>/versions/<id>/<id>.json
    if p.join(format!("{name}.json")).is_file() {
        if let Some(game) = p.parent().filter(|v| v.file_name().map(|n| n.eq_ignore_ascii_case("versions")).unwrap_or(false)).and_then(|v| v.parent()) {
            return Ok(game.to_path_buf());
        }
        return Err(format!("「{name}」是一个单独的版本文件夹，请把它放进某个游戏文件夹的 versions 里，或者直接添加那个游戏文件夹"));
    }
    if p.parent().is_none() {
        return Err("不能把磁盘根目录用作游戏文件夹".into());
    }
    // Anything else (for example a new, empty folder) becomes a new game folder.
    Ok(p.to_path_buf())
}

/// Add the folder `p` stands for to the list and switch to it.
pub fn add(p: &Path) -> Result<PathBuf, String> {
    let dir = resolve(p)?;
    config::update(|c| {
        if !c.game_dirs.iter().any(|d| same(Path::new(&d.path), &dir)) {
            c.game_dirs.push(config::GameDir { name: String::new(), path: dir.display().to_string() });
        }
    });
    select(&dir);
    Ok(dir)
}

pub fn select(p: &Path) {
    let launcher = paths::data().join(".minecraft");
    let v = if same(p, &launcher) { String::new() } else { p.display().to_string() };
    config::update(|c| c.game_dir = v);
    paths::ensure(paths::game().join("versions"));
    CHANGED.store(true, Ordering::SeqCst);
}

/// Remove a user-added folder from the list (files stay on disk).
pub fn remove(p: &Path) {
    let cur = is_current(p);
    config::update(|c| c.game_dirs.retain(|d| !same(Path::new(&d.path), p)));
    if cur {
        select(&paths::data().join(".minecraft"));
    }
}

pub fn rename(p: &Path, name: &str) {
    config::update(|c| {
        if let Some(d) = c.game_dirs.iter_mut().find(|d| same(Path::new(&d.path), p)) {
            d.name = name.trim().to_string();
        }
    });
}

/// Native folder picker on a background thread; adds and selects the folder.
pub fn pick_and_add() {
    std::thread::spawn(|| {
        let t0 = std::time::Instant::now();
        // The async dialog: on macOS the blocking one must run on the main thread.
        let picked = pollster::block_on(rfd::AsyncFileDialog::new().set_title("选择游戏文件夹（.minecraft）").pick_folder()).map(|h| h.path().to_path_buf());
        let Some(p) = picked else {
            // Returning at once means no dialog could be shown (on Linux: no
            // desktop portal), not that the user cancelled.
            if t0.elapsed() < std::time::Duration::from_millis(400) {
                super::toast("无法打开文件夹选择窗口，请把文件夹拖进启动器窗口，或者在下面输入路径", super::ToastKind::Warn);
            }
            return;
        };
        match add(&p) {
            Ok(d) => super::toast(format!("已添加并切换到游戏文件夹：{}", d.display()), super::ToastKind::Success),
            Err(e) => super::toast(e, super::ToastKind::Error),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_common_layouts() {
        let base = std::env::temp_dir().join(format!("ocl-gd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("PCL").join(".minecraft");
        std::fs::create_dir_all(game.join("versions").join("1.20.1")).unwrap();
        std::fs::write(game.join("versions").join("1.20.1").join("1.20.1.json"), "{}").unwrap();
        assert_eq!(resolve(&game).unwrap(), game);
        assert_eq!(resolve(&base.join("PCL")).unwrap(), game);
        assert_eq!(resolve(&game.join("versions")).unwrap(), game);
        assert_eq!(resolve(&game.join("versions").join("1.20.1")).unwrap(), game);
        let prism = base.join("inst");
        std::fs::create_dir_all(&prism).unwrap();
        std::fs::write(prism.join("instance.cfg"), "").unwrap();
        assert!(resolve(&prism).is_err());
        let empty = base.join("new");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(resolve(&empty).unwrap(), empty);
        let _ = std::fs::remove_dir_all(&base);
    }
}
