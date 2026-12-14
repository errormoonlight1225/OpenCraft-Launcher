//! Lua plugin host.
//!
//! A plugin is a folder in `<data>/plugins/<id>/` containing `plugin.json` and
//! a Lua entry script (default `main.lua`). Plugins run with full privileges:
//! file system, processes, network, launcher internals. The `oc` global is the
//! API; see `docs/PLUGINS.md`.

pub mod sources;

use crate::core::{self, config, hooks, instances, paths, platform, toast, ToastKind};
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, Table, Value as LuaValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub main: String,
    pub homepage: String,
    pub permissions: Vec<String>,
    pub icon: String,
    pub color: String,
}

pub struct Page {
    pub plugin: String,
    pub id: String,
    pub title: String,
    pub icon: String,
    render: RegistryKey,
}

pub struct Action {
    pub plugin: String,
    pub title: String,
    run: RegistryKey,
}

#[derive(Debug, Clone, Default)]
pub struct PluginTheme {
    pub plugin: String,
    pub id: String,
    pub name: String,
    pub layout: String,
    pub accent: Option<String>,
    pub dark: Option<bool>,
    pub bg: Option<String>,
    pub panel: Option<String>,
    pub text: Option<String>,
    pub background_image: Option<String>,
}

pub struct Plugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub lua: Option<Lua>,
    pub error: Option<String>,
    pub enabled: bool,
    pub pages: Vec<Page>,
    pub actions: Vec<Action>,
}

#[derive(Default)]
struct Registry {
    plugins: Vec<Arc<Mutex<Plugin>>>,
}

static REG: OnceLock<RwLock<Registry>> = OnceLock::new();
static THEMES: Mutex<Vec<PluginTheme>> = Mutex::new(Vec::new());
static TIPS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Immediate-mode widget state for plugin pages (key → value).
static UI_STATE: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

fn reg() -> &'static RwLock<Registry> {
    REG.get_or_init(|| RwLock::new(Registry::default()))
}

pub fn loaded() -> bool {
    LOADED.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn list() -> Vec<Arc<Mutex<Plugin>>> {
    reg().read().unwrap().plugins.clone()
}

pub fn themes() -> Vec<PluginTheme> {
    THEMES.lock().unwrap().clone()
}

pub fn tips() -> Vec<String> {
    TIPS.lock().unwrap().clone()
}

pub fn read_manifest(dir: &Path) -> Option<Manifest> {
    let s = std::fs::read_to_string(dir.join("plugin.json")).ok()?;
    let mut m: Manifest = serde_json::from_str(&s).ok()?;
    if m.main.is_empty() {
        m.main = "main.lua".into();
    }
    if m.name.is_empty() {
        m.name = m.id.clone();
    }
    Some(m)
}

/// Load (or reload) every plugin. Safe to call from a worker thread.
pub fn load_all() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| hooks::register(|ev, ctx| emit(ev, ctx)));
    THEMES.lock().unwrap().clear();
    TIPS.lock().unwrap().clear();
    let dir = paths::ensure(paths::plugins());
    let disabled = config::get().disabled_plugins;
    let mut plugins = vec![];
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    entries.sort();
    for d in entries {
        let Some(m) = read_manifest(&d) else { continue };
        let enabled = !disabled.contains(&m.id);
        let mut p = Plugin { manifest: m, dir: d, lua: None, error: None, enabled, pages: vec![], actions: vec![] };
        if enabled {
            if let Err(e) = start(&mut p) {
                log::error!("plugin {} failed: {e}", p.manifest.id);
                p.error = Some(e.to_string());
            }
        }
        plugins.push(Arc::new(Mutex::new(p)));
    }
    reg().write().unwrap().plugins = plugins;
    LOADED.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut ctx = serde_json::json!({});
    emit("startup", &mut ctx);
    core::request_repaint();
}

fn storage_path(id: &str) -> PathBuf {
    paths::ensure(paths::plugin_data()).join(format!("{id}.json"))
}

fn json_to_lua(lua: &Lua, v: &Value) -> mlua::Result<LuaValue> {
    lua.to_value_with(v, mlua::serde::SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))
}

fn lua_to_json(lua: &Lua, v: LuaValue) -> Value {
    lua.from_value_with(v, mlua::serde::DeserializeOptions::new().deny_unsupported_types(false)).unwrap_or(Value::Null)
}

