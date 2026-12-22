//! Local IPC with the unmodified Terracotta standalone application.
//! Do not pass the launcher's account, access token or proxy to its control API.
use super::{net, paths, Error, Result};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const RELEASE: &str = "https://github.com/burningtnt/Terracotta/releases/tag/v0.4.2";
pub const VERSION: &str = "0.4.2";

// SHA-256 of the official release archives, pinned independently of the download.
fn package(os: &str, arch: &str) -> Option<(&'static str, &'static str)> {
    Some(match (os, arch) {
        ("linux", "x86_64") => ("linux-x86_64", "675c4fd6c74d49ed8165151ba2be5b6582e0af20fb6d912074543c2484b1e10a"),
        ("linux", "aarch64") => ("linux-arm64", "845285ff264ac5fbc16db1a1605ad190e7fa64196516068cc309de5a1d2bf66d"),
        ("windows", "x86_64") => ("windows-x86_64", "07ebe139e3ca5f74576e58b1a96efe59abdfbe148d3f1a49bfdca8b6f70745f0"),
        ("windows", "aarch64") => ("windows-arm64", "acfab0a87a02dedc6dab7c05303186c8907f56f815548b693fb3324358da7d14"),
        _ => return None,
    })
}

pub fn auto_install() -> bool {
    package(std::env::consts::OS, std::env::consts::ARCH).is_some()
}

fn root() -> PathBuf {
    paths::data().join("terracotta")
}

fn runtime() -> Result<PathBuf> {
    if cfg!(target_os = "macos") {
        // The upstream macOS installer manages a per-user LaunchAgent.
        dirs::home_dir().ok_or_else(|| Error("Home directory unavailable".into()))
    } else if auto_install() {
        Ok(root().join("runtime"))
    } else {
        Ok(std::env::temp_dir())
    }
}

fn install(dir: &Path) -> Result<PathBuf> {
    let (target, hash) = package(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or("请先安装并启动官方陶瓦联机 / Start the official Terracotta app first")?;
    fs::create_dir_all(dir)?;
    let stem = format!("terracotta-{VERSION}-{target}");
    let archive = format!("{stem}-pkg.tar.gz");
    let path = dir.join(&archive);
    let data = match fs::read(&path) {
        Ok(bytes) if net::sha256_bytes(&bytes) == hash => bytes,
        _ => {
            let url = format!("https://github.com/burningtnt/Terracotta/releases/download/v{VERSION}/{archive}");
            let mut res = net::agent()
                .get(&url)
                .config()
                .timeout_global(Some(Duration::from_secs(90)))
                .build()
                .call()?;
            if !res.status().is_success() {
                return Err(format!("Terracotta download: HTTP {}", res.status()).into());
            }
            let bytes = res.body_mut().with_config().limit(24 << 20).read_to_vec()?;
            if net::sha256_bytes(&bytes) != hash {
                return Err("陶瓦下载校验失败 / SHA-256 mismatch".into());
            }
            fs::write(&path, &bytes)?;
            bytes
        }
    };
    // Recreate only allowlisted files from the verified bytes. Never execute a
    // previously extracted (potentially replaced) binary from this directory.
    let exe = format!("{stem}{}", std::env::consts::EXE_SUFFIX);
    let mut files = vec![exe.as_str()];
    if cfg!(windows) {
        files.push("VCRUNTIME140.DLL");
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(&data[..]));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry.path()?.into_owned();
        let Some(i) = files.iter().position(|s| name == Path::new(s)) else {
            continue;
        };
        let out = dir.join(files.remove(i));
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        if fs::read(&out).ok().as_ref() != Some(&bytes) {
            let tmp = dir.join(format!(".tmp-{}", rand::random::<u64>()));
            let mut f = fs::File::create_new(&tmp)?;
            std::io::Write::write_all(&mut f, &bytes)?;
            drop(f);
            fs::rename(tmp, &out)?;
        }
    }
    if !files.is_empty() {
        return Err("Incomplete Terracotta package".into());
    }
    let exe = dir.join(exe);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
    }
    Ok(exe.canonicalize()?)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Room {
    Idle,
    Scanning,
    Hosting,
    Host(String),
    Connecting,
    Guest(String),
    Failed(u64),
}

