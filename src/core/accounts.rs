//! Accounts: offline, Microsoft (device code flow) and authlib-injector
//! (third-party Yggdrasil servers such as LittleSkin).

use super::{config, net, paths, platform, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Account {
    pub id: String,
    /// offline | msa | yggdrasil
    pub kind: String,
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub client_token: String,
    pub expires_at: u64,
    pub xuid: String,
    pub skin_url: String,
    /// Yggdrasil API root (authlib-injector)
    pub server: String,
    pub server_name: String,
}

impl Account {
    pub fn kind_name(&self) -> &str {
        match self.kind.as_str() {
            "offline" => "离线",
            "msa" => "微软",
            "yggdrasil" => "外置",
            _ => "其他",
        }
    }
    pub fn user_type(&self) -> &str {
        match self.kind.as_str() {
            "msa" => "msa",
            "offline" => "legacy",
            _ => "mojang",
        }
    }
}

static ACCOUNTS: OnceLock<Mutex<Vec<Account>>> = OnceLock::new();
pub static LOGIN_CANCEL: AtomicBool = AtomicBool::new(false);

fn seal(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    format!("b64:{}", base64::engine::general_purpose::STANDARD.encode(s))
}
fn unseal(s: &str) -> String {
    match s.strip_prefix("b64:") {
        Some(r) => String::from_utf8(base64::engine::general_purpose::STANDARD.decode(r).unwrap_or_default()).unwrap_or_default(),
        None => s.to_string(),
    }
}

fn cell() -> &'static Mutex<Vec<Account>> {
    ACCOUNTS.get_or_init(|| {
        let list: Vec<Account> = std::fs::read_to_string(paths::accounts_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Mutex::new(
            list.into_iter()
                .map(|mut a| {
                    a.access_token = unseal(&a.access_token);
                    a.refresh_token = unseal(&a.refresh_token);
                    a
                })
                .collect(),
        )
    })
}

fn save(list: &[Account]) {
    let data: Vec<Account> = list
        .iter()
        .cloned()
        .map(|mut a| {
            a.access_token = seal(&a.access_token);
            a.refresh_token = seal(&a.refresh_token);
            a
        })
        .collect();
    let p = paths::accounts_file();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let _ = std::fs::write(p, serde_json::to_vec_pretty(&data).unwrap());
}

pub fn list() -> Vec<Account> {
    cell().lock().unwrap().clone()
}

pub fn get(id: &str) -> Option<Account> {
    list().into_iter().find(|a| a.id == id)
}

pub fn selected() -> Option<Account> {
    let l = list();
    config::get().selected_account.and_then(|id| l.iter().find(|a| a.id == id).cloned()).or_else(|| l.first().cloned())
}

pub fn select(id: &str) {
    let id = id.to_string();
    config::update(|c| c.selected_account = Some(id));
}

fn new_id() -> String {
    format!("{:016x}", rand::random::<u64>())
}

pub fn upsert(mut a: Account) -> Account {
    let mut l = cell().lock().unwrap();
    if let Some(e) = l.iter_mut().find(|e| e.kind == a.kind && e.uuid == a.uuid && e.server == a.server) {
        a.id = e.id.clone();
        *e = a.clone();
    } else {
        if a.id.is_empty() {
            a.id = new_id();
        }
        l.push(a.clone());
    }
    save(&l);
    drop(l);
    let sel = config::get().selected_account;
    if sel.is_none() || get(sel.as_deref().unwrap_or("")).is_none() {
        select(&a.id);
    }
    a
}

pub fn remove(id: &str) {
    let mut l = cell().lock().unwrap();
    l.retain(|a| a.id != id);
    save(&l);
    let first = l.first().map(|a| a.id.clone());
    drop(l);
    if config::get().selected_account.as_deref() == Some(id) {
        config::update(|c| c.selected_account = first);
    }
}

/* ---------------- offline ---------------- */
pub fn valid_offline_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 16 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn add_offline(name: &str) -> Result<Account> {
    let name = name.trim();
    if !valid_offline_name(name) {
        return Err("用户名只能包含字母、数字和下划线，长度 1-16".into());
    }
    Ok(upsert(Account { kind: "offline".into(), name: name.into(), uuid: platform::offline_uuid(name), access_token: "0".into(), ..Default::default() }))
}

/* ---------------- Microsoft ---------------- */
const MS_SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Debug, Clone)]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
}

fn client_id() -> Result<String> {
    config::ms_client_id().ok_or_else(|| "未配置微软登录 Client ID（设置 → 账户，或环境变量 OCL_MS_CLIENT_ID）".into())
}

