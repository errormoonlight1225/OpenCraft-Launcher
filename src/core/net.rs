//! HTTP helpers: JSON, verified downloads, parallel downloads and mirrors.

use super::{config, Result, Task};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use ureq::Agent;

pub const UA: &str = concat!("OpenCraftLauncher/", env!("CARGO_PKG_VERSION"));

/// Use ring as the process-wide TLS crypto provider (no aws-lc / cmake needed).
#[allow(deprecated)]
pub fn init_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[allow(deprecated)]
fn build_agent() -> Agent {
    init_tls();
    let mut tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()));
    // Extra trust anchors (corporate proxies etc.) via SSL_CERT_FILE.
    if let Ok(f) = std::env::var("SSL_CERT_FILE") {
        if let Ok(bytes) = std::fs::read(&f) {
            let certs: Vec<_> = ureq::tls::parse_pem(&bytes)
                .filter_map(|i| match i {
                    Ok(ureq::tls::PemItem::Certificate(c)) => Some(c),
                    _ => None,
                })
                .collect();
            if !certs.is_empty() {
                tls = tls.root_certs(ureq::tls::RootCerts::new_with_certs(&certs));
            }
        }
    }
    Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(UA)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .max_redirects(10)
        .tls_config(tls.build())
        .build()
        .into()
}

pub fn agent() -> &'static Agent {
    static A: OnceLock<Agent> = OnceLock::new();
    A.get_or_init(build_agent)
}

/// BMCLAPI rewrites (mirror for users in mainland China).
const BMCL: &str = "https://bmclapi2.bangbang93.com";
fn mirror_of(url: &str) -> Option<String> {
    let rules: [(&str, String); 10] = [
        ("https://piston-meta.mojang.com", BMCL.into()),
        ("https://launchermeta.mojang.com", BMCL.into()),
        ("https://launcher.mojang.com", BMCL.into()),
        ("https://piston-data.mojang.com", BMCL.into()),
        ("https://resources.download.minecraft.net", format!("{BMCL}/assets")),
        ("https://libraries.minecraft.net", format!("{BMCL}/maven")),
        ("https://maven.minecraftforge.net", format!("{BMCL}/maven")),
        ("https://maven.neoforged.net/releases", format!("{BMCL}/maven")),
        ("https://meta.fabricmc.net", format!("{BMCL}/fabric-meta")),
        ("https://maven.fabricmc.net", format!("{BMCL}/maven")),
    ];
    for (from, to) in rules.iter() {
        if let Some(rest) = url.strip_prefix(from) {
            return Some(format!("{to}{rest}"));
        }
    }
    None
}

/// URLs to try for a resource, in order, according to the mirror setting.
pub fn candidates(url: &str) -> Vec<String> {
    let m = mirror_of(url);
    match (config::get().mirror.as_str(), m) {
        ("bmclapi", Some(m)) => vec![m, url.to_string()],
        ("auto", Some(m)) => vec![url.to_string(), m],
        _ => vec![url.to_string()],
    }
}

pub fn get_raw(url: &str, headers: &[(&str, &str)]) -> Result<(u16, Vec<u8>)> {
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut res = req.call()?;
    let status = res.status().as_u16();
    let body = res.body_mut().with_config().limit(256 * 1024 * 1024).read_to_vec()?;
    Ok((status, body))
}

pub fn get_text(url: &str) -> Result<String> {
    let mut last = None;
    for u in candidates(url) {
        match get_raw(&u, &[]) {
            Ok((200, b)) => return Ok(String::from_utf8_lossy(&b).into_owned()),
            Ok((s, _)) => last = Some(format!("HTTP {s}: {u}")),
            Err(e) => last = Some(format!("{e}: {u}")),
        }
    }
    Err(last.unwrap_or_default().into())
}

pub fn get_json(url: &str) -> Result<Value> {
    Ok(serde_json::from_str(&get_text(url)?)?)
}

pub fn get_json_with(url: &str, headers: &[(&str, &str)]) -> Result<(u16, Value)> {
    let (s, b) = get_raw(url, headers)?;
    Ok((s, serde_json::from_slice(&b).unwrap_or(Value::Null)))
}

pub fn post_json(url: &str, body: &Value, headers: &[(&str, &str)]) -> Result<(u16, Value)> {
    let mut req = agent().post(url).header("Accept", "application/json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut res = req.send_json(body)?;
    let s = res.status().as_u16();
    let b = res.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec()?;
    Ok((s, serde_json::from_slice(&b).unwrap_or(Value::Null)))
}

pub fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(u16, Value)> {
    let mut res = agent().post(url).header("Accept", "application/json").send_form(form.iter().copied())?;
    let s = res.status().as_u16();
    let b = res.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec()?;
    Ok((s, serde_json::from_slice(&b).unwrap_or(Value::Null)))
}

pub fn sha1_file(p: &Path) -> Option<String> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex::encode(h.finalize()))
}