fn state(v: &Value) -> Result<Room> {
    Ok(match v["state"].as_str() {
        Some("waiting") => Room::Idle,
        Some("host-scanning") => Room::Scanning,
        Some("host-starting") => Room::Hosting,
        Some("host-ok") => Room::Host(invitation(v["room"].as_str().unwrap_or_default())?),
        Some("guest-starting" | "guest-connecting") => Room::Connecting,
        Some("guest-ok") => {
            let addr = v["url"].as_str().unwrap_or_default();
            if addr != "127.0.0.1"
                && !addr
                    .strip_prefix("127.0.0.1:")
                    .and_then(|p| p.parse::<u16>().ok())
                    .is_some_and(|p| p > 0)
            {
                return Err("Invalid local Minecraft address".into());
            }
            Room::Guest(addr.into())
        }
        Some("exception") => Room::Failed(v["type"].as_u64().unwrap_or(99)),
        _ => return Err("无法识别陶瓦状态 / Unknown Terracotta state".into()),
    })
}

pub fn invitation(text: &str) -> Result<String> {
    // Pass only the code, never the surrounding chat or arbitrary query parameters.
    regex::Regex::new(r"U/[A-Z0-9]{4}(?:-[A-Z0-9]{4}){3}")?
        .find(&text.to_ascii_uppercase())
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| Error("需要 U/XXXX-XXXX-XXXX-XXXX 邀请码 / Expected a U/ invite code".into()))
}

#[derive(Clone)]
pub struct Session {
    port: u16,
    client: ureq::Agent,
    pub room: Room,
}

pub enum Action {
    Poll,
    Host,
    Join(String),
    Leave,
}

impl Session {
    fn get(&self, path: &str) -> Result<Vec<u8>> {
        let mut res = self
            .client
            .get(format!("http://127.0.0.1:{}{path}", self.port))
            .call()
            .map_err(|_| Error("无法连接本机陶瓦服务 / Terracotta unavailable".into()))?;
        match res.status().as_u16() {
            200 => Ok(res.body_mut().with_config().limit(1024 * 1024).read_to_vec()?),
            400 => Err("邀请码无效或已在房间内 / Invalid code or room already active".into()),
            status => Err(format!("Terracotta HTTP {status}").into()),
        }
    }

    fn verify(&self) -> Result<()> {
        let meta: Value = serde_json::from_slice(&self.get("/meta")?)?;
        if meta["version"] != VERSION || !meta["easytier_version"].is_string() {
            return Err(format!("需要 Terracotta {VERSION} / Version mismatch").into());
        }
        Ok(())
    }

    fn attach(port: u16) -> Result<Self> {
        let session = Self {
            port,
            room: Room::Idle,
            client: ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(2)))
                .build()
                .into(),
        };
        session.verify()?;
        session.run(Action::Poll)
    }

    pub fn run(mut self, action: Action) -> Result<Self> {
        if !matches!(action, Action::Poll) {
            self.verify()?;
            let path = match action {
                Action::Host => "/state/scanning".into(),
                Action::Join(code) => format!("/state/guesting?room={}", net::url_encode(&invitation(&code)?)),
                Action::Leave => "/state/ide".into(),
                Action::Poll => unreachable!(),
            };
            self.get(&path)?;
        }
        self.room = state(&serde_json::from_slice(&self.get("/state")?)?)?;
        Ok(self)
    }
}

// The two-byte port survives a crash. An unrelated Terracotta process could
// later claim that port. Match the 0.4.2 lock protocol before attaching.
fn live_port(path: &Path) -> Result<u16> {
    if !path.symlink_metadata()?.is_file() {
        return Err("Invalid Terracotta lock".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // The ready Windows service holds the file open with shared access.
        match fs::OpenOptions::new().read(true).share_mode(0).open(path) {
            Ok(_) => return Err("Stale Terracotta lock".into()),
            Err(e) if e.raw_os_error() == Some(32) => (), // ERROR_SHARING_VIOLATION
            Err(e) => return Err(e.into()),
        }
    }
    let mut file = fs::File::open(path)?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: file owns a valid descriptor throughout this nonblocking call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Err("Stale Terracotta lock".into());
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::WouldBlock {
            return Err(error.into());
        }
    }
    let mut bytes = [0; 2];
    file.read_exact(&mut bytes)?;
    Ok(u16::from_be_bytes(bytes))
}

fn discover(runtime: &Path) -> Result<Session> {
    let port = live_port(&runtime.join("terracotta/terracotta.lock"))?;
    Session::attach(port)
}

