//! Beta: save a multiplayer world on the client.
//!
//! The launcher does not touch the game itself: it finds an open-source
//! world-downloader mod on Modrinth that fits the instance (Minecraft version
//! and loader), installs it with its dependencies, and explains how to use
//! it. The mod saves the chunks the player has loaded into a singleplayer
//! world under `saves/`.

use super::{instances, modrinth, Result};
use std::path::PathBuf;

pub struct Candidate {
    pub slug: &'static str,
    pub name: &'static str,
    /// What to do in game once it is installed.
    pub usage: &'static str,
    /// File name fragments that identify an installed copy.
    pub files: &'static [&'static str],
}

/// Tried in this order; the first with a compatible version wins.
pub const CANDIDATES: &[Candidate] = &[
    Candidate {
        slug: "worldtools",
        name: "WorldTools",
        usage: "进入服务器后按 F12（或在聊天栏输入 /worldtools capture）开始捕获，然后正常游玩，箱子等容器要打开过才会保存。再按一次 F12（或再次执行命令）停止并保存，存档会出现在单人游戏列表中。按 F10 或在 Esc 菜单里可以打开 WorldTools 设置，选择要保存的内容。",
        files: &["worldtools"],
    },
    Candidate {
        slug: "world-downloader",
        name: "World Downloader",
        usage: "进入服务器后在游戏菜单（Esc）或模组的按键中开始下载，退出服务器时保存；具体操作见模组页面。",
        files: &["world-downloader", "worlddownloader"],
    },
    Candidate {
        slug: "simple-world-downloader",
        name: "Simple World Downloader",
        usage: "进入服务器后在游戏菜单（Esc）中开始下载，退出服务器时保存；具体操作见模组页面。",
        files: &["simple-world-downloader", "simpleworlddownloader"],
    },
    Candidate {
        slug: "wdl",
        name: "WDL",
        usage: "进入服务器后在游戏菜单（Esc）中找到下载按钮，退出服务器时保存；具体操作见模组页面。",
        files: &["wdl-", "wdl_"],
    },
];

pub fn modrinth_url(slug: &str) -> String {
    format!("https://modrinth.com/mod/{slug}")
}

/// An installed world downloader in the instance: (candidate index, file, enabled).
pub fn installed(inst: &instances::Instance) -> Option<(usize, String, bool)> {
    for m in instances::list_mods(inst) {
        let f = m.file.to_lowercase();
        if let Some(i) = CANDIDATES.iter().position(|c| c.files.iter().any(|x| f.starts_with(x))) {
            return Some((i, m.file, m.enabled));
        }
    }
    None
}

/// Find a downloader that supports the instance.
pub fn find(inst: &instances::Instance) -> Result<(usize, modrinth::ProjectVersion)> {
    if inst.loader == "vanilla" || inst.loader.is_empty() {
        return Err("原版实例不能加载模组：请为这个版本安装 Fabric、Quilt 或 Forge 后再试".into());
    }
    let mut last_err = None;
    for (i, c) in CANDIDATES.iter().enumerate() {
        let loaders: Vec<&str> = if inst.loader == "quilt" { vec!["quilt", "fabric"] } else { vec![inst.loader.as_str()] };
        for l in loaders {
            match modrinth::project_versions(c.slug, Some(&inst.mc_version), Some(l)) {
                Ok(list) => {
                    // Prefer a release, then anything.
                    if let Some(v) = list.iter().find(|v| v.kind == "release").or(list.first()) {
                        return Ok((i, v.clone()));
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }
    }
    match last_err {
        Some(e) if e.0.contains("网络") || e.0.contains("连接") => Err(e),
        _ => Err(format!("Modrinth 上暂时没有支持 Minecraft {} + {} 的地图下载模组", inst.mc_version, instances::loader_name(&inst.loader)).into()),
    }
}

/// Install the downloader (and required dependencies such as Fabric API).
pub fn install(inst_id: &str) -> Result<String> {
    let inst = instances::load(inst_id).ok_or("找不到实例")?;
    let (i, v) = find(&inst)?;
    modrinth::install_into(inst_id, "mod", &v, true, None)?;
    Ok(format!("{} {}", CANDIDATES[i].name, v.number))
}

/// Saved worlds, newest first: (folder name, modified ms).
pub fn saves(inst: &instances::Instance) -> Vec<(String, u64)> {
    let dir = inst.game_dir().join("saves");
    let mut v: Vec<(String, u64)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| {
                    let t = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                    (e.file_name().to_string_lossy().to_string(), t)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

pub fn saves_dir(inst: &instances::Instance) -> PathBuf {
    super::paths::ensure(inst.game_dir().join("saves"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(mc: &str, loader: &str) -> instances::Instance {
        instances::Instance { id: "t".into(), mc_version: mc.into(), loader: loader.into(), loader_version: String::new(), kind: String::new(), settings: Default::default() }
    }

    #[test]
    fn vanilla_is_refused() {
        assert!(find(&inst("1.20.1", "vanilla")).is_err());
    }

    /// Needs network: cargo test -- --ignored
    #[test]
    #[ignore]
    fn finds_downloaders() {
        for (mc, l) in [("1.20.1", "fabric"), ("1.20.1", "forge"), ("1.21.1", "fabric"), ("1.21.1", "neoforge"), ("1.20.1", "quilt")] {
            match find(&inst(mc, l)) {
                Ok((i, v)) => println!("{mc} {l}: {} {}", CANDIDATES[i].name, v.number),
                Err(e) => println!("{mc} {l}: {}", e.0),
            }
        }
    }
}