fn xbox_chain(ms_token: &str) -> Result<Account> {
    let (s, xbl) = net::post_json(
        "https://user.auth.xboxlive.com/user/authenticate",
        &json!({"Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_token}")}, "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"}),
        &[],
    )?;
    if s != 200 {
        return Err(format!("Xbox Live 认证失败 ({s})").into());
    }
    let (s, xsts) = net::post_json(
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        &json!({"Properties": {"SandboxId": "RETAIL", "UserTokens": [xbl["Token"]]}, "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"}),
        &[],
    )?;
    if s != 200 {
        let msg = match xsts["XErr"].as_u64() {
            Some(2148916233) => "该微软账户没有 Xbox 账户，请先在 xbox.com 创建".to_string(),
            Some(2148916235) => "Xbox Live 在你所在的地区不可用".to_string(),
            Some(2148916238) => "未成年账户需要家长添加到家庭组".to_string(),
            _ => format!("XSTS 授权失败 ({s})"),
        };
        return Err(msg.into());
    }
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().unwrap_or_default();
    let token = xsts["Token"].as_str().unwrap_or_default();
    let (s, mc) = net::post_json("https://api.minecraftservices.com/authentication/login_with_xbox", &json!({"identityToken": format!("XBL3.0 x={uhs};{token}")}), &[])?;
    if s != 200 {
        return Err(format!("Minecraft 认证失败 ({s})。Azure 应用是否已获准访问 Minecraft API？").into());
    }
    let access = mc["access_token"].as_str().unwrap_or_default().to_string();
    let auth = format!("Bearer {access}");
    let (s, profile) = net::get_json_with("https://api.minecraftservices.com/minecraft/profile", &[("Authorization", &auth)])?;
    if s == 404 {
        return Err("该账户没有购买 Minecraft Java 版".into());
    }
    if s != 200 {
        return Err(format!("获取 Minecraft 档案失败 ({s})").into());
    }
    let skin = profile["skins"].as_array().and_then(|a| a.iter().find(|s| s["state"] == "ACTIVE").or(a.first()).cloned());
    Ok(Account {
        kind: "msa".into(),
        name: profile["name"].as_str().unwrap_or_default().into(),
        uuid: profile["id"].as_str().unwrap_or_default().into(),
        access_token: access,
        expires_at: platform::now_ms() + mc["expires_in"].as_u64().unwrap_or(86400) * 1000,
        xuid: xsts["DisplayClaims"]["xui"][0]["xid"].as_str().unwrap_or_default().into(),
        skin_url: skin.and_then(|s| s["url"].as_str().map(|s| s.to_string())).unwrap_or_default(),
        ..Default::default()
    })
}

/// Device-code login. `on_code` is called once the code is known.
pub fn login_microsoft(on_code: impl Fn(DeviceCode)) -> Result<Account> {
    LOGIN_CANCEL.store(false, Ordering::SeqCst);
    let cid = client_id()?;
    let (s, dc) = net::post_form("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode", &[("client_id", &cid), ("scope", MS_SCOPE)])?;
    if s != 200 {
        return Err(format!("获取设备码失败：{}", dc["error_description"].as_str().unwrap_or(&s.to_string())).into());
    }
    on_code(DeviceCode {
        user_code: dc["user_code"].as_str().unwrap_or_default().into(),
        verification_uri: dc["verification_uri"].as_str().unwrap_or("https://www.microsoft.com/link").into(),
        expires_in: dc["expires_in"].as_u64().unwrap_or(900),
    });
    let deadline = platform::now_ms() + dc["expires_in"].as_u64().unwrap_or(900) * 1000;
    let mut interval = dc["interval"].as_u64().unwrap_or(5);
    let device_code = dc["device_code"].as_str().unwrap_or_default().to_string();
    let token = loop {
        for _ in 0..interval * 10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if LOGIN_CANCEL.load(Ordering::SeqCst) {
                return Err("已取消".into());
            }
        }
        if platform::now_ms() > deadline {
            return Err("设备码已过期，请重试".into());
        }
        let (s, r) = net::post_form(
            "https://login.microsoftonline.com/consumers/oauth2/v2.0/token",
            &[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", &cid), ("device_code", &device_code)],
        )?;
        if s == 200 {
            break r;
        }
        match r["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5,
            _ => return Err(r["error_description"].as_str().unwrap_or("微软登录失败").to_string().into()),
        }
    };
    let mut a = xbox_chain(token["access_token"].as_str().unwrap_or_default())?;
    a.refresh_token = token["refresh_token"].as_str().unwrap_or_default().into();
    Ok(upsert(a))
}

