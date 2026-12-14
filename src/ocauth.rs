//! Signing in to the OpenCraft network (`server/auth.js`).
//!
//! Two ways: an OC account (username + password registered on the server), or
//! a Microsoft / authlib-injector account proven with the session server's
//! join/hasJoined handshake — the launcher never sends the account's password
//! or access token to the OpenCraft server.

use crate::core::{accounts, config, net};
use serde_json::{json, Value};

/// HTTP(S) base of the configured OpenCraft server.
pub fn api_base() -> Result<String, String> {
    let s = config::get().network.server.trim().trim_end_matches('/').to_string();
    if s.is_empty() {
        return Err("请先填写联机服务器地址".into());
    }
    let s = s.strip_suffix("/ws").unwrap_or(&s).to_string();
    if let Some(r) = s.strip_prefix("wss://") {
        Ok(format!("https://{r}"))
    } else if let Some(r) = s.strip_prefix("ws://") {
        Ok(format!("http://{r}"))
    } else if s.starts_with("http://") || s.starts_with("https://") {
        Ok(s)
    } else {
        Err("服务器地址必须以 ws:// 或 wss:// 开头".into())
    }
}

pub fn logged_in() -> bool {
    !config::get().network.token.is_empty()
}

fn post(path: &str, body: Value, token: Option<&str>) -> Result<Value, String> {
    let url = format!("{}{path}", api_base()?);
    let auth = token.map(|t| format!("Bearer {t}"));
    let headers: Vec<(&str, &str)> = auth.as_deref().map(|a| vec![("Authorization", a)]).unwrap_or_default();
    let (status, v) = net::post_json(&url, &body, &headers).map_err(|e| format!("无法连接联机服务器：{}", e.0))?;
    if status == 200 {
        Ok(v)
    } else if status == 404 {
        Err("这个联机服务器不支持登录（版本过旧？）".into())
    } else {
        Err(v["message"].as_str().or(v["error"].as_str()).map(String::from).unwrap_or_else(|| format!("HTTP {status}")))
    }
}

fn store(v: &Value) -> Result<(), String> {
    let token = v["token"].as_str().ok_or("服务器返回无效")?.to_string();
    let name = v["user"]["name"].as_str().unwrap_or("").to_string();
    let kind = v["user"]["kind"].as_str().unwrap_or("oc").to_string();
    config::update(|c| {
        c.network.token = token;
        c.network.user_name = name;
        c.network.user_kind = kind;
    });
    Ok(())
}

pub fn register(username: &str, password: &str) -> Result<(), String> {
    let v = post("/api/auth/register", json!({ "username": username.trim(), "password": password }), None)?;
    store(&v)
}

pub fn login(username: &str, password: &str) -> Result<(), String> {
    let v = post("/api/auth/login", json!({ "username": username.trim(), "password": password }), None)?;
    store(&v)
}

/// Sign in with a Microsoft or authlib-injector account from the account list.
pub fn login_minecraft(account_id: &str) -> Result<(), String> {
    let a = accounts::fresh(Some(account_id)).map_err(|e| e.0)?;
    if a.kind == "offline" {
        return Err("离线账户无法验证身份，请注册 / 登录 OC 账号".into());
    }
    let start = post("/api/auth/mc/start", json!({}), None)?;
    let server_id = start["serverId"].as_str().ok_or("服务器返回无效")?.to_string();
    accounts::session_join(&a, &server_id).map_err(|e| e.0)?;
    let api = if a.kind == "yggdrasil" { Value::String(a.server.clone()) } else { Value::Null };
    let v = post("/api/auth/mc/finish", json!({ "serverId": server_id, "name": a.name, "api": api }), None)?;
    store(&v)
}

/// Forget the session (and tell the server, best effort).
pub fn logout() {
    let token = config::get().network.token;
    if !token.is_empty() {
        let _ = post("/api/auth/logout", json!({}), Some(&token));
    }
    clear();
}

/// Drop the local session without contacting the server.
pub fn clear() {
    config::update(|c| {
        c.network.token.clear();
        c.network.user_name.clear();
        c.network.user_kind.clear();
    });
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "mojang" => "正版",
        "ygg" => "外置",
        _ => "OC 账号",
    }
}
