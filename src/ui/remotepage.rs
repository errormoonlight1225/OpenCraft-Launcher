//! Settings → 远程服务: OC remote service switch, disclaimer, permissions,
//! trusted servers, command history and the server-owner panel.

use super::widgets::*;
use super::App;
use crate::core::{config, platform, ToastKind};
use crate::remote::{self, DISCLAIMER_VERSION, PERMS};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;
use serde_json::Value;

#[derive(Default)]
pub struct State {
    show_disclaimer: bool,
    server: Option<String>,
    owner: Async<Vec<Value>>,
    owner_loaded: bool,
    reg_name: String,
    reg_addr: String,
    action: Async<String>,
    /// (server id, key) shown once after verification
    key: Option<(String, String)>,
}

const DISCLAIMER: &str = include_str!("../../docs/OC_REMOTE_DISCLAIMER.md");

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let cfg = config::get();
    let rc = cfg.remote.clone();
    let st = remote::status();
    super::scroll_page(ui, "set-remote", |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::BROADCAST).size(28.0).color(t.accent));
                ui.vertical(|ui| {
                    ui.label(RichText::new("OC 远程服务").size(17.0).strong());
                    let (txt, c) = match st.state.as_str() {
                        "off" => ("未开启 · 服务器无法向启动器发送任何指令".to_string(), t.weak),
                        "connecting" => (format!("正在连接 · {}", st.address), t.warn),
                        "attached" => {
                            let name = st.server.as_ref().and_then(|s| s["name"].as_str()).unwrap_or("?").to_string();
                            if st.allowed {
                                (format!("已连接「{name}」· 按你允许的权限响应指令"), t.success)
                            } else {
                                (format!("服务器「{name}」未获信任 · 不响应指令"), t.weak)
                            }
                        }
                        "unregistered" => (format!("{} 未登记 OC 远程服务", st.address), t.weak),
                        "error" => (format!("连接失败：{}", st.error.clone().unwrap_or_default()), t.danger),
                        _ => ("已开启 · 进入服务器后自动连接".to_string(), t.success),
                    };
                    ui.label(RichText::new(txt).color(c).size(12.5));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = rc.enabled && rc.accepted_disclaimer >= DISCLAIMER_VERSION;
                    if ui.checkbox(&mut on, "开启").changed() {
                        if on {
                            app.remote.show_disclaimer = true;
                        } else {
                            config::update(|c| c.remote.enabled = false);
                            remote::stop();
                        }
                    }
                });
            });
        });
        if app.remote.show_disclaimer {
            section(ui, &t, "OC 远程服务免责声明", |ui| {
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.add(egui::Label::new(DISCLAIMER).wrap());
                });
                ui.horizontal(|ui| {
                    if primary(ui, &t, "我已阅读并同意，开启").clicked() {
                        config::update(|c| {
                            c.remote.accepted_disclaimer = DISCLAIMER_VERSION;
                            c.remote.enabled = true;
                        });
                        app.remote.show_disclaimer = false;
                    }
                    if ui.button("不同意").clicked() {
                        app.remote.show_disclaimer = false;
                    }
                });
            });
            return;
        }

        section(ui, &t, "允许服务器执行的指令", |ui| {
            ui.label(weak(&t, "「显示消息」「获取启动器信息」始终允许。其余类型需要在这里勾选，并且只对你信任的服务器生效。"));
            ui.add_space(4.0);
            for (key, label, desc) in PERMS {
                let mut on = rc.perms.iter().any(|p| p == key);
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut on, RichText::new(*label).strong()).changed() {
                        let k = key.to_string();
                        config::update(|c| {
                            c.remote.perms.retain(|p| p != &k);
                            if on {
                                c.remote.perms.push(k);
                            }
                        });
                    }
                    if *key == "mods.write" {
                        ui.label(RichText::new(format!("{}  会在你的电脑上运行代码", ph::WARNING)).color(t.warn).size(12.0));
                    }
                });
                ui.label(weak(&t, format!("      {desc}")));
            }
            ui.label(weak(&t, "已连接时修改权限，会在下次进入服务器时生效。"));
        });

        section(ui, &t, "OpenCraft 服务器", |ui| {
            let sv = app.remote.server.get_or_insert_with(|| cfg.network.server.clone());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(sv).hint_text("wss://your-server/ws").desired_width(300.0));
                if ui.button("保存").clicked() {
                    let v = sv.trim().to_string();
                    if v != config::get().network.server {
                        crate::network::disconnect();
                        crate::ocauth::clear();
                    }
                    config::update(|c| c.network.server = v);
                }
            });
            ui.label(weak(&t, "与「联机」共用同一个服务器。远程服务本身不需要登录；登录正版 / 外置账户后，服务器能确认你的玩家名不是冒充的。"));
        });

        section(ui, &t, "信任的服务器", |ui| {
            if rc.servers.is_empty() {
                ui.label(weak(&t, "还没有。服务器第一次请求时，启动器会询问你。"));
            }
            for s in &rc.servers {
                ui.horizontal(|ui| {
                    let (icon, c, label) = if s.allow { (ph::SHIELD_CHECK, t.success, "已信任") } else { (ph::PROHIBIT, t.danger, "已拒绝") };
                    ui.label(RichText::new(icon).color(c));
                    ui.label(RichText::new(&s.name).strong());
                    ui.label(weak(&t, format!("{} · {label} · {}", s.address, fmt_time(s.since))));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("撤销").on_hover_text("忘记这个选择，下次重新询问").clicked() {
                            remote::forget(&s.id);
                        }
                    });
                });
            }
        });

        section(ui, &t, "指令记录", |ui| {
            if st.history.is_empty() {
                ui.label(weak(&t, "本次运行期间还没有收到指令。"));
            }
            // Newest first.
            for e in st.history.iter().rev().take(30) {
                ui.horizontal(|ui| {
                    let (icon, c) = if e.ok { (ph::CHECK, t.success) } else { (ph::X, t.danger) };
                    ui.label(RichText::new(icon).color(c));
                    ui.label(weak(&t, fmt_time(e.at)));
                    ui.label(RichText::new(&e.command).monospace());
                    ui.label(weak(&t, format!("来自 {}", e.server)));
                    if !e.detail.is_empty() {
                        ui.label(RichText::new(&e.detail).color(t.danger).size(12.0));
                    }
                });
            }
        });

        owner(app, ui, &t);
    });
}