fn refresh_microsoft(a: &Account) -> Result<Account> {
    let cid = client_id()?;
    let (s, r) = net::post_form(
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/token",
        &[("grant_type", "refresh_token"), ("client_id", &cid), ("refresh_token", &a.refresh_token), ("scope", MS_SCOPE)],
    )?;
    if s != 200 {
        return Err("微软账户登录已过期，请重新登录".into());
    }
    let mut fresh = xbox_chain(r["access_token"].as_str().unwrap_or_default())?;
    fresh.refresh_token = r["refresh_token"].as_str().map(|s| s.to_string()).unwrap_or(a.refresh_token.clone());
    fresh.id = a.id.clone();
    Ok(upsert(fresh))
}

/* ---------------- authlib-injector / Yggdrasil ---------------- */

/// Resolve the API root via the `X-Authlib-Injector-API-Location` header (ALI).
pub fn resolve_yggdrasil(server: &str) -> Result<String> {
    let mut s = server.trim().to_string();
    if !s.starts_with("http") {
        s = format!("https://{s}");
    }
    let res = net::agent().get(&s).call()?;
    if let Some(loc) = res.headers().get("x-authlib-injector-api-location").and_then(|v| v.to_str().ok()) {
        let u = url::Url::parse(&s).ok().and_then(|b| b.join(loc).ok()).map(|u| u.to_string()).unwrap_or(loc.to_string());
        s = u;
    }
    if !s.ends_with('/') {
        s.push('/');
    }
    Ok(s)
}

pub fn yggdrasil_meta(api: &str) -> Result<Value> {
    let (s, b) = net::get_raw(api, &[])?;
    if s != 200 {
        return Err(format!("认证服务器无响应 ({s})").into());
    }
    Ok(serde_json::from_slice(&b)?)
}

/// Log in; returns available profiles when the account has several and none was picked.
pub fn login_yggdrasil(server: &str, username: &str, password: &str, pick: Option<&str>) -> Result<std::result::Result<Account, Vec<String>>> {
    let api = resolve_yggdrasil(server)?;
    let meta = yggdrasil_meta(&api).unwrap_or(Value::Null);
    let client_token = format!("{:032x}", rand::random::<u128>());
    let (s, r) = net::post_json(
        &format!("{api}authserver/authenticate"),
        &json!({"agent": {"name": "Minecraft", "version": 1}, "username": username, "password": password, "clientToken": client_token, "requestUser": true}),
        &[],
    )?;
    if s != 200 {
        return Err(r["errorMessage"].as_str().unwrap_or("登录失败").to_string().into());
    }
    let profiles: Vec<Value> = r["availableProfiles"].as_array().cloned().unwrap_or_default();
    let mut token = r["accessToken"].as_str().unwrap_or_default().to_string();
    let profile = if let Some(sel) = r.get("selectedProfile").filter(|v| v.is_object()) {
        sel.clone()
    } else if profiles.is_empty() {
        return Err("该账户下没有角色".into());
    } else if let Some(name) = pick {
        let p = profiles.iter().find(|p| p["name"].as_str() == Some(name)).cloned().ok_or("找不到所选角色")?;
        // Bind the token to the chosen profile.
        let (s, rr) = net::post_json(&format!("{api}authserver/refresh"), &json!({"accessToken": token, "clientToken": client_token, "selectedProfile": p}), &[])?;
        if s != 200 {
            return Err(rr["errorMessage"].as_str().unwrap_or("选择角色失败").to_string().into());
        }
        token = rr["accessToken"].as_str().unwrap_or_default().to_string();
        p
    } else if profiles.len() == 1 {
        profiles[0].clone()
    } else {
        return Ok(Err(profiles.iter().filter_map(|p| p["name"].as_str().map(|s| s.to_string())).collect()));
    };
    Ok(Ok(upsert(Account {
        kind: "yggdrasil".into(),
        name: profile["name"].as_str().unwrap_or_default().into(),
        uuid: profile["id"].as_str().unwrap_or_default().into(),
        access_token: token,
        client_token,
        server: api,
        server_name: meta["meta"]["serverName"].as_str().unwrap_or(server).into(),
        ..Default::default()
    })))
}

fn refresh_yggdrasil(a: &Account) -> Result<Account> {
    let (s, _) = net::post_json(&format!("{}authserver/validate", a.server), &json!({"accessToken": a.access_token, "clientToken": a.client_token}), &[])?;
    if s == 204 || s == 200 {
        return Ok(a.clone());
    }
    let (s, r) = net::post_json(&format!("{}authserver/refresh", a.server), &json!({"accessToken": a.access_token, "clientToken": a.client_token}), &[])?;
    if s != 200 {
        return Err("外置登录已过期，请重新登录".into());
    }
    let mut n = a.clone();
    n.access_token = r["accessToken"].as_str().unwrap_or_default().into();
    Ok(upsert(n))
}

