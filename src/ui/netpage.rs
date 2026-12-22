//! OpenCraft network page: switch, terms, lobby chat, rooms.

use super::widgets::*;
use super::App;
use crate::core::{config, ToastKind};
use crate::network::{self, TERMS_VERSION};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;

mod terracotta;

#[derive(Default)]
pub struct State {
    pub(super) show_terra: bool,
    terra: terracotta::Panel,
    chat: String,
    room_chat: String,
    code: String,
    password: String,
    room_name: String,
    room_pass: String,
    public: bool,
    show_terms: bool,
    server: Option<String>,
    /// 0 = OC account, 1 = Minecraft account
    login_tab: usize,
    register: bool,
    user: String,
    pass: String,
    pass2: String,
    mc_account: String,
    auth: Async<()>,
    logout: Async<()>,
}

impl State {
    pub(super) fn shutdown(&self) {
        self.terra.close();
    }
}

const TERMS: &str = include_str!("../../docs/OPENCRAFT_NETWORK_TERMS.md");

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    if app.net.auth.poll() {
        match app.net.auth.value.take() {
            Some(Ok(())) => {
                app.net.pass.clear();
                app.net.pass2.clear();
                crate::core::toast(format!("已登录：{}", config::get().network.user_name), ToastKind::Success);
                network::connect();
            }
            Some(Err(e)) => crate::core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    if app.net.logout.poll() {
        app.net.logout.value = None;
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(18.0);
        ui.selectable_value(&mut app.net.show_terra, false, "OpenCraft 联机");
        ui.selectable_value(&mut app.net.show_terra, true, "陶瓦联机 · Terracotta");
    });
    if app.net.show_terra {
        super::scroll_page(ui, "terracotta", |ui| app.net.terra.show(ui, &t));
        return;
    }
    let cfg = config::get().network;
    let s = network::state();
    let logged_in = !cfg.token.is_empty();
    super::scroll_page(ui, "net", |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::GLOBE_HEMISPHERE_WEST).size(28.0).color(t.accent));
                ui.vertical(|ui| {
                    ui.label(RichText::new("OpenCraft 联机").size(17.0).strong());
                    let (txt, c) = if !cfg.enabled {
                        ("未开启 · 开启后需同意用户协议并登录；不使用时不会连接任何服务器".to_string(), t.weak)
                    } else if !logged_in {
                        match (s.status.as_str(), &s.error) {
                            ("error", Some(e)) => (e.clone(), t.danger),
                            _ => ("请先登录".to_string(), t.warn),
                        }
                    } else {
                        match s.status.as_str() {
                            "online" => (format!("在线 · {} · {} 人在线", s.nick, s.online), t.success),
                            "connecting" => ("连接中…".to_string(), t.warn),
                            "error" => (format!("连接失败：{}", s.error.clone().unwrap_or_default()), t.danger),
                            _ => ("未连接".to_string(), t.weak),
                        }
                    };
                    ui.label(RichText::new(txt).color(c).size(12.5));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = cfg.enabled;
                    if ui.checkbox(&mut on, "开启").changed() {
                        if on && cfg.accepted_terms < TERMS_VERSION {
                            app.net.show_terms = true;
                        } else {
                            config::update(|c| c.network.enabled = on);
                            if on {
                                network::connect();
                            } else {
                                network::disconnect();
                            }
                        }
                    }
                    if cfg.enabled && logged_in {
                        ui.add_enabled_ui(!app.net.logout.busy, |ui| {
                            if ui.button(format!("{}  退出登录", ph::SIGN_OUT)).clicked() {
                                network::disconnect();
                                app.net.logout.start(|| {
                                    crate::ocauth::logout();
                                    Ok(())
                                });
                            }
                        });
                        ui.label(RichText::new(format!("{}  {} · {}", ph::USER_CIRCLE, cfg.user_name, crate::ocauth::kind_label(&cfg.user_kind))).color(t.weak));
                    }
                });
            });
        });
        if app.net.show_terms {
            section(ui, &t, "OpenCraft 联机服务用户协议", |ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.add(egui::Label::new(TERMS).wrap());
                });
                ui.horizontal(|ui| {
                    if primary(ui, &t, "同意并开启").clicked() {
                        config::update(|c| {
                            c.network.accepted_terms = TERMS_VERSION;
                            c.network.enabled = true;
                        });
                        app.net.show_terms = false;
                        network::connect();
                    }
                    if ui.button("不同意").clicked() {
                        app.net.show_terms = false;
                    }
                });
            });
            return;
        }
        if !cfg.enabled {
            card(ui, &t, |ui| {
                ui.label(RichText::new("联机能做什么").strong());
                ui.label(weak(&t, "· 和朋友互相加入局域网世界：优先 P2P 打洞直连，失败时自动走中继"));
                ui.label(weak(&t, "· 大厅与房间聊天、公开房间列表"));
                ui.label(weak(&t, "· 需要登录 OC 账号，或用正版 / 外置登录账户验证身份"));
            });
            return;
        }
        if !logged_in {
            login_card(app, ui, &t);
        }
        server_card(app, ui, &t, &cfg);
        if s.status != "online" {
            return;
        }
        if !s.motd.is_empty() {
            card(ui, &t, |ui| {
                ui.label(format!("{}  {}", ph::MEGAPHONE, s.motd));
            });
        }
        // Room
        match (&s.room, s.role.as_deref()) {
            (Some(room), role) => {
                section(ui, &t, &format!("房间 {} · {}", room["code"].as_str().unwrap_or(""), room["name"].as_str().unwrap_or("")), |ui| {
                    if role == Some("host") {
                        ui.label(format!("把房间号 {} 发给朋友，他们在「加入房间」中输入即可。", room["code"].as_str().unwrap_or("")));
                        if ui.button(format!("{}  复制房间号", ph::COPY)).clicked() {
                            ui.ctx().copy_text(room["code"].as_str().unwrap_or("").to_string());
                        }
                    } else {
                        match (&s.link, s.local_port) {
                            (Some(l), Some(_)) if l.as_str() == "正在打洞…" => spinner_label(ui, "正在 P2P 打洞…"),
                            (Some(l), Some(p)) => {
                                let (icon, color, hint) = if l.starts_with("P2P") {
                                    (ph::CHECK_CIRCLE, t.success, "点对点连接，数据不经过服务器")
                                } else {
                                    (ph::CLOUD_ARROW_UP, t.warn, "无法建立点对点连接（双方 NAT 都较严格），数据经过中继服务器转发")
                                };
                                ui.label(RichText::new(format!("{icon}  已连接 · {l}")).color(color));
                                ui.label(weak(&t, hint));
                                ui.label(format!("在游戏的「多人游戏」中会出现局域网世界；也可以直接添加服务器 127.0.0.1:{p}"));
                            }
                            _ => spinner_label(ui, "正在与房主建立连接…"),
                        }
                    }
                    ui.label(RichText::new("成员").strong());
                    for m in room["members"].as_array().cloned().unwrap_or_default() {
                        ui.label(format!("{}  {}", ph::USER, m["nick"].as_str().unwrap_or("?")));
                    }
                    if danger(ui, &t, if role == Some("host") { "关闭房间" } else { "离开房间" }).clicked() {
                        network::leave_room();
                    }
                    chat_box(ui, &t, &s.room_chat, &mut app.net.room_chat, true);
                });
            }
            _ => {
                ui.columns(2, |cols| {
                    section(&mut cols[0], &t, "创建房间（我是房主）", |ui| {
                        network::start_lan_watch();
                        ui.label(weak(&t, "先进入单人世界，按 Esc →「对局域网开放」。检测到的世界会出现在下面。"));
                        ui.add(egui::TextEdit::singleline(&mut app.net.room_name).hint_text("房间名称"));
                        ui.add(egui::TextEdit::singleline(&mut app.net.room_pass).hint_text("密码（可选）").password(true));
                        ui.checkbox(&mut app.net.public, "在大厅公开");
                        if s.lan_worlds.is_empty() {
                            spinner_label(ui, "等待局域网世界…");
                        }
                        for (port, motd, _) in &s.lan_worlds {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}  {motd} (端口 {port})", ph::GLOBE));
                                if ui.button("开放").clicked() {
                                    let name = if app.net.room_name.is_empty() { motd.clone() } else { app.net.room_name.clone() };
                                    let mc = app.home.selected_instance().map(|i| i.mc_version).unwrap_or_default();
                                    if let Err(e) = network::host_room(&name, *port, &mc, app.net.public, &app.net.room_pass) {
                                        crate::core::toast(e, ToastKind::Error);
                                    }
                                }
                            });
                        }
                    });
                    section(&mut cols[1], &t, "加入房间", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.net.code).hint_text("房间号"));
                        ui.add(egui::TextEdit::singleline(&mut app.net.password).hint_text("密码（如有）").password(true));
                        if primary(ui, &t, "加入").clicked() {
                            if let Err(e) = network::join_room(&app.net.code, &app.net.password) {
                                crate::core::toast(e, ToastKind::Error);
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("公开房间").strong());
                            if ui.small_button(ph::ARROWS_CLOCKWISE).clicked() {
                                network::list_rooms();
                            }
                        });
                        for r in &s.rooms {
                            ui.horizontal(|ui| {
                                ui.label(format!("{} · {} · {} 人", r["name"].as_str().unwrap_or(""), r["mc"].as_str().unwrap_or(""), r["members"].as_u64().or(r["count"].as_u64()).unwrap_or(0)));
                                if ui.small_button("加入").clicked() {
                                    let _ = network::join_room(r["code"].as_str().unwrap_or(""), "");
                                }
                            });
                        }
                    });
                });
            }
        }
        section(ui, &t, "大厅聊天", |ui| {
            chat_box(ui, &t, &s.lobby, &mut app.net.chat, false);
        });
    });
}