/// Relative time ("3 分钟前"), so no time zone is needed.
fn fmt_time(ms: u64) -> String {
    let secs = platform::now_ms().saturating_sub(ms) / 1000;
    match secs {
        0..=59 => "刚刚".into(),
        60..=3599 => format!("{} 分钟前", secs / 60),
        3600..=86399 => format!("{} 小时前", secs / 3600),
        _ => format!("{} 天前", secs / 86400),
    }
}

/// Server owners: register a server, verify the MOTD claim, get an API key.
fn owner(app: &mut App, ui: &mut Ui, t: &super::theme::Theme) {
    let st = &mut app.remote;
    if st.owner.poll() {
        st.owner_loaded = true;
    }
    if st.action.poll() {
        match st.action.value.take() {
            Some(Ok(msg)) => {
                if let Some(rest) = msg.strip_prefix("key:") {
                    let (id, key) = rest.split_once(':').unwrap_or(("", rest));
                    st.key = Some((id.to_string(), key.to_string()));
                    crate::core::toast("验证成功，已生成 API 密钥", ToastKind::Success);
                } else if !msg.is_empty() {
                    crate::core::toast(msg, ToastKind::Success);
                }
                st.owner.start(remote::owner_servers);
            }
            Some(Err(e)) => crate::core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    let logged_in = crate::ocauth::logged_in();
    section(ui, t, "我是服务器主", |ui| {
        ui.label(weak(t, "登记你的服务器后，服务器插件（Paper / Spigot）或服务端模组（Fabric）即可通过 HTTP API 向玩家的启动器发送指令。只有开启了远程服务并信任你的服务器的玩家才会响应。"));
        if !logged_in {
            ui.label(RichText::new(format!("{}  需要先在「联机」页登录 OC 账号", ph::INFO)).color(t.warn));
            return;
        }
        if !st.owner_loaded && !st.owner.busy {
            st.owner.start(remote::owner_servers);
        }
        let busy = st.action.busy;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut st.reg_name).hint_text("服务器名称").desired_width(140.0));
            ui.add(egui::TextEdit::singleline(&mut st.reg_addr).hint_text("mc.example.com:25565").desired_width(200.0));
            ui.add_enabled_ui(!busy && !st.reg_addr.trim().is_empty(), |ui| {
                if primary(ui, t, "登记").clicked() {
                    let (n, a) = (st.reg_name.trim().to_string(), st.reg_addr.trim().to_string());
                    st.action.start(move || remote::owner_register(&n, &a).map(|_| "已登记，请把认领码放进服务器 MOTD 后点击「验证」".to_string()));
                }
            });
            if busy || st.owner.busy {
                ui.spinner();
            }
        });
        if let Some(Err(e)) = &st.owner.value {
            ui.label(RichText::new(e).color(t.danger));
        }
        let servers = st.owner.ok().cloned().unwrap_or_default();
        for s in &servers {
            let id = s["id"].as_str().unwrap_or("").to_string();
            ui.separator();
            ui.horizontal(|ui| {
                let verified = s["verified"].as_bool().unwrap_or(false);
                ui.label(RichText::new(if verified { ph::SEAL_CHECK } else { ph::HOURGLASS_MEDIUM }).color(if verified { t.success } else { t.warn }));
                ui.label(RichText::new(s["name"].as_str().unwrap_or("")).strong());
                ui.label(weak(t, s["address"].as_str().unwrap_or("")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!busy, egui::Button::new("删除")).clicked() {
                        let id = id.clone();
                        st.action.start(move || remote::owner_delete(&id).map(|_| "已删除".to_string()));
                    }
                    let label = if verified { "重新生成密钥" } else { "验证" };
                    if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                        let id = id.clone();
                        st.action.start(move || remote::owner_verify(&id).map(|k| format!("key:{id}:{k}")));
                    }
                });
            });
            let claim = s["claim"].as_str().unwrap_or("");
            if !claim.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(weak(t, "认领码："));
                    ui.label(RichText::new(claim).monospace().strong());
                    if ui.small_button(ph::COPY).clicked() {
                        ui.ctx().copy_text(claim.to_string());
                    }
                    ui.label(weak(t, "放进 server.properties 的 motd（或在服务器上执行 /oc claim 码），然后点「验证」。验证后可以删掉。"));
                });
            }
            if let Some((kid, key)) = &st.key {
                if kid == &id {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}  API 密钥（只显示这一次）：", ph::KEY)).color(t.warn));
                        ui.label(RichText::new(key).monospace());
                        if ui.small_button(ph::COPY).clicked() {
                            ui.ctx().copy_text(key.clone());
                        }
                    });
                    ui.label(weak(t, "填进服务器插件 / 模组配置的 key（plugins/OpenCraftRemote/config.yml 或 config/opencraft-remote.json）。"));
                }
            }
        }
    });
}
