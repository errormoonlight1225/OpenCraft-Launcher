//! Headless command line: useful on servers, in scripts and for testing.
//!
//!   opencraft-launcher --list
//!   opencraft-launcher --install 1.20.1 [--loader fabric] [--loader-version X] [--name NAME]
//!   opencraft-launcher --launch NAME [--offline PLAYER] [--server host:port]
//!   opencraft-launcher --sync NAME            (run server modpack sync)
//!   opencraft-launcher --install-plugin FILE

use crate::core::{self, accounts, config, instances, launch, loaders, tasks, versions};
use std::time::Duration;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Run a task and print its progress until it finishes.
fn run<F>(title: &str, f: F) -> bool
where
    F: FnOnce(&core::Task) -> core::Result<()> + Send + 'static,
{
    let t = tasks::spawn(title, f);
    let mut last = String::new();
    loop {
        let s = t.state();
        let line = match s.progress {
            Some(p) if !s.done => format!("[{:>3.0}%] {} {}", p * 100.0, s.stage, s.detail),
            _ => format!("[....] {} {}", s.stage, s.detail),
        };
        if line != last && !s.done {
            eprintln!("{line}");
            last = line;
        }
        if s.done {
            return match s.error {
                Some(e) => {
                    eprintln!("失败: {e}");
                    false
                }
                None => {
                    eprintln!("完成: {title}");
                    true
                }
            };
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Returns Some(exit code) if a CLI command was handled.
pub fn main(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Open Craft Launcher {}\n\n  --list\n  --install <mc> [--loader fabric|quilt|forge|neoforge] [--loader-version V] [--name N]\n  --launch <instance> [--offline PLAYER] [--server host:port]\n  --sync <instance>\n  --install-plugin <file.ocplugin|folder>\n  --make-sync-manifest <server dir> [--folders mods,config] [--base-url URL] [--minecraft V] [--server host:port] [--name N]\n  --net-host <mc port> [--room-name N] [--password P] [--net-server URL]\n  --net-join <room code> [--password P] [--net-server URL]\n  --version",
            core::VERSION
        );
        return Some(0);
    }
    if args.iter().any(|a| a == "--list") {
        for i in instances::list() {
            println!("{}\t{}\t{} {}", i.id, i.mc_version, i.loader, i.loader_version);
        }
        return Some(0);
    }
    if let Some(mc) = arg(args, "--install") {
        let loader = arg(args, "--loader").unwrap_or_else(|| "vanilla".into());
        let lver = arg(args, "--loader-version");
        let name = arg(args, "--name").unwrap_or_else(|| if loader == "vanilla" { mc.clone() } else { format!("{mc}-{loader}") });
        let ok = run(&format!("安装 {name}"), move |task| {
            let base = if loader == "vanilla" {
                versions::get_version_json(&mc)?;
                mc.clone()
            } else {
                let list = loaders::versions_for(&loader, &mc)?;
                let lv = match &lver {
                    Some(v) => list.into_iter().find(|l| &l.version == v).ok_or("找不到该加载器版本")?,
                    None => list.iter().find(|l| l.stable).or(list.first()).cloned().ok_or("该 Minecraft 版本没有可用的加载器")?,
                };
                loaders::install_loader(&loader, &mc, &lv, Some(task))?
            };
            let id = if instances::load(&name).is_some() { name.clone() } else { instances::create_from(&base, &name)? };
            let v = versions::resolve(&id)?;
            let inst = instances::load(&id).ok_or("实例创建失败")?;
            core::install::install(&v, &inst.game_dir(), Some(task))?;
            println!("{id}");
            Ok(())
        });
        return Some(if ok { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--net-host" || a == "--net-join") {
        return Some(net(args));
    }
    if let Some(dir) = arg(args, "--make-sync-manifest") {
        // Generate an opencraft-sync.json for a server folder.
        let folders = arg(args, "--folders").unwrap_or_else(|| "mods,config".into());
        let folders: Vec<&str> = folders.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        let name = arg(args, "--name").unwrap_or_else(|| "Server".into());
        let r = core::sync::build_manifest(
            std::path::Path::new(&dir),
            &name,
            &folders,
            &arg(args, "--base-url").unwrap_or_default(),
            &arg(args, "--minecraft").unwrap_or_default(),
            &arg(args, "--server").unwrap_or_default(),
        )
        .and_then(|v| {
            let out = std::path::Path::new(&dir).join("opencraft-sync.json");
            std::fs::write(&out, serde_json::to_vec_pretty(&v)?)?;
            Ok(out)
        });
        return Some(match r {
            Ok(p) => {
                println!("{}", p.display());
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    if let Some(file) = arg(args, "--install-plugin") {
        return Some(match crate::plugins::install_local(std::path::Path::new(&file)) {
            Ok(id) => {
                println!("{id}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    if let Some(id) = arg(args, "--sync") {
        let ok = run(&format!("同步 {id}"), move |task| {
            core::sync::sync_instance(&id, None, Some(task))?;
            Ok(())
        });
        return Some(if ok { 0 } else { 1 });
    }
    if let Some(id) = arg(args, "--launch") {
        if let Some(name) = arg(args, "--offline") {
            match accounts::list().into_iter().find(|a| a.kind == "offline" && a.name == name) {
                Some(a) => accounts::select(&a.id),
                None => match accounts::add_offline(&name) {
                    Ok(a) => accounts::select(&a.id),
                    Err(e) => {
                        eprintln!("{e}");
                        return Some(1);
                    }
                },
            }
        }
        crate::plugins::load_all();
        let server = arg(args, "--server");
        let (tx, rx) = std::sync::mpsc::channel();
        let ok = run(&format!("启动 {id}"), move |task| {
            let gp = launch::launch(&id, launch::Options { server, demo: false }, task)?;
            let _ = tx.send(gp);
            Ok(())
        });
        if !ok {
            return Some(1);
        }
        let gp = rx.recv().ok()?;
        eprintln!("游戏已启动 (pid {})", gp.pid);
        let mut printed = 0;
        loop {
            {
                let log = gp.log.lock().unwrap();
                for (_, l) in log.iter().skip(printed) {
                    println!("{l}");
                }
                printed = log.len();
            }
            if !gp.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        // let the exit watcher finish crash analysis
        std::thread::sleep(Duration::from_millis(500));
        let code = gp.exit.lock().unwrap().unwrap_or(0);
        if let Some(c) = gp.crash.lock().unwrap().as_ref() {
            for r in &c.reasons {
                eprintln!("崩溃分析: {r}");
            }
        }
        let _ = config::get();
        return Some(code);
    }
    None
}

/// Headless OpenCraft network: host a room for a local server, or join one.
fn net(args: &[String]) -> i32 {
    use crate::network;
    config::update(|c| {
        c.network.enabled = true;
        c.network.accepted_terms = c.network.accepted_terms.max(network::TERMS_VERSION);
        if let Some(s) = arg(args, "--net-server") {
            c.network.server = s;
        }
    });
    network::connect();
    let wait_online = || {
        for _ in 0..100 {
            let s = network::state();
            if s.status == "online" {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("无法连接联机服务: {}", network::state().error.unwrap_or_default());
        false
    };
    if !wait_online() {
        return 1;
    }
    let password = arg(args, "--password").unwrap_or_default();
    if let Some(port) = arg(args, "--net-host") {
        let Ok(port) = port.parse::<u16>() else {
            eprintln!("端口无效");
            return 1;
        };
        let name = arg(args, "--room-name").unwrap_or_else(|| "OpenCraft 服务器".into());
        if let Err(e) = network::host_room(&name, port, "", password.is_empty(), &password) {
            eprintln!("{e}");
            return 1;
        }
    } else if let Some(code) = arg(args, "--net-join") {
        if let Err(e) = network::join_room(&code, &password) {
            eprintln!("{e}");
            return 1;
        }
    }
    let mut shown = String::new();
    loop {
        let s = network::state();
        let line = format!(
            "status={} room={} local_port={} link={}",
            s.status,
            s.room.as_ref().and_then(|r| r["code"].as_str()).unwrap_or("-"),
            s.local_port.map(|p| p.to_string()).unwrap_or("-".into()),
            s.link.clone().unwrap_or("-".into())
        );
        if line != shown {
            println!("{line}");
            shown = line;
        }
        if let Some(e) = s.error {
            if s.room.is_none() {
                eprintln!("{e}");
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