fn chat_box(ui: &mut Ui, t: &super::theme::Theme, msgs: &[serde_json::Value], input: &mut String, room: bool) {
    egui::ScrollArea::vertical().id_salt(("chat", room)).max_height(220.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
        for m in msgs {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(m["from"]["nick"].as_str().unwrap_or("?")).strong().color(t.accent));
                ui.label(m["text"].as_str().unwrap_or(""));
            });
        }
    });
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(input).hint_text("说点什么…").desired_width(ui.available_width() - 70.0));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("发送").clicked() || enter) && !input.trim().is_empty() {
            if let Err(e) = network::send_chat(input.trim(), room) {
                crate::core::toast(e, ToastKind::Error);
            }
            input.clear();
            r.request_focus();
        }
    });
}

fn server_card(app: &mut App, ui: &mut Ui, t: &super::theme::Theme, cfg: &config::NetworkConfig) {
    section(ui, t, "服务器", |ui| {
        let sv = app.net.server.get_or_insert_with(|| cfg.server.clone());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(sv).hint_text("wss://your-server/ws").desired_width(300.0));
            if ui.button("保存").clicked() {
                let v = sv.trim().to_string();
                if v != config::get().network.server {
                    // A session belongs to one server.
                    network::disconnect();
                    crate::ocauth::clear();
                }
                config::update(|c| c.network.server = v);
                if config::get().network.enabled {
                    network::connect();
                }
            }
        });
        let mut force = cfg.force_relay;
        if ui.checkbox(&mut force, "总是使用中继").changed() {
            config::update(|c| c.network.force_relay = force);
        }
        ui.label(weak(t, "服务器程序在仓库的 server/ 目录，可自行部署。更换服务器后需要重新登录。"));
    });
}