pub fn sha256_bytes(b: &[u8]) -> String {
    use sha2::Sha256;
    hex::encode(Sha256::digest(b))
}

#[derive(Clone, Debug)]
pub struct Download {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

impl Download {
    pub fn new(url: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self { url: url.into(), path: path.into(), sha1: None, size: None }
    }
    /// File already present and matching.
    pub fn satisfied(&self) -> bool {
        let Ok(m) = std::fs::metadata(&self.path) else { return false };
        if let Some(s) = self.size {
            if s > 0 && m.len() != s {
                return false;
            }
        }
        match &self.sha1 {
            Some(h) if !h.is_empty() => sha1_file(&self.path).map(|x| x.eq_ignore_ascii_case(h)).unwrap_or(false),
            _ => m.len() > 0,
        }
    }
}

fn fetch_to(url: &str, path: &Path, task: Option<&Task>, bytes: Option<&AtomicUsize>) -> Result<()> {
    let mut res = agent().get(url).call()?;
    let status = res.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status}: {url}").into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!("{}.part", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let mut out = std::fs::File::create(&part)?;
    let mut reader = res.body_mut().as_reader();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        if let Some(t) = task {
            if t.cancelled() {
                drop(out);
                let _ = std::fs::remove_file(&part);
                return Err("已取消".into());
            }
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        if let Some(b) = bytes {
            b.fetch_add(n, Ordering::Relaxed);
        }
    }
    out.flush()?;
    drop(out);
    std::fs::rename(&part, path)?;
    Ok(())
}

/// Download one file (mirrors, retries, sha1 verification).
pub fn download(d: &Download, task: Option<&Task>) -> Result<()> {
    download_counted(d, task, None)
}

fn download_counted(d: &Download, task: Option<&Task>, bytes: Option<&AtomicUsize>) -> Result<()> {
    if d.satisfied() {
        return Ok(());
    }
    let mut last = String::new();
    for attempt in 0..3 {
        for u in candidates(&d.url) {
            match fetch_to(&u, &d.path, task, bytes) {
                Ok(()) => {
                    if let Some(h) = d.sha1.as_ref().filter(|h| !h.is_empty()) {
                        let got = sha1_file(&d.path).unwrap_or_default();
                        if !got.eq_ignore_ascii_case(h) {
                            let _ = std::fs::remove_file(&d.path);
                            last = format!("校验失败 {}", d.path.display());
                            continue;
                        }
                    }
                    return Ok(());
                }
                Err(e) => {
                    if e.0 == "已取消" {
                        return Err(e);
                    }
                    last = e.0;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(400 * (attempt + 1)));
    }
    Err(last.into())
}

/// Download many files in parallel, updating `task` progress.
pub fn download_all(items: Vec<Download>, task: Option<&Task>) -> Result<()> {
    let todo: Vec<Download> = items.into_iter().filter(|d| !d.satisfied()).collect();
    let total = todo.len();
    if total == 0 {
        return Ok(());
    }
    let threads = config::get().concurrency.clamp(1, 64).min(total);
    let queue = Arc::new(Mutex::new(todo));
    let done = AtomicUsize::new(0);
    let bytes = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(vec![]);
    let started = std::time::Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            let queue = queue.clone();
            let (done, errors, bytes) = (&done, &errors, &bytes);
            s.spawn(move || loop {
                if task.map(|t| t.cancelled()).unwrap_or(false) {
                    break;
                }
                let Some(d) = queue.lock().unwrap().pop() else { break };
                if let Err(e) = download_counted(&d, task, Some(bytes)) {
                    errors.lock().unwrap().push(e.0);
                }
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                if let Some(t) = task {
                    t.set(n, total);
                    let secs = started.elapsed().as_secs_f64().max(0.1);
                    let speed = bytes.load(Ordering::Relaxed) as f64 / secs / 1048576.0;
                    t.detail(format!("{n} / {total} · {speed:.1} MB/s"));
                }
                super::request_repaint();
            });
        }
    });
    if let Some(t) = task {
        t.check()?;
    }
    let errs = errors.into_inner().unwrap();
    if !errs.is_empty() {
        return Err(format!("{} 个文件下载失败：{}", errs.len(), errs[0]).into());
    }
    Ok(())
}

pub fn url_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
