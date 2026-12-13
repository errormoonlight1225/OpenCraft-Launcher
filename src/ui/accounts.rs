//! Accounts page: list, Microsoft / offline / authlib-injector login.

use super::widgets::*;
use super::App;
use crate::core::{self, accounts, config, ToastKind};
use egui::{RichText, Ui, Vec2};
use egui_phosphor::regular as ph;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct State {
    pub adding: bool,
    pub add_kind: usize,
    offline_name: String,
    ygg_server: String,
    ygg_user: String,
    ygg_pass: String,
    ygg_profiles: Vec<String>,
    ygg_pick: usize,
    ygg_job: Async<Result<accounts::Account, Vec<String>>>,
    ms_job: Async<accounts::Account>,
    ms_code: Arc<Mutex<Option<accounts::DeviceCode>>>,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let list = accounts::list();
    let sel = accounts::selected().map(|a| a.id);
    super::scroll_page(ui, "accounts", |ui| {
        ui.horizontal(|ui| {
            ui.heading("账户");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, &t, format!("{}  添加账户", ph::PLUS)).clicked() {
                    app.accounts.adding = !app.accounts.adding;
                }
            });
        });
        if app.accounts.adding || list.is_empty() {
            add_panel(app, ui);
        }
        let mut remove = None;
        for a in &list {
            let on = sel.as_deref() == Some(&a.id);
            card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    app.avatar(ui, Some(a), 44.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&a.name).strong().size(16.0));
                            let c = match a.kind.as_str() {
                                "msa" => t.success,
                                "yggdrasil" => t.warn,
                                _ => t.weak,
                            };
                            tag(ui, c, a.kind_name());
                            if on {
                                tag(ui, t.accent, "当前");
                            }
                        });
                        let sub = match a.kind.as_str() {
                            "yggdrasil" => format!("{} · {}", a.server_name, core::platform::dashed_uuid(&a.uuid)),
                            _ => core::platform::dashed_uuid(&a.uuid),
                        };
                        ui.label(weak(&t, sub));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(ph::TRASH).on_hover_text("删除").clicked() {
                            remove = Some(a.id.clone());
                        }
                        if a.kind == "msa" && ui.button("更换皮肤").clicked() {
                            let _ = open::that_detached("https://www.minecraft.net/msaprofile/mygames/editskin");
                        }
                        if !on && ui.button("使用").clicked() {
                            accounts::select(&a.id);
                        }
                    });
                });
            });
        }
        if let Some(id) = remove {
            app.ask("删除账户", "确定要删除这个账户吗？", move |app| {
                accounts::remove(&id);
                app.faces.remove(&id);
            });
        }
    });
}