/// Path of the authlib-injector jar, downloading the latest release if needed.
pub fn authlib_injector() -> Result<std::path::PathBuf> {
    let dir = paths::ensure(paths::data().join("authlib-injector"));
    let jar = dir.join("authlib-injector.jar");
    let fresh = std::fs::metadata(&jar).and_then(|m| m.modified()).map(|t| t.elapsed().map(|e| e.as_secs() < 7 * 86400).unwrap_or(true)).unwrap_or(false);
    if jar.exists() && fresh {
        return Ok(jar);
    }
    let meta = net::get_json("https://authlib-injector.yushi.moe/artifact/latest.json").or_else(|_| net::get_json("https://bmclapi2.bangbang93.com/mirrors/authlib-injector/artifact/latest.json"));
    match meta {
        Ok(m) => {
            let url = m["download_url"].as_str().unwrap_or_default();
            let tmp = dir.join("authlib-injector.jar.new");
            net::download(&net::Download::new(url, &tmp), None)?;
            let want = m["checksums"]["sha256"].as_str().unwrap_or_default();
            let got = net::sha256_bytes(&std::fs::read(&tmp)?);
            if !want.is_empty() && !want.eq_ignore_ascii_case(&got) {
                let _ = std::fs::remove_file(&tmp);
                return Err("authlib-injector 校验失败".into());
            }
            std::fs::rename(&tmp, &jar)?;
            Ok(jar)
        }
        Err(e) if jar.exists() => {
            log::warn!("authlib-injector update check failed: {e}");
            Ok(jar)
        }
        Err(e) => Err(e),
    }
}

pub struct LaunchAuth {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: String,
    pub xuid: String,
    /// Extra JVM args (authlib-injector javaagent)
    pub jvm: Vec<String>,
}

/// The account with a usable access token (refreshed when needed).
pub fn fresh(id: Option<&str>) -> Result<Account> {
    let a = match id {
        Some(id) => get(id),
        None => selected(),
    }
    .ok_or("请先添加一个账户")?;
    Ok(match a.kind.as_str() {
        "msa" if a.expires_at < platform::now_ms() + 5 * 60 * 1000 => refresh_microsoft(&a)?,
        "yggdrasil" => refresh_yggdrasil(&a).unwrap_or(a),
        _ => a,
    })
}

/// Tell the session server this account is joining `server_id` (the same call
/// the game makes when joining an online-mode server). Used to prove account
/// ownership to the OpenCraft network without sharing any password or token.
pub fn session_join(a: &Account, server_id: &str) -> Result<()> {
    let url = match a.kind.as_str() {
        "msa" => "https://sessionserver.mojang.com/session/minecraft/join".to_string(),
        "yggdrasil" => format!("{}sessionserver/session/minecraft/join", a.server),
        _ => return Err("离线账户无法验证，请使用 OC 账号登录".into()),
    };
    let body = serde_json::json!({ "accessToken": a.access_token, "selectedProfile": a.uuid.replace('-', ""), "serverId": server_id });
    let (s, v) = net::post_json(&url, &body, &[])?;
    if s == 204 || s == 200 {
        Ok(())
    } else {
        Err(format!("会话服务器拒绝了请求（HTTP {s}）：{}", v["errorMessage"].as_str().unwrap_or("")).into())
    }
}

/// Auth data for launching, refreshing tokens when needed.
pub fn launch_auth(id: Option<&str>) -> Result<LaunchAuth> {
    let a = fresh(id)?;
    let mut jvm = vec![];
    if a.kind == "yggdrasil" {
        let jar = authlib_injector()?;
        jvm.push(format!("-javaagent:{}={}", jar.display(), a.server));
        if let Ok((200, body)) = net::get_raw(&a.server, &[]) {
            jvm.push(format!("-Dauthlibinjector.yggdrasil.prefetched={}", base64::engine::general_purpose::STANDARD.encode(body)));
        }
    }
    Ok(LaunchAuth { user_type: a.user_type().into(), name: a.name, uuid: a.uuid, access_token: if a.access_token.is_empty() { "0".into() } else { a.access_token }, xuid: a.xuid, jvm })
}

/// Skin texture URL for an account (Mojang / Yggdrasil profile lookup).
pub fn skin_url(a: &Account) -> Option<String> {
    if !a.skin_url.is_empty() {
        return Some(a.skin_url.clone());
    }
    if a.kind == "yggdrasil" {
        let (s, p) = net::get_json_with(&format!("{}sessionserver/session/minecraft/profile/{}", a.server, a.uuid), &[]).ok()?;
        if s != 200 {
            return None;
        }
        let tex = p["properties"].as_array()?.iter().find(|x| x["name"] == "textures")?["value"].as_str()?.to_string();
        let dec: Value = serde_json::from_slice(&base64::engine::general_purpose::STANDARD.decode(tex).ok()?).ok()?;
        return dec["textures"]["SKIN"]["url"].as_str().map(|s| s.to_string());
    }
    None
}
