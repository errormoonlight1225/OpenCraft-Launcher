//! HTTP helpers: JSON, verified downloads, parallel downloads and mirrors.

use super::{config, Result, Task};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use ureq::Agent;

pub const UA: &str = concat!("OpenCraftLauncher/", ocl_version!());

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

/// Files at least this large are downloaded in parallel HTTP Range segments.
pub const SEGMENT_MIN: u64 = 4 << 20;

fn part_path(path: &Path) -> PathBuf {
    path.with_extension(format!("{}.part", path.extension().and_then(|e| e.to_str()).unwrap_or("")))
}

/// Progress of one file, reported to the task when it is a single download
/// (in batch downloads the batch reports files done instead).
struct Progress<'a> {
    task: Option<&'a Task>,
    batch: Option<&'a AtomicUsize>,
    done: AtomicU64,
    total: u64,
    started: std::time::Instant,
    last: Mutex<std::time::Instant>,
}

impl<'a> Progress<'a> {
    fn new(task: Option<&'a Task>, batch: Option<&'a AtomicUsize>, total: u64) -> Self {
        let now = std::time::Instant::now();
        Self { task, batch, done: AtomicU64::new(0), total, started: now, last: Mutex::new(now) }
    }
    fn add(&self, n: usize) {
        let done = self.done.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
        if let Some(b) = self.batch {
            b.fetch_add(n, Ordering::Relaxed);
            return;
        }
        let Some(t) = self.task else { return };
        let mut last = self.last.lock().unwrap();
        if last.elapsed() < Duration::from_millis(150) {
            return;
        }
        *last = std::time::Instant::now();
        let speed = done as f64 / self.started.elapsed().as_secs_f64().max(0.1) / 1048576.0;
        if self.total > 0 {
            t.progress(Some(done as f32 / self.total as f32));
            t.detail(format!("{:.1} / {:.1} MB · {speed:.1} MB/s", done as f64 / 1048576.0, self.total as f64 / 1048576.0));
        } else {
            t.detail(format!("{:.1} MB · {speed:.1} MB/s", done as f64 / 1048576.0));
        }
        super::request_repaint();
    }
    fn cancelled(&self) -> bool {
        self.task.map(|t| t.cancelled()).unwrap_or(false)
    }
}

/// Copy a response body into `out`, counting progress.
fn pump(reader: &mut impl Read, out: &mut impl Write, prog: &Progress, limit: Option<u64>) -> Result<u64> {
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    loop {
        if prog.cancelled() {
            return Err("已取消".into());
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let n = match limit {
            Some(l) if got + n as u64 > l => (l - got) as usize,
            _ => n,
        };
        out.write_all(&buf[..n])?;
        got += n as u64;
        prog.add(n);
        if limit.is_some_and(|l| got >= l) {
            break;
        }
    }
    Ok(got)
}

/// Download `total` bytes of `url` with `threads` parallel Range requests into
/// `part`. Err("NO_RANGE") when the server ignores Range (caller falls back).
fn fetch_segmented(url: &str, part: &Path, total: u64, threads: usize, prog: &Progress) -> Result<()> {
    let n = (threads as u64).min(total.div_ceil(1 << 20)).max(1);
    let chunk = total.div_ceil(n);
    std::fs::File::create(part)?.set_len(total)?;
    let ranges: Vec<(u64, u64)> = (0..n).map(|i| (i * chunk, ((i + 1) * chunk).min(total) - 1)).filter(|(a, b)| a <= b).collect();
    let errors: Mutex<Vec<String>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for &(start, end) in &ranges {
            let errors = &errors;
            s.spawn(move || {
                let mut pos = start;
                let mut last = String::new();
                for attempt in 0..4 {
                    if prog.cancelled() {
                        last = "已取消".into();
                        break;
                    }
                    let r = (|| -> Result<()> {
                        let mut res = agent().get(url).header("Range", &format!("bytes={pos}-{end}")).call()?;
                        match res.status().as_u16() {
                            206 => {}
                            200 => return Err("NO_RANGE".into()),
                            c => return Err(format!("HTTP {c}: {url}").into()),
                        }
                        let mut f = std::fs::OpenOptions::new().write(true).open(part)?;
                        use std::io::Seek;
                        f.seek(std::io::SeekFrom::Start(pos))?;
                        let mut w = std::io::BufWriter::with_capacity(1 << 18, f);
                        // Track the position so a retry resumes where this one stopped.
                        struct Counting<'a, W: Write>(&'a mut W, &'a mut u64);
                        impl<W: Write> Write for Counting<'_, W> {
                            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                                let n = self.0.write(b)?;
                                *self.1 += n as u64;
                                Ok(n)
                            }
                            fn flush(&mut self) -> std::io::Result<()> {
                                self.0.flush()
                            }
                        }
                        let want = end + 1 - pos;
                        let mut cw = Counting(&mut w, &mut pos);
                        let got = pump(&mut res.body_mut().as_reader(), &mut cw, prog, Some(want))?;
                        w.flush()?;
                        if got < want {
                            return Err(format!("连接中断（{got}/{want} 字节）").into());
                        }
                        Ok(())
                    })();
                    match r {
                        Ok(()) => return,
                        Err(e) if e.0 == "NO_RANGE" || e.0 == "已取消" => {
                            last = e.0;
                            break;
                        }
                        Err(e) => {
                            last = e.0;
                            std::thread::sleep(Duration::from_millis(300 * (attempt + 1)));
                        }
                    }
                }
                errors.lock().unwrap().push(last);
            });
        }
    });
    let errs = errors.into_inner().unwrap();
    if let Some(e) = errs.iter().find(|e| *e == "已取消" || *e == "NO_RANGE").or(errs.first()) {
        return Err(e.clone().into());
    }
    Ok(())
}