fn add_panel(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.accounts;
    st.ms_job.poll();
    if st.ygg_job.poll() {
        match st.ygg_job.value.take() {
            Some(Ok(Ok(a))) => {
                core::toast(format!("已添加 {}", a.name), ToastKind::Success);
                st.adding = false;
                st.ygg_profiles.clear();
                st.ygg_pass.clear();
            }
            Some(Ok(Err(profiles))) => {
                st.ygg_profiles = profiles;
                st.ygg_pick = 0;
            }
            Some(Err(e)) => core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    section(ui, &t, "添加账户", |ui| {
        st.add_kind = pills(ui, &t, &["微软账户", "离线账户", "外置登录"], st.add_kind);
        ui.add_space(6.0);
        match st.add_kind {
            0 => {
                if config::ms_client_id().is_none() {
                    ui.colored_label(t.warn, "微软登录需要一个已获准访问 Minecraft API 的 Azure 应用 Client ID。");
                    ui.label(weak(&t, "在「设置 → 启动器」中填写，或设置环境变量 OCL_MS_CLIENT_ID。"));
                }
                if st.ms_job.busy {
                    let code = st.ms_code.lock().unwrap().clone();
                    match code {
                        Some(c) => {
                            ui.label("在浏览器中打开下面的网址并输入代码：");
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&c.user_code).size(26.0).strong().color(t.accent));
                                if ui.button(format!("{}  复制", ph::COPY)).clicked() {
                                    ui.ctx().copy_text(c.user_code.clone());
                                }
                                if ui.button(format!("{}  打开网页", ph::ARROW_SQUARE_OUT)).clicked() {
                                    let _ = open::that_detached(&c.verification_uri);
                                }
                            });
                            ui.label(weak(&t, &c.verification_uri));
                        }
                        None => spinner_label(ui, "正在获取登录代码…"),
                    }
                    if ui.button("取消").clicked() {
                        accounts::LOGIN_CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                } else {
                    if let Some(e) = st.ms_job.err() {
                        ui.colored_label(t.danger, e);
                    }
                    if let Some(a) = st.ms_job.ok() {
                        ui.colored_label(t.success, format!("已登录 {}", a.name));
                    }
                    if primary(ui, &t, format!("{}  使用微软账户登录", ph::MICROSOFT_OUTLOOK_LOGO)).clicked() {
                        let slot = st.ms_code.clone();
                        *slot.lock().unwrap() = None;
                        st.ms_job.start(move || {
                            accounts::login_microsoft(|c| {
                                let _ = open::that_detached(&c.verification_uri);
                                *slot.lock().unwrap() = Some(c);
                                core::request_repaint();
                            })
                            .map_err(|e| e.0)
                        });
                    }
                }
            }
            1 => {
                ui.label(weak(&t, "离线账户只能进入单人游戏和关闭了正版验证的服务器。"));
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut st.offline_name).hint_text("玩家名（字母、数字、下划线）").desired_width(240.0));
                    let ok = accounts::valid_offline_name(st.offline_name.trim());
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.add_enabled(ok, egui::Button::new("添加")).clicked() || enter && ok) && !st.offline_name.is_empty() {
                        match accounts::add_offline(&st.offline_name) {
                            Ok(a) => {
                                accounts::select(&a.id);
                                core::toast(format!("已添加 {}", a.name), ToastKind::Success);
                                st.offline_name.clear();
                                st.adding = false;
                            }
                            Err(e) => core::toast(e.0, ToastKind::Error),
                        }
                    }
                });
            }
            _ => {
                ui.label(weak(&t, "支持 LittleSkin、Blessing Skin 等兼容 Yggdrasil 的皮肤站，启动时自动注入 authlib-injector。"));
                form_row(ui, "认证服务器", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.ygg_server).hint_text("littleskin.cn 或 https://…/api/yggdrasil").desired_width(300.0));
                });
                form_row(ui, "账号", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.ygg_user).hint_text("邮箱或用户名").desired_width(300.0));
                });
                form_row(ui, "密码", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.ygg_pass).password(true).desired_width(300.0));
                });
                if !st.ygg_profiles.is_empty() {
                    form_row(ui, "角色", |ui| {
                        egui::ComboBox::from_id_salt("ygg-prof").selected_text(st.ygg_profiles[st.ygg_pick].clone()).show_ui(ui, |ui| {
                            for (i, p) in st.ygg_profiles.iter().enumerate() {
                                ui.selectable_value(&mut st.ygg_pick, i, p);
                            }
                        });
                    });
                }
                if st.ygg_job.busy {
                    spinner_label(ui, "登录中…");
                } else if primary(ui, &t, "登录").clicked() {
                    let (s, u, p) = (st.ygg_server.clone(), st.ygg_user.clone(), st.ygg_pass.clone());
                    let pick = st.ygg_profiles.get(st.ygg_pick).cloned();
                    st.ygg_job.start(move || accounts::login_yggdrasil(&s, &u, &p, pick.as_deref()).map_err(|e| e.0));
                }
            }
        }
    });
    let _ = Vec2::ZERO;
}