// A controller lives for one launch attempt. Cancellation and creation share a
// lock so that a slow download cannot start an orphan after the user cancels.
#[derive(Default)]
struct Process {
    cancelled: bool,
    child: Option<Child>,
}

#[derive(Default, Clone)]
pub struct Service(Arc<Mutex<Process>>);

// Probe only the per-launcher runtime, never a system service. This also
// makes a standalone process left by an earlier build visible in the panel.
pub fn existing_private() -> Option<Session> {
    if !auto_install() {
        return None;
    }
    discover(&runtime().ok()?).ok()
}

impl Service {
    fn spawn(&self, cmd: &mut Command) -> Result<()> {
        let mut p = self.0.lock().unwrap();
        if p.cancelled || p.child.is_some() {
            return Err("启动已取消或陶瓦已启动 / Cancelled or already started".into());
        }
        p.child = Some(cmd.spawn()?);
        Ok(())
    }

    pub fn owned(&self) -> bool {
        let mut p = self.0.lock().unwrap();
        if let Some(child) = &mut p.child {
            if matches!(child.try_wait(), Ok(Some(_))) {
                p.child = None;
            }
        }
        p.child.is_some()
    }

    pub fn start(&self) -> Result<Session> {
        let runtime = runtime()?;
        if let Ok(s) = discover(&runtime) {
            return Ok(s);
        }
        let exe = install(&root().join(VERSION))?;
        fs::create_dir_all(&runtime)?;
        let runtime = runtime.canonicalize()?;
        // Another launcher may have finished starting during the download.
        if let Ok(s) = discover(&runtime) {
            return Ok(s);
        }
        self.spawn(&mut standalone(&exe, &runtime))?;
        let result = self.wait_for_service(&runtime);
        if result.is_err() {
            self.terminate_owned()?;
        }
        result
    }

    fn wait_for_service(&self, runtime: &Path) -> Result<Session> {
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(150));
            if !self.owned() {
                return Err("陶瓦已退出 / Terracotta exited".into());
            }
            if let Ok(session) = discover(runtime) {
                return Ok(session);
            }
        }
        Err("陶瓦启动超时，请检查本机权限 / Terracotta startup timed out".into())
    }

    // Never terminate by process name or by a PID obtained from a lock file.
    pub fn terminate_owned(&self) -> Result<()> {
        let mut p = self.0.lock().unwrap();
        p.cancelled = true;
        if let Some(child) = &mut p.child {
            if child.try_wait()?.is_none() {
                if let Err(e) = child.kill() {
                    if child.try_wait()?.is_none() {
                        return Err(e.into());
                    }
                }
                child.wait()?;
            }
            p.child = None;
        }
        Ok(())
    }

    pub fn stop(&self, session: Option<Session>) -> Result<()> {
        if let Some(s) = session {
            // Older OpenCraft builds left the standalone service running.
            // Only request shutdown on the verified, app-private endpoint.
            if !auto_install() {
                return Err("外部陶瓦由系统管理 / External Terracotta service".into());
            }
            let result = s.shutdown_private(&runtime()?);
            if !self.owned() {
                return result;
            }
        }
        self.terminate_owned()
    }
}

impl Session {
    fn shutdown_private(&self, runtime: &Path) -> Result<()> {
        let active = discover(runtime)?;
        if active.port != self.port {
            return Err("陶瓦服务已更换，请重新连接 / Service changed, reconnect first".into());
        }
        if active.room != Room::Idle {
            active.run(Action::Leave)?;
        }
        // v0.4.2 exits before sending the HTTP response. Confirm closure
        // independently instead of interpreting a dropped request as success.
        let _ = self.get("/panic?peaceful=true");
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        for _ in 0..16 {
            if matches!(std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(100)), Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused)
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Err("未能确认陶瓦已停止，请重试 / Could not confirm shutdown".into())
    }
}