fn fetch_to(url: &str, path: &Path, size_hint: Option<u64>, task: Option<&Task>, bytes: Option<&AtomicUsize>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = part_path(path);
    let threads = config::get().download_threads.clamp(1, 32);
    let finish = |part: &Path| -> Result<()> {
        std::fs::rename(part, path)?;
        Ok(())
    };
    // Known to be large (version json / Modrinth / GitHub give sizes): segment right away.
    if let Some(total) = size_hint.filter(|s| *s >= SEGMENT_MIN && threads > 1) {
        let prog = Progress::new(task, bytes, total);
        match fetch_segmented(url, &part, total, threads, &prog) {
            Ok(()) => return finish(&part),
            Err(e) if e.0 == "NO_RANGE" => {
                // Undo the bytes counted by the aborted attempt.
                if let Some(b) = bytes {
                    b.fetch_sub(prog.done.load(Ordering::Relaxed) as usize, Ordering::Relaxed);
                }
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        }
    }
    let mut res = agent().get(url).call()?;
    let status = res.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status}: {url}").into());
    }
    let len = res.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    let ranges = res.headers().get("accept-ranges").and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("bytes"));
    // Large file on a server that supports Range: switch to segments.
    if let Some(total) = len.filter(|l| *l >= SEGMENT_MIN && ranges && threads > 1 && size_hint.is_none()) {
        drop(res);
        let prog = Progress::new(task, bytes, total);
        match fetch_segmented(url, &part, total, threads, &prog) {
            Ok(()) => return finish(&part),
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                if e.0 != "NO_RANGE" {
                    return Err(e);
                }
                if let Some(b) = bytes {
                    b.fetch_sub(prog.done.load(Ordering::Relaxed) as usize, Ordering::Relaxed);
                }
                res = agent().get(url).call()?;
            }
        }
    }
    let prog = Progress::new(task, bytes, len.unwrap_or(0));
    let mut out = std::io::BufWriter::with_capacity(1 << 18, std::fs::File::create(&part)?);
    let r = pump(&mut res.body_mut().as_reader(), &mut out, &prog, None);
    if let Err(e) = r {
        drop(out);
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    out.flush()?;
    drop(out);
    if let Some(l) = len {
        let got = std::fs::metadata(&part)?.len();
        if got != l {
            let _ = std::fs::remove_file(&part);
            return Err(format!("下载不完整（{got}/{l} 字节）").into());
        }
    }
    finish(&part)
}