/// Create the Lua state, install `oc`, run the entry script.
fn start(p: &mut Plugin) -> mlua::Result<()> {
    let lua = Lua::new();
    let id = p.manifest.id.clone();
    let dir = p.dir.clone();
    {
        let g = lua.globals();
        // Make require() find modules inside the plugin folder.
        let package: Table = g.get("package")?;
        let base = dir.display().to_string();
        package.set("path", format!("{base}/?.lua;{base}/?/init.lua;{}", package.get::<String>("path")?))?;

        let oc = lua.create_table()?;
        oc.set("version", core::VERSION)?;
        oc.set("os", platform::os_name())?;
        oc.set("arch", platform::arch())?;
        oc.set("plugin_id", id.clone())?;
        oc.set("plugin_dir", base.clone())?;

        let pid = id.clone();
        oc.set(
            "log",
            lua.create_function(move |_, args: mlua::Variadic<LuaValue>| {
                let s: Vec<String> = args.iter().map(|v| v.to_string().unwrap_or_else(|_| format!("{v:?}"))).collect();
                log::info!("[plugin:{pid}] {}", s.join(" "));
                Ok(())
            })?,
        )?;
        oc.set(
            "notify",
            lua.create_function(|_, (msg, kind): (String, Option<String>)| {
                let k = match kind.as_deref() {
                    Some("success") => ToastKind::Success,
                    Some("warn") => ToastKind::Warn,
                    Some("error") => ToastKind::Error,
                    _ => ToastKind::Info,
                };
                toast(msg, k);
                Ok(())
            })?,
        )?;

        // events
        let handlers = lua.create_table()?;
        lua.set_named_registry_value("oc_handlers", handlers)?;
        oc.set(
            "on",
            lua.create_function(|lua, (ev, f): (String, Function)| {
                let h: Table = lua.named_registry_value("oc_handlers")?;
                let list: Table = match h.get::<Option<Table>>(ev.as_str())? {
                    Some(t) => t,
                    None => {
                        let t = lua.create_table()?;
                        h.set(ev.as_str(), t.clone())?;
                        t
                    }
                };
                list.push(f)?;
                Ok(())
            })?,
        )?;

        // json
        let json = lua.create_table()?;
        json.set("encode", lua.create_function(|lua, v: LuaValue| Ok(serde_json::to_string(&lua_to_json(lua, v)).unwrap_or_default()))?)?;
        json.set(
            "decode",
            lua.create_function(|lua, s: String| {
                let v: Value = serde_json::from_str(&s).map_err(mlua::Error::external)?;
                json_to_lua(lua, &v)
            })?,
        )?;
        oc.set("json", json)?;

        // http
        let http = lua.create_table()?;
        http.set(
            "get",
            lua.create_function(|lua, (url, headers): (String, Option<Table>)| {
                let hs = headers_of(headers)?;
                let refs: Vec<(&str, &str)> = hs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                let (s, b) = core::net::get_raw(&url, &refs).map_err(mlua::Error::external)?;
                Ok((lua.create_string(&b)?, s))
            })?,
        )?;
        http.set(
            "post",
            lua.create_function(|lua, (url, body, headers): (String, String, Option<Table>)| {
                let hs = headers_of(headers)?;
                let mut req = core::net::agent().post(&url);
                for (k, v) in &hs {
                    req = req.header(k, v);
                }
                let mut res = req.send(body.as_bytes()).map_err(mlua::Error::external)?;
                let s = res.status().as_u16();
                let b = res.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(mlua::Error::external)?;
                Ok((lua.create_string(&b)?, s))
            })?,
        )?;
        http.set(
            "download",
            lua.create_function(|_, (url, path, sha1): (String, String, Option<String>)| {
                let d = core::net::Download { url, path: path.into(), sha1, size: None };
                core::net::download(&d, None).map_err(mlua::Error::external)?;
                Ok(true)
            })?,
        )?;
        oc.set("http", http)?;

        // fs (unrestricted, plugins are trusted)
        let fs = lua.create_table()?;
        fs.set("read", lua.create_function(|lua, p: String| Ok(std::fs::read(&p).ok().map(|b| lua.create_string(&b)).transpose()?))?)?;
        fs.set(
            "write",
            lua.create_function(|_, (p, data): (String, mlua::LuaString)| {
                if let Some(d) = Path::new(&p).parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                std::fs::write(&p, data.as_bytes()).map_err(mlua::Error::external)
            })?,
        )?;
        fs.set("exists", lua.create_function(|_, p: String| Ok(Path::new(&p).exists()))?)?;
        fs.set("is_dir", lua.create_function(|_, p: String| Ok(Path::new(&p).is_dir()))?)?;
        fs.set("mkdir", lua.create_function(|_, p: String| std::fs::create_dir_all(&p).map_err(mlua::Error::external))?)?;
        fs.set(
            "remove",
            lua.create_function(|_, p: String| {
                let pp = Path::new(&p);
                Ok(if pp.is_dir() { std::fs::remove_dir_all(pp) } else { std::fs::remove_file(pp) }.is_ok())
            })?,
        )?;
        fs.set("size", lua.create_function(|_, p: String| Ok(std::fs::metadata(&p).ok().map(|m| m.len())))?)?;
        fs.set(
            "list",
            lua.create_function(|_, p: String| Ok(std::fs::read_dir(&p).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect::<Vec<_>>()).unwrap_or_default()))?,
        )?;
        fs.set("rename", lua.create_function(|_, (a, b): (String, String)| std::fs::rename(a, b).map_err(mlua::Error::external))?)?;
        oc.set("fs", fs)?;

        // paths
        let ps = lua.create_table()?;
        ps.set("data", paths::data().display().to_string())?;
        ps.set("game", lua.create_function(|_, ()| Ok(paths::game().display().to_string()))?)?;
        ps.set("plugin", base.clone())?;
        ps.set("plugin_data", paths::ensure(paths::plugin_data().join(&id)).display().to_string())?;
        oc.set("paths", ps)?;

        // processes / shell
        oc.set(
            "exec",
            lua.create_function(|_, (cmd, args, cwd): (String, Option<Vec<String>>, Option<String>)| {
                let mut c = std::process::Command::new(cmd);
                c.args(args.unwrap_or_default());
                if let Some(d) = cwd {
                    c.current_dir(d);
                }
                let o = c.output().map_err(mlua::Error::external)?;
                Ok((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string()))
            })?,
        )?;
        oc.set("open", lua.create_function(|_, target: String| Ok(open::that_detached(target).is_ok()))?)?;
        oc.set(
            "spawn",
            lua.create_function(|lua, f: Function| {
                let key = lua.create_registry_value(f)?;
                let lua2 = lua.clone();
                std::thread::spawn(move || {
                    if let Ok(f) = lua2.registry_value::<Function>(&key) {
                        if let Err(e) = f.call::<()>(()) {
                            toast(format!("插件后台任务出错：{e}"), ToastKind::Error);
                        }
                    }
                    core::request_repaint();
                });
                Ok(())
            })?,
        )?;
        oc.set("sleep", lua.create_function(|_, ms: u64| {
            std::thread::sleep(std::time::Duration::from_millis(ms.min(60_000)));
            Ok(())
        })?)?;

        // per-plugin storage
        let st = lua.create_table()?;
        let sid = id.clone();
        st.set(
            "get",
            lua.create_function(move |lua, key: String| {
                let v: Value = std::fs::read_to_string(storage_path(&sid)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
                json_to_lua(lua, &v[&key])
            })?,
        )?;
        let sid = id.clone();
        st.set(
            "set",
            lua.create_function(move |lua, (key, val): (String, LuaValue)| {
                let p = storage_path(&sid);
                let mut v: Value = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}));
                if !v.is_object() {
                    v = serde_json::json!({});
                }
                v[&key] = lua_to_json(lua, val);
                std::fs::write(p, serde_json::to_vec_pretty(&v).unwrap()).map_err(mlua::Error::external)
            })?,
        )?;
        oc.set("storage", st)?;

        // launcher config (read / write whole keys)
        let cfgt = lua.create_table()?;
        cfgt.set(
            "get",
            lua.create_function(|lua, key: String| {
                let v = serde_json::to_value(config::get()).unwrap_or(Value::Null);
                json_to_lua(lua, &v[&key])
            })?,
        )?;
        cfgt.set(
            "set",
            lua.create_function(|lua, (key, val): (String, LuaValue)| {
                let mut v = serde_json::to_value(config::get()).unwrap_or(Value::Null);
                v[&key] = lua_to_json(lua, val);
                if let Ok(c) = serde_json::from_value::<config::Config>(v) {
                    config::update(|x| *x = c);
                }
                Ok(())
            })?,
        )?;
        oc.set("config", cfgt)?;

        // launcher data
        oc.set(
            "instances",
            lua.create_function(|lua, ()| {
                let list: Vec<Value> = instances::list()
                    .iter()
                    .map(|i| serde_json::json!({"id": i.id, "minecraft": i.mc_version, "loader": i.loader, "loader_version": i.loader_version, "dir": i.game_dir().display().to_string(), "group": i.settings.group}))
                    .collect();
                json_to_lua(lua, &Value::Array(list))
            })?,
        )?;
        oc.set(
            "launch",
            lua.create_function(|_, (inst, server): (String, Option<String>)| {
                crate::ui::launch_instance(&inst, server);
                Ok(())
            })?,
        )?;
        oc.set(
            "accounts",
            lua.create_function(|lua, ()| {
                let list: Vec<Value> = core::accounts::list().iter().map(|a| serde_json::json!({"id": a.id, "name": a.name, "uuid": a.uuid, "kind": a.kind})).collect();
                json_to_lua(lua, &Value::Array(list))
            })?,
        )?;
        oc.set(
            "add_offline_account",
            lua.create_function(|_, name: String| core::accounts::add_offline(&name).map(|a| a.id).map_err(mlua::Error::external))?,
        )?;

        // themes / tips
        let theme = lua.create_table()?;
        let tid = id.clone();
        theme.set(
            "register",
            lua.create_function(move |_, t: Table| {
                let th = PluginTheme {
                    plugin: tid.clone(),
                    id: t.get::<Option<String>>("id")?.unwrap_or_else(|| tid.clone()),
                    name: t.get::<Option<String>>("name")?.unwrap_or_else(|| tid.clone()),
                    layout: t.get::<Option<String>>("layout")?.unwrap_or_else(|| "pcl".into()),
                    accent: t.get("accent")?,
                    dark: t.get("dark")?,
                    bg: t.get("bg")?,
                    panel: t.get("panel")?,
                    text: t.get("text")?,
                    background_image: t.get("background")?,
                };
                let mut l = THEMES.lock().unwrap();
                l.retain(|x| x.id != th.id);
                l.push(th);
                Ok(())
            })?,
        )?;
        oc.set("theme", theme)?;
        oc.set(
            "tip",
            lua.create_function(|_, s: String| {
                TIPS.lock().unwrap().push(s);
                Ok(())
            })?,
        )?;

        // UI registrations are collected in the registry and moved into the Plugin afterwards.
        lua.set_named_registry_value("oc_pages", lua.create_table()?)?;
        lua.set_named_registry_value("oc_actions", lua.create_table()?)?;
        let ui = lua.create_table()?;
        ui.set(
            "page",
            lua.create_function(|lua, t: Table| {
                let pages: Table = lua.named_registry_value("oc_pages")?;
                pages.push(t)?;
                Ok(())
            })?,
        )?;
        ui.set(
            "action",
            lua.create_function(|lua, t: Table| {
                let a: Table = lua.named_registry_value("oc_actions")?;
                a.push(t)?;
                Ok(())
            })?,
        )?;
        oc.set("ui", ui)?;

        // OC remote service: handle custom commands sent by servers.
        lua.set_named_registry_value("oc_remote", lua.create_table()?)?;
        let remote = lua.create_table()?;
        remote.set(
            "on",
            lua.create_function(|lua, (cmd, f): (String, Function)| {
                let ok = regex::Regex::new(r"^[a-z][a-z0-9_.:-]{0,47}$").unwrap().is_match(&cmd);
                let head = cmd.split(['.', ':']).next().unwrap_or("");
                let reserved = ["mods", "anticheat", "resourcepacks", "launcher", "ping", "info", "message"].contains(&head);
                if !ok || reserved || crate::remote::perm_for(&cmd) != Some("plugins") {
                    return Err(mlua::Error::external(format!("无效或保留的远程指令名：{cmd}")));
                }
                let t: Table = lua.named_registry_value("oc_remote")?;
                t.set(cmd, f)?;
                Ok(())
            })?,
        )?;
        oc.set("remote", remote)?;

        g.set("oc", oc)?;
    }

    let script = dir.join(&p.manifest.main);
    let code = std::fs::read_to_string(&script).map_err(|e| mlua::Error::external(format!("{}: {e}", script.display())))?;
    lua.load(&code).set_name(format!("@{}", p.manifest.main)).exec()?;

    let pages: Table = lua.named_registry_value("oc_pages")?;
    for t in pages.sequence_values::<Table>().flatten() {
        let render: Function = t.get("render")?;
        p.pages.push(Page {
            plugin: id.clone(),
            id: t.get::<Option<String>>("id")?.unwrap_or_else(|| format!("{id}-{}", p.pages.len())),
            title: t.get::<Option<String>>("title")?.unwrap_or_else(|| p.manifest.name.clone()),
            icon: t.get::<Option<String>>("icon")?.unwrap_or_default(),
            render: lua.create_registry_value(render)?,
        });
    }
    let actions: Table = lua.named_registry_value("oc_actions")?;
    for t in actions.sequence_values::<Table>().flatten() {
        let run: Function = t.get("run")?;
        p.actions.push(Action { plugin: id.clone(), title: t.get::<Option<String>>("title")?.unwrap_or_else(|| p.manifest.name.clone()), run: lua.create_registry_value(run)? });
    }
    p.lua = Some(lua);
    Ok(())
}