fn standalone(exe: &Path, runtime: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().unwrap())
        .env_remove(super::curseforge::KEY_ENV)
        .env("TMPDIR", &runtime)
        .env("TEMP", &runtime)
        .env("TMP", &runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    // Opt-in smoke test. Supply the official archive, which install() verifies.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires OCL_TERRACOTTA_TEST_ARCHIVE and starts the official Linux app"]
    fn official_linux_ipc() {
        let archive = std::env::var_os("OCL_TERRACOTTA_TEST_ARCHIVE").unwrap();
        let dir = std::env::temp_dir().join(format!("ocl-terra-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        fs::copy(archive, dir.join(format!("terracotta-{VERSION}-linux-x86_64-pkg.tar.gz"))).unwrap();
        let exe = install(&dir).unwrap();
        for _ in 0..2 {
            let service = Service::default();
            service
                .spawn(
                    standalone(&exe, &dir)
                        .env_clear()
                        .env("HOME", &dir)
                        .env("TMPDIR", &dir)
                        .env("PATH", "/nonexistent")
                        .env("BROWSER", "/bin/true"),
                )
                .unwrap();
            let result = service.wait_for_service(&dir).and_then(|s| s.run(Action::Leave)).and_then(|s| {
                assert_eq!(s.room, Room::Idle);
                s.shutdown_private(&dir)
            });
            let closed = !service.owned();
            service.terminate_owned().unwrap();
            result.unwrap();
            assert!(closed);
            assert!(discover(&dir).is_err());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_and_owned_child_cleanup_are_idempotent() {
        let service = Service::default();
        let worker = service.clone();
        service.terminate_owned().unwrap();
        assert!(worker.spawn(Command::new("sleep").arg("5")).is_err());
        let service = Service::default();
        service.spawn(Command::new("sleep").arg("5")).unwrap();
        assert!(service.owned());
        service.stop(None).unwrap();
        service.terminate_owned().unwrap();
        assert!(!service.owned());
    }

    #[test]
    fn stale_port_is_not_a_running_service() {
        let dir = std::env::temp_dir().join(format!("ocl-terra-lock-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let lock = dir.join("terracotta.lock");
        fs::write(&lock, 25565_u16.to_be_bytes()).unwrap();
        assert!(live_port(&lock).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parse_only_invite() {
        assert_eq!(
            invitation("一起玩 u/abcd-0000-1111-2345&player=x").unwrap(),
            "U/ABCD-0000-1111-2345"
        );
        for invalid in ["", "P/ABCD-0000-1111-2345", "U/1234", "http://localhost:9999"] {
            assert!(invitation(invalid).is_err());
        }
    }

    #[test]
    fn only_local_game_addresses() {
        for url in ["127.0.0.1", "127.0.0.1:23456"] {
            assert_eq!(state(&json!({"state":"guest-ok","url":url})).unwrap(), Room::Guest(url.into()));
        }
        for url in [
            "127.0.0.1:0",
            "127.0.0.1:65536",
            "localhost:80",
            "127.0.0.1.example.org:80",
            "https://bad/",
        ] {
            assert!(state(&json!({"state":"guest-ok","url":url})).is_err());
        }
        assert!(state(&json!({"state":"host-ok"})).is_err());
        assert_eq!(state(&json!({"state":"exception","type":4})).unwrap(), Room::Failed(4));
    }

    #[test]
    fn host_leave_join_over_local_http() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let meta = r#"{"version":"0.4.2","easytier_version":"test"}"#;
            let idle = r#"{"state":"waiting"}"#;
            for (expected, body) in [
                ("/meta", meta),
                ("/state", idle),
                ("/meta", meta),
                ("/state/scanning", ""),
                ("/state", r#"{"state":"host-scanning"}"#),
                ("/state", r#"{"state":"host-ok","room":"U/0000-0000-0000-0000"}"#),
                ("/meta", meta),
                ("/state/ide", ""),
                ("/state", idle),
                ("/meta", meta),
                ("/state/guesting?room=U%2F0000-0000-0000-0000", ""),
                ("/state", r#"{"state":"guest-connecting"}"#),
                ("/state", r#"{"state":"guest-ok","url":"127.0.0.1:38888"}"#),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines();
                assert_eq!(lines.next().unwrap().unwrap(), format!("GET {expected} HTTP/1.1"));
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let session = Session::attach(port).unwrap();
        assert_eq!(session.room, Room::Idle);
        let session = session.run(Action::Host).unwrap();
        assert_eq!(session.room, Room::Scanning);
        let session = session.run(Action::Poll).unwrap();
        let Room::Host(code) = session.room.clone() else { panic!() };
        let session = session.run(Action::Leave).unwrap();
        assert_eq!(session.room, Room::Idle);
        let session = session.run(Action::Join(code)).unwrap();
        assert_eq!(session.room, Room::Connecting);
        assert_eq!(session.run(Action::Poll).unwrap().room, Room::Guest("127.0.0.1:38888".into()));
        server.join().unwrap();
    }
}
