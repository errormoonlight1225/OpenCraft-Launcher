//! Launcher core: everything that does not draw pixels.

pub mod accounts;
pub mod agent;
pub mod config;
pub mod gamedirs;
pub mod hooks;
pub mod install;
pub mod instances;
pub mod java;
pub mod launch;
pub mod loaders;
pub mod migration;
pub mod modrinth;
pub mod net;
pub mod packs;
pub mod curseforge;
pub mod paths;
pub mod platform;
pub mod selfupdate;
pub mod serverping;
pub mod skins;
pub mod sync;
pub mod tasks;
pub mod terracotta;
pub mod versions;
pub mod worlddl;

#[allow(unused_imports)]
pub use tasks::anyhow_lite::{Error, Result};
pub use tasks::Task;

use std::sync::OnceLock;

static REPAINT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Install the UI's repaint callback (so worker threads can wake the UI).
pub fn set_repaint(f: impl Fn() + Send + Sync + 'static) {
    let _ = REPAINT.set(Box::new(f));
}

pub fn request_repaint() {
    if let Some(f) = REPAINT.get() {
        f();
    }
}

pub const VERSION: &str = ocl_version!();

/* ---------------- toasts (shown by the UI) ---------------- */
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

static TOASTS: std::sync::Mutex<Vec<(String, ToastKind)>> = std::sync::Mutex::new(Vec::new());

pub fn toast(msg: impl Into<String>, kind: ToastKind) {
    TOASTS.lock().unwrap().push((msg.into(), kind));
    request_repaint();
}

pub fn take_toasts() -> Vec<(String, ToastKind)> {
    std::mem::take(&mut *TOASTS.lock().unwrap())
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn release_notes_match_launcher() {
        let title = include_str!("../../RELEASE_NOTES.md").lines().next().unwrap();
        let version = super::VERSION.replace('-', " ");
        assert_eq!(title, format!("## Open Craft Launcher {version}"));
    }

    #[test]
    fn version_matches_cargo() {
        // Cargo.toml must hold the first three parts of the launcher version.
        let cargo = env!("CARGO_PKG_VERSION");
        assert!(super::VERSION == cargo || super::VERSION.starts_with(&format!("{cargo}.")), "{} vs Cargo {cargo}", super::VERSION);
    }
}
