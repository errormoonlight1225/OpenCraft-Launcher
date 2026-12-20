//! Open Craft Launcher — a Minecraft launcher with Lua plugins.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

/// The launcher's version as users see it (four parts, e.g. 1.0.0.1). Cargo
/// only accepts three-part semver, so Cargo.toml holds the first three; a
/// test in `core` keeps the two in step. The release workflow reads it here.
macro_rules! ocl_version {
    () => {
        "1.1.0.1-beta"
    };
}

mod cli;
mod core;
mod mcp;
mod network;
mod ocauth;
mod p2p;
mod plugins;
mod remote;
mod ui;

fn init_logging() {
    struct Logger(std::sync::Mutex<Option<std::fs::File>>);
    impl log::Log for Logger {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Info
        }
        fn log(&self, r: &log::Record) {
            let skip = ["wgpu", "naga", "eframe", "egui", "winit", "sctk", "calloop", "tracing"];
            if !self.enabled(r.metadata()) || skip.iter().any(|s| r.target().starts_with(s)) {
                return;
            }
            let line = format!("[{}] [{}] {}\n", crate::core::platform::now_ms() / 1000, r.level(), r.args());
            eprint!("{line}");
            if let Some(f) = self.0.lock().unwrap().as_mut() {
                use std::io::Write;
                let _ = f.write_all(line.as_bytes());
            }
        }
        fn flush(&self) {}
    }
    let dir = core::paths::ensure(core::paths::logs());
    let file = std::fs::File::create(dir.join("launcher.log")).ok();
    let _ = log::set_boxed_logger(Box::new(Logger(std::sync::Mutex::new(file))));
    log::set_max_level(log::LevelFilter::Info);
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("{}", core::VERSION);
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    // In-place update helper (the new build swapping itself in, then restarting).
    if let Some(code) = core::selfupdate::apply_helper(&args) {
        std::process::exit(code);
    }
    init_logging();
    core::selfupdate::after_restart(&args);
    core::net::init_tls();
    remote::init();
    if args.iter().any(|a| a == "--mcp") {
        // stdout belongs to the MCP protocol from here on
        crate::core::config::get();
        std::process::exit(mcp::main());
    }
    if let Some(code) = cli::main(&args) {
        core::config::flush();
        std::process::exit(code);
    }
    log::info!("Open Craft Launcher {} on {}", core::VERSION, core::platform::os_display());
    let r = ui::run();
    core::config::flush();
    if let Err(e) = r {
        log::error!("fatal: {e}");
        eprintln!("{e}");
        std::process::exit(1);
    }
}