fn login_card(app: &mut App, ui: &mut Ui, t: &super::theme::Theme) {
    section(ui, t, "登录 OpenCraft 联机", |ui| {
        ui.horizontal(|ui| {
            for (i, label) in [(0usize, format!("{}  OC 账号", ph::IDENTIFICATION_CARD)), (1, format!("{}  Minecraft 账户验证", ph::SHIELD_CHECK))] {
                if ui.selectable_label(app.net.login_tab == i, label).clicked() {
                    app.net.login_tab = i;
                }
            }
        });
        ui.add_space(6.0);
        let busy = app.net.auth.busy;
        if app.net.login_tab == 0 {
            let st = &mut app.net;
            egui::Grid::new("oc_login").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("用户名");
                ui.add(egui::TextEdit::singleline(&mut st.user).hint_text("2–16 个字符").desired_width(220.0));
                ui.end_row();
                ui.label("密码");
                let r = ui.add(egui::TextEdit::singleline(&mut st.pass).password(true).desired_width(220.0));
                ui.end_row();
                if st.register {
                    ui.label("确认密码");
                    ui.add(egui::TextEdit::singleline(&mut st.pass2).password(true).desired_width(220.0));
                    ui.end_row();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter && !st.register && !busy {
                    let (u, p) = (st.user.clone(), st.pass.clone());
                    st.auth.start(move || crate::ocauth::login(&u, &p));
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let label = if st.register { "注册并登录" } else { "登录" };
                    if primary(ui, t, label).clicked() {
                        let (u, p) = (st.user.clone(), st.pass.clone());
                        if st.register && st.pass != st.pass2 {
                            crate::core::toast("两次输入的密码不一致", ToastKind::Error);
                        } else if st.register {
                            st.auth.start(move || crate::ocauth::register(&u, &p));
                        } else {
                            st.auth.start(move || crate::ocauth::login(&u, &p));
                        }
                    }
                });
                if ui.link(if st.register { "已有账号？登录" } else { "没有账号？注册" }).clicked() {
                    st.register = !st.register;
                }
                if busy {
                    ui.spinner();
                }
            });
            ui.label(weak(t, "OC 账号只在当前联机服务器上有效；密码以加盐哈希保存。"));
        } else {
            let accs: Vec<_> = crate::core::accounts::list().into_iter().filter(|a| a.kind != "offline").collect();
            if accs.is_empty() {
                ui.label(weak(t, "账户列表里没有正版或外置登录账户。可以先在「账户」中添加，或使用 OC 账号登录。"));
                if ui.button(format!("{}  管理账户", ph::USERS)).clicked() {
                    app.go(super::Page::Accounts);
                }
                return;
            }
            if !accs.iter().any(|a| a.id == app.net.mc_account) {
                app.net.mc_account = accs[0].id.clone();
            }
            for a in &accs {
                let sub = if a.kind == "msa" { "正版".to_string() } else { format!("外置 · {}", a.server_name) };
                ui.radio_value(&mut app.net.mc_account, a.id.clone(), format!("{}  ({sub})", a.name));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if primary(ui, t, "验证并登录").clicked() {
                        let id = app.net.mc_account.clone();
                        app.net.auth.start(move || crate::ocauth::login_minecraft(&id));
                    }
                });
                if busy {
                    ui.spinner();
                }
            });
            ui.label(weak(t, "通过会话服务器验证你拥有这个账户（和进入正版服务器相同）；不会把账户密码或令牌发给联机服务器。"));
        }
    });
}
