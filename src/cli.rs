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
            "Open Craft Launcher {}\n\n  --list\n  --import-pack <pack.mrpack|pack.zip> [--name N]\n  --export-pack <instance>\n  --install <mc> [--loader fabric|quilt|forge|neoforge] [--loader-version V] [--name N]\n  --launch <instance> [--offline PLAYER] [--server host:port]\n  --sync <instance>\n  --install-plugin <file.ocplugin|folder>\n  --make-sync-manifest <server dir> [--folders mods,config] [--base-url URL] [--minecraft V] [--server host:port] [--name N]\n  --remote-session <instance> --address host:port [--player P] [--net-server URL] [--trust]\n  --net-login (--net-user U --net-pass P [--net-register] | --net-mc [account id]) [--net-server URL]\n  --net-host <mc port> [--room-name N] [--password P] [--net-server URL] [login options]\n  --net-join <room code> [--password P] [--net-server URL] [login options]\n  --check-update [--pre]        check the official releases for a newer version\n  --self-update [--pre]         download the matching verified package (does not run it)\n  --version",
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
    if args.iter().any(|a| a == "--check-update" || a == "--self-update") {
        return Some(self_update(args));
    }
    if let Some(path) = arg(args, "--import-pack") {
        let name = arg(args, "--name").unwrap_or_default();
        let ok = run("导入整合包", move |task| {
            println!("{}", core::packs::install(std::path::Path::new(&path), &name, task)?);
            Ok(())
        });
        return Some(if ok { 0 } else { 1 });
    }
    if let Some(id) = arg(args, "--export-pack") {
        let ok = run("导出整合包", move |task| {
            if !instances::valid_name(&id) {
                return Err("无效的实例名".into());
            }
            let inst = instances::load(&id).ok_or("实例不存在")?;
            println!("{}", core::packs::export(&inst, task)?.0.display());
            Ok(())
        });
        return Some(if ok { 0 } else { 1 });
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
    if let Some(inst) = arg(args, "--remote-session") {
        return Some(remote_session(args, &inst));
    }
    if args.iter().any(|a| a == "--net-login") {
        config::update(|c| {
            if let Some(s) = arg(args, "--net-server") {
                c.network.server = s;
            }
        });
        return Some(match net_login(args) {
            Ok(()) if crate::ocauth::logged_in() => {
                let n = config::get().network;
                println!("已登录：{} ({})", n.user_name, crate::ocauth::kind_label(&n.user_kind));
                0
            }
            Ok(()) => {
                eprintln!("缺少登录参数：--net-user/--net-pass 或 --net-mc");
                1
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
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

/// OC remote service without a game: behave as if `instance` were connected
/// to `--address`, answer commands, print what happens. For server owners
/// testing their plugin, and for our own tests.
fn remote_session(args: &[String], inst: &str) -> i32 {
    use crate::remote;
    if instances::load(inst).is_none() {
        eprintln!("找不到实例 {inst}");
        return 1;
    }
    let Some(address) = arg(args, "--address") else {
        eprintln!("需要 --address host:port");
        return 1;
    };
    config::update(|c| {
        if let Some(s) = arg(args, "--net-server") {
            c.network.server = s;
        }
    });
    if !remote::enabled() {
        eprintln!("请先在 设置 → 远程服务 中开启并同意免责声明");
        return 1;
    }
    let player = arg(args, "--player").or_else(|| accounts::selected().map(|a| a.name)).unwrap_or_else(|| "Player".into());
    let trust = args.iter().any(|a| a == "--trust");
    crate::plugins::load_all();
    remote::start_manual(inst, &address, &player);
    let (mut shown, mut seen) = (String::new(), 0usize);
    loop {
        let s = remote::status();
        let line = format!("state={} server={} allowed={} error={}", s.state, s.server.as_ref().and_then(|v| v["name"].as_str()).unwrap_or("-"), s.allowed, s.error.clone().unwrap_or_default());
        if line != shown {
            println!("{line}");
            shown = line;
        }
        for e in s.history.iter().skip(seen) {
            println!("cmd {} from {} ok={} {}", e.command, e.server, e.ok, e.detail);
        }
        seen = s.history.len();
        if let Some(p) = remote::pending() {
            let allow = if trust {
                true
            } else {
                print!("信任服务器「{}」({})? [y/N] ", p.name, p.address);
                let _ = std::io::Write::flush(&mut std::io::stdout());
                let mut a = String::new();
                let _ = std::io::stdin().read_line(&mut a);
                a.trim().eq_ignore_ascii_case("y")
            };
            remote::decide(allow);
        }
        if s.state == "unregistered" || s.state == "off" {
            return 2;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Sign in from the command line when login options are given.
fn net_login(args: &[String]) -> Result<(), String> {
    if let (Some(u), Some(p)) = (arg(args, "--net-user"), arg(args, "--net-pass")) {
        if args.iter().any(|a| a == "--net-register") {
            crate::ocauth::register(&u, &p)
        } else {
            crate::ocauth::login(&u, &p)
        }
    } else if args.iter().any(|a| a == "--net-mc") {
        let id = match arg(args, "--net-mc").filter(|v| !v.starts_with("--")) {
            Some(id) => id,
            None => core::accounts::selected().map(|a| a.id).ok_or("没有选中的账户")?,
        };
        crate::ocauth::login_minecraft(&id)
    } else {
        Ok(())
    }
}

/// Headless OpenCraft network: host a room for a local server, or join one.
fn net(args: &[String]) -> i32 {
    use crate::network;
    config::update(|c| {
        c.network.enabled = true;
        c.network.accepted_terms = c.network.accepted_terms.max(network::TERMS_VERSION);
        if let Some(s) = arg(args, "--net-server") {
            if s != c.network.server {
                c.network.token.clear();
            }
            c.network.server = s;
        }
    });
    if let Err(e) = net_login(args) {
        eprintln!("登录失败：{e}");
        return 1;
    }
    if !crate::ocauth::logged_in() {
        eprintln!("联机需要登录：加上 --net-user U --net-pass P（或 --net-mc）");
        return 1;
    }
    network::connect();
    let wait_online = || {
        for _ in 0..100 {
            let s = network::state();
            if s.status == "online" {
                return true;
            }
            if !crate::ocauth::logged_in() {
                break;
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

/// `--check-update` / `--self-update`: talk only to the official release feed.
fn self_update(args: &[String]) -> i32 {
    let pre = args.iter().any(|a| a == "--pre");
    let download = args.iter().any(|a| a == "--self-update");
    println!("当前版本：{}", core::selfupdate::current());
    match core::selfupdate::check(pre) {
        Ok(None) => {
            println!("已是最新版本。");
            0
        }
        Ok(Some(rel)) => {
            println!("发现新版本：{}{}", rel.version, if rel.prerelease { "（预发布）" } else { "" });
            println!("发布页：{}", rel.html_url);
            match &rel.asset {
                Some(a) => println!("适用安装包：{}（{:.1} MB）", a.name, a.size as f64 / 1048576.0),
                None => println!("（没有适用于当前平台的安装包，请到发布页手动下载）"),
            }
            if !download {
                println!("加 --self-update 可下载、校验并原地更新。");
                return 0;
            }
            match core::selfupdate::prepare(&rel, None).and_then(|p| core::selfupdate::apply(&p, false).map(|_| p)) {
                Ok(p) => {
                    println!("已下载并校验 {}，本命令退出后会替换 {}。", rel.version, p.target.display());
                    0
                }
                Err(e) => {
                    eprintln!("更新失败：{e}");
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("检查更新失败：{e}");
            1
        }
    }
}
