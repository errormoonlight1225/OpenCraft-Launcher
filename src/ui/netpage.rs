//! OpenCraft network page: switch, terms, lobby chat, rooms.

use super::widgets::*;
use super::App;
use crate::core::{config, ToastKind};
use crate::network::{self, TERMS_VERSION};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    chat: String,
    room_chat: String,
    code: String,
    password: String,
    room_name: String,
    room_pass: String,
    public: bool,
    show_terms: bool,
    server: Option<String>,
}

const TERMS: &str = include_str!("../../docs/OPENCRAFT_NETWORK_TERMS.md");

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let cfg = config::get().network;
    let s = network::state();
    super::scroll_page(ui, "net", |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::GLOBE_HEMISPHERE_WEST).size(28.0).color(t.accent));
                ui.vertical(|ui| {
                    ui.label(RichText::new("OpenCraft 联机").size(17.0).strong());
                    let (txt, c) = match s.status.as_str() {
                        "online" => (format!("在线 · {} · {} 人在线", s.nick, s.online), t.success),
                        "connecting" => ("连接中…".to_string(), t.warn),
                        "error" => (format!("连接失败：{}", s.error.clone().unwrap_or_default()), t.danger),
                        _ => ("未开启（不使用时不会连接任何服务器，也无需登录）".to_string(), t.weak),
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
        section(ui, &t, "服务器", |ui| {
            let sv = app.net.server.get_or_insert_with(|| cfg.server.clone());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(sv).hint_text("wss://your-server/ws").desired_width(300.0));
                if ui.button("保存").clicked() {
                    let v = sv.trim().to_string();
                    config::update(|c| c.network.server = v);
                    if config::get().network.enabled {
                        network::connect();
                    }
                }
            });
            let mut nick = cfg.nickname.clone();
            let mut force = cfg.force_relay;
            ui.horizontal(|ui| {
                ui.label("昵称");
                if ui.add(egui::TextEdit::singleline(&mut nick).hint_text("默认使用账户名").desired_width(160.0)).lost_focus() {
                    config::update(|c| c.network.nickname = nick.clone());
                }
                if ui.checkbox(&mut force, "总是使用中继").changed() {
                    config::update(|c| c.network.force_relay = force);
                }
            });
            ui.label(weak(&t, "服务器程序在仓库的 server/ 目录，可自行部署。"));
        });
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