fn headers_of(t: Option<Table>) -> mlua::Result<Vec<(String, String)>> {
    let mut out = vec![];
    if let Some(t) = t {
        for pair in t.pairs::<String, String>() {
            out.push(pair?);
        }
    }
    Ok(out)
}

/// Dispatch an event to every plugin; handlers may mutate `ctx`.
pub fn emit(event: &str, ctx: &mut Value) {
    for p in list() {
        let lua = {
            let g = p.lock().unwrap();
            match &g.lua {
                Some(l) if g.enabled => l.clone(),
                _ => continue,
            }
        };
        let r: mlua::Result<()> = (|| {
            let h: Table = lua.named_registry_value("oc_handlers")?;
            let Some(list) = h.get::<Option<Table>>(event)? else { return Ok(()) };
            for f in list.sequence_values::<Function>() {
                let f = f?;
                let arg = json_to_lua(&lua, ctx)?;
                let ret: LuaValue = f.call(arg.clone())?;
                let next = if matches!(ret, LuaValue::Table(_)) { ret } else { arg };
                let v = lua_to_json(&lua, next);
                if !v.is_null() {
                    *ctx = v;
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            let id = p.lock().unwrap().manifest.id.clone();
            log::error!("plugin {id} hook {event}: {e}");
            toast(format!("插件 {id} 处理 {event} 出错：{e}"), ToastKind::Error);
        }
    }
}

/// Remote-service commands registered with `oc.remote.on`.
pub fn remote_commands() -> Vec<String> {
    let mut out = vec![];
    for p in list() {
        let g = p.lock().unwrap();
        let Some(lua) = g.lua.as_ref().filter(|_| g.enabled) else { continue };
        if let Ok(t) = lua.named_registry_value::<Table>("oc_remote") {
            for (k, _) in t.pairs::<String, Function>().flatten() {
                out.push(k);
            }
        }
    }
    out
}

/// Run a remote-service command a plugin registered. None: nobody handles it.
pub fn run_remote(command: &str, args: &Value, ctx: &Value) -> Option<Result<Value, String>> {
    for p in list() {
        let lua = {
            let g = p.lock().unwrap();
            match &g.lua {
                Some(l) if g.enabled => l.clone(),
                _ => continue,
            }
        };
        let f: Option<Function> = lua.named_registry_value::<Table>("oc_remote").ok().and_then(|t| t.get(command).ok());
        let Some(f) = f else { continue };
        let r = (|| {
            let ret: LuaValue = f.call((json_to_lua(&lua, args)?, json_to_lua(&lua, ctx)?))?;
            Ok::<_, mlua::Error>(lua_to_json(&lua, ret))
        })();
        return Some(r.map_err(|e| e.to_string().lines().next().unwrap_or("").chars().take(300).collect()));
    }
    None
}

/// All pages contributed by plugins: (plugin id, page id, title, icon).
pub fn pages() -> Vec<(String, String, String, String)> {
    let mut out = vec![];
    for p in list() {
        let g = p.lock().unwrap();
        for pg in &g.pages {
            out.push((pg.plugin.clone(), pg.id.clone(), pg.title.clone(), pg.icon.clone()));
        }
    }
    out
}

pub fn actions() -> Vec<(String, String, usize)> {
    let mut out = vec![];
    for p in list() {
        let g = p.lock().unwrap();
        for (i, a) in g.actions.iter().enumerate() {
            out.push((a.plugin.clone(), a.title.clone(), i));
        }
    }
    out
}

fn find(plugin: &str) -> Option<Arc<Mutex<Plugin>>> {
    list().into_iter().find(|p| p.lock().unwrap().manifest.id == plugin)
}

pub fn run_action(plugin: &str, index: usize) {
    let Some(p) = find(plugin) else { return };
    let (lua, f) = {
        let g = p.lock().unwrap();
        let Some(lua) = g.lua.clone() else { return };
        let Some(a) = g.actions.get(index) else { return };
        let f: Option<Function> = lua.registry_value(&a.run).ok();
        (lua, f)
    };
    let _ = lua;
    if let Some(f) = f {
        if let Err(e) = f.call::<()>(()) {
            toast(format!("插件操作出错：{e}"), ToastKind::Error);
        }
    }
}

/// Render a plugin page into `ui` via an immediate-mode widget API.
pub fn render_page(plugin: &str, page: &str, ui: &mut egui::Ui) {
    let Some(p) = find(plugin) else {
        ui.label("插件未加载");
        return;
    };
    let (lua, f) = {
        let g = p.lock().unwrap();
        let Some(lua) = g.lua.clone() else {
            ui.label("插件未启用");
            return;
        };
        let Some(pg) = g.pages.iter().find(|x| x.id == page) else { return };
        let f: Option<Function> = lua.registry_value(&pg.render).ok();
        (lua, f)
    };
    let Some(f) = f else { return };
    let prefix = format!("{plugin}/{page}/");
    let cur: std::cell::Cell<*mut egui::Ui> = std::cell::Cell::new(ui as *mut egui::Ui);
    // SAFETY: the pointer always refers to a live `Ui` for the duration of the
    // callback that set it; nested containers restore the previous pointer.
    let with = |f: &mut dyn FnMut(&mut egui::Ui)| unsafe { f(&mut *cur.get()) };
    let r = lua.scope(|scope| {
        let t = lua.create_table()?;
        t.set("label", scope.create_function(|_, s: String| {
            with(&mut |ui| { ui.label(s.as_str()); });
            Ok(())
        })?)?;
        t.set("heading", scope.create_function(|_, s: String| {
            with(&mut |ui| { ui.heading(s.as_str()); });
            Ok(())
        })?)?;
        t.set("small", scope.create_function(|_, s: String| {
            with(&mut |ui| { ui.small(s.as_str()); });
            Ok(())
        })?)?;
        t.set("separator", scope.create_function(|_, ()| {
            with(&mut |ui| { ui.separator(); });
            Ok(())
        })?)?;
        t.set("space", scope.create_function(|_, h: Option<f32>| {
            with(&mut |ui| ui.add_space(h.unwrap_or(8.0)));
            Ok(())
        })?)?;
        t.set("button", scope.create_function(|_, s: String| {
            let mut c = false;
            with(&mut |ui| c = ui.button(s.as_str()).clicked());
            Ok(c)
        })?)?;
        t.set("link", scope.create_function(|_, (s, url): (String, String)| {
            with(&mut |ui| { ui.hyperlink_to(s.as_str(), url.as_str()); });
            Ok(())
        })?)?;
        let pre = prefix.clone();
        t.set("input", scope.create_function(move |_, (key, default, hint): (String, Option<String>, Option<String>)| {
            let k = format!("{pre}{key}");
            let mut st = UI_STATE.lock().unwrap();
            let map = st.get_or_insert_with(HashMap::new);
            let mut s = map.get(&k).and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| default.unwrap_or_default());
            with(&mut |ui| { ui.add(egui::TextEdit::singleline(&mut s).hint_text(hint.clone().unwrap_or_default())); });
            map.insert(k, Value::String(s.clone()));
            Ok(s)
        })?)?;
        let pre = prefix.clone();
        t.set("checkbox", scope.create_function(move |_, (key, label, default): (String, String, Option<bool>)| {
            let k = format!("{pre}{key}");
            let mut st = UI_STATE.lock().unwrap();
            let map = st.get_or_insert_with(HashMap::new);
            let mut b = map.get(&k).and_then(|v| v.as_bool()).unwrap_or(default.unwrap_or(false));
            with(&mut |ui| { ui.checkbox(&mut b, label.as_str()); });
            map.insert(k, Value::Bool(b));
            Ok(b)
        })?)?;
        let pre = prefix.clone();
        t.set("slider", scope.create_function(move |_, (key, min, max, default): (String, f64, f64, Option<f64>)| {
            let k = format!("{pre}{key}");
            let mut st = UI_STATE.lock().unwrap();
            let map = st.get_or_insert_with(HashMap::new);
            let mut v = map.get(&k).and_then(|v| v.as_f64()).unwrap_or(default.unwrap_or(min));
            with(&mut |ui| { ui.add(egui::Slider::new(&mut v, min..=max)); });
            map.insert(k, serde_json::json!(v));
            Ok(v)
        })?)?;
        t.set("progress", scope.create_function(|_, v: f32| {
            with(&mut |ui| { ui.add(egui::ProgressBar::new(v.clamp(0.0, 1.0))); });
            Ok(())
        })?)?;
        t.set("horizontal", scope.create_function(|_, f: Function| {
            let mut res = Ok(());
            with(&mut |ui| {
                ui.horizontal_wrapped(|inner| {
                    let prev = cur.replace(inner as *mut egui::Ui);
                    res = f.call::<()>(());
                    cur.set(prev);
                });
            });
            res
        })?)?;
        t.set("group", scope.create_function(|_, f: Function| {
            let mut res = Ok(());
            with(&mut |ui| {
                ui.group(|inner| {
                    inner.set_width(inner.available_width());
                    let prev = cur.replace(inner as *mut egui::Ui);
                    res = f.call::<()>(());
                    cur.set(prev);
                });
            });
            res
        })?)?;
        t.set("collapsing", scope.create_function(|_, (title, f): (String, Function)| {
            let mut res = Ok(());
            with(&mut |ui| {
                ui.collapsing(title.as_str(), |inner| {
                    let prev = cur.replace(inner as *mut egui::Ui);
                    res = f.call::<()>(());
                    cur.set(prev);
                });
            });
            res
        })?)?;
        f.call::<()>(t)
    });
    if let Err(e) = r {
        ui.colored_label(egui::Color32::from_rgb(220, 80, 80), format!("插件页面出错：{e}"));
    }
}

pub fn set_enabled(id: &str, enabled: bool) {
    let id = id.to_string();
    config::update(|c| {
        c.disabled_plugins.retain(|x| *x != id);
        if !enabled {
            c.disabled_plugins.push(id.clone());
        }
    });
}

pub fn uninstall(id: &str) -> core::Result<()> {
    let p = find(id).ok_or("插件不存在")?;
    let dir = p.lock().unwrap().dir.clone();
    std::fs::remove_dir_all(dir)?;
    reg().write().unwrap().plugins.retain(|x| x.lock().unwrap().manifest.id != id);
    Ok(())
}

/// Install a plugin from a local folder or .ocplugin / .zip archive.
pub fn install_local(src: &Path) -> core::Result<String> {
    let dest_root = paths::ensure(paths::plugins());
    if src.is_dir() {
        let m = read_manifest(src).ok_or("文件夹中没有有效的 plugin.json")?;
        let dest = dest_root.join(&m.id);
        copy_dir(src, &dest)?;
        return Ok(m.id);
    }
    let tmp = paths::tmp().join(format!("plugin-{:08x}", rand::random::<u32>()));
    core::install::unzip(src, &tmp, None)?;
    // Allow archives with a single top-level folder.
    let root = if tmp.join("plugin.json").exists() {
        tmp.clone()
    } else {
        std::fs::read_dir(&tmp)?.flatten().map(|e| e.path()).find(|p| p.join("plugin.json").exists()).ok_or("压缩包中没有 plugin.json")?
    };
    let m = read_manifest(&root).ok_or("plugin.json 无效")?;
    if m.id.is_empty() || !m.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') {
        return Err("插件 id 无效".into());
    }
    let dest = dest_root.join(&m.id);
    let _ = std::fs::remove_dir_all(&dest);
    copy_dir(&root, &dest)?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(m.id)
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let p = e.path();
        let t = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else {
            std::fs::copy(&p, &t)?;
        }
    }
    Ok(())
}