/// GitHub release assets redirect to a CDN. Start with one ordinary GET so
/// opening multiple connections and waiting on the slowest range cannot stall
/// small launcher updates. Keep the prefix across retries within this task.
/// The caller verifies the complete file against the release's SHA-256.
pub(super) fn download_update(url: &str, path: &Path, size: u64, task: Option<&Task>) -> Result<()> {
    let part = part_path(path);
    let result = (|| {
        let mut out = std::io::BufWriter::with_capacity(1 << 18, std::fs::File::create(&part)?);
        let mut prog = Progress::new(task, None, size);
        let mut offset = 0;
        for attempt in 0..3 {
            if let Some(t) = task {
                t.check()?;
                if attempt > 0 {
                    t.detail(format!("连接中断，正在重试 {attempt}/2"));
                }
            }
            let transfer = (|| -> Result<()> {
                let mut req = agent().get(url).header("Accept-Encoding", "identity");
                if offset > 0 {
                    req = req.header("Range", &format!("bytes={offset}-{}", size - 1));
                }
                let mut res = req.config()
                    .timeout_connect(Some(Duration::from_secs(8)))
                    .timeout_recv_response(Some(Duration::from_secs(12)))
                    .timeout_per_read(Some(Duration::from_secs(8)))
                    .build().call()?;
                match res.status().as_u16() {
                    200 => {
                        if offset > 0 {
                            use std::io::Seek;
                            out.rewind()?;
                            out.get_ref().set_len(0)?;
                            offset = 0;
                            prog = Progress::new(task, None, size);
                        }
                    }
                    206 if offset > 0 => {
                        let want = format!("bytes {offset}-{}/{size}", size - 1);
                        if res.headers().get("content-range").and_then(|v| v.to_str().ok()) != Some(want.as_str()) {
                            return Err("服务器返回的续传范围不正确".into());
                        }
                    }
                    code => return Err(format!("GitHub 下载失败 HTTP {code}").into()),
                }
                let got = pump(&mut res.body_mut().as_reader(), &mut out, &prog, (size > 0).then_some(size - offset))?;
                if size > 0 && got + offset != size {
                    return Err("更新下载中断".into());
                }
                Ok(())
            })();
            out.flush()?;
            if let Some(t) = task { t.check()?; }
            match transfer {
                Ok(()) => {
                    drop(out);
                    std::fs::rename(&part, path)?;
                    return Ok(());
                }
                Err(e) if attempt == 2 => return Err(e),
                Err(_) => {
                    offset = out.get_ref().metadata()?.len();
                    if size == 0 || offset >= size {
                        use std::io::Seek;
                        out.rewind()?;
                        out.get_ref().set_len(0)?;
                        offset = 0;
                        prog = Progress::new(task, None, size);
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
        unreachable!()
    })();
    if result.is_err() { let _ = std::fs::remove_file(&part); }
    result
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
            match fetch_to(&u, &d.path, d.size.filter(|s| *s > 0), task, bytes) {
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

#[cfg(test)]
mod segment_tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    /// Tiny HTTP/1.1 server: serves `data`, honours Range when `ranges`.
    fn serve(data: Arc<Vec<u8>>, ranges: bool) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.bin", l.local_addr().unwrap());
        let (reqs, ranged) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (r2, g2) = (reqs.clone(), ranged.clone());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (data, r2, g2) = (data.clone(), r2.clone(), g2.clone());
                std::thread::spawn(move || {
                    let mut rd = BufReader::new(s.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if rd.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = v.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    r2.fetch_add(1, Ordering::SeqCst);
                    let mut s = s;
                    let (head, body) = match range.filter(|_| ranges) {
                        Some((a, b)) => {
                            g2.fetch_add(1, Ordering::SeqCst);
                            (format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", b - a + 1, data.len()), &data[a..=b])
                        }
                        None => (format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n", data.len(), if ranges { "Accept-Ranges: bytes\r\n" } else { "" }), &data[..]),
                    };
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(body);
                });
            }
        });
        (url, reqs, ranged)
    }

    fn sample() -> Arc<Vec<u8>> {
        Arc::new((0..(9 << 20) + 12345).map(|i: usize| (i.wrapping_mul(2654435761) >> 13) as u8).collect())
    }

    #[test]
    fn update_uses_one_get_and_resumes_interrupted_streams() {
        let data = sample();
        let path = std::env::temp_dir().join(format!("ocl-update-{}", std::process::id()));
        let (url, count, ranged) = serve(data.clone(), true);
        download_update(&url, &path, data.len() as u64, None).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), *data);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(ranged.load(Ordering::SeqCst), 0);
        std::fs::remove_file(&path).unwrap();

        for resume in [true, false] {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/file", l.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                for second in [false, true] {
                    let (mut s, _) = l.accept().unwrap();
                    let mut request = String::new();
                    for line in BufReader::new(&s).lines() {
                        let line = line.unwrap();
                        if line.is_empty() { break; }
                        request.push_str(&line.to_lowercase());
                    }
                    if second {
                        assert!(request.contains("range: bytes=3-5"));
                    }
                    let response = if !second {
                        "200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc"
                    } else if resume {
                        "206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nConnection: close\r\n\r\ndef"
                    } else {
                        "200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef"
                    };
                    write!(s, "HTTP/1.1 {response}").unwrap();
                }
            });
            download_update(&url, &path, 6, None).unwrap();
            server.join().unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
            std::fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn segmented_download_matches() {
        let data = sample();
        let dir = std::env::temp_dir().join(format!("ocl-seg-{}", std::process::id()));
        // size known in advance
        let (url, _, ranged) = serve(data.clone(), true);
        let p = dir.join("a.bin");
        fetch_to(&url, &p, Some(data.len() as u64), None, None).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), *data);
        assert!(ranged.load(Ordering::SeqCst) > 1, "should use several Range requests");
        // size learned from the first response
        let (url, _, ranged) = serve(data.clone(), true);
        let p = dir.join("b.bin");
        fetch_to(&url, &p, None, None, None).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), *data);
        assert!(ranged.load(Ordering::SeqCst) > 1);
        // server without Range support: falls back to one stream
        let (url, _, ranged) = serve(data.clone(), false);
        let p = dir.join("c.bin");
        let counted = AtomicUsize::new(0);
        fetch_to(&url, &p, Some(data.len() as u64), None, Some(&counted)).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), *data);
        assert_eq!(ranged.load(Ordering::SeqCst), 0);
        assert_eq!(counted.load(Ordering::SeqCst), data.len(), "byte counter must not double count");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
