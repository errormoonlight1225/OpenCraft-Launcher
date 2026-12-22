use crate::core::terracotta::{self, Action, Room, Session};
use crate::ui::theme::Theme;
use crate::ui::widgets::{card, primary, section, spinner_label, weak, Async};
use egui::{RichText, Ui};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Panel {
    service: terracotta::Service,
    stopping: Async<()>,
    existing: Async<Option<Session>>,
    job: Async<Session>,
    session: Option<Session>,
    code: String,
    error: Option<String>,
    polling: bool,
    next: Option<Instant>,
    en: bool,
}

fn label(en: bool, zh: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        zh
    }
}

impl Panel {
    pub(super) fn close(&self) {
        // Never quit a service just because it was attached from another app.
        if let Err(e) = self.service.terminate_owned() {
            log::warn!("Terracotta: {}", e.0);
        }
    }

    fn stop(&mut self) {
        // Discard any late start/poll response. Its worker cannot overwrite a newer session.
        self.job = Async::default();
        self.error = None;
        self.polling = false;
        self.next = None;
        let service = self.service.clone();
        let session = self.session.clone();
        self.stopping.start(move || service.stop(session).map_err(|e| e.0));
    }

    pub(super) fn show(&mut self, ui: &mut Ui, t: &Theme) {
        if self.existing.idle() {
            self.existing.start(|| Ok(terracotta::existing_private()));
        }
        if self.existing.poll() {
            if let Some(Ok(Some(session))) = &self.existing.value {
                self.session = Some(session.clone());
            }
            self.existing.value = Some(Ok(None));
        }
        if self.stopping.poll() {
            match self.stopping.value.take().unwrap() {
                Ok(()) => {
                    self.session = None;
                    self.service = Default::default();
                    crate::core::toast(label(self.en, "陶瓦已停止", "Terracotta stopped"), crate::core::ToastKind::Success);
                }
                Err(e) => self.error = Some(e),
            }
        }
        if self.job.poll() {
            match self.job.value.take().unwrap() {
                Ok(s) => {
                    if matches!(s.room, Room::Guest(_)) {
                        self.code.clear();
                    }
                    self.session = Some(s);
                }
                Err(e) => {
                    if self.polling {
                        self.session = None;
                    }
                    self.error = Some(e);
                }
            }
            self.next = Some(Instant::now() + Duration::from_secs(1));
        }
        let mut start = false;
        let mut action = None;
        let mut stop = false;
        let mut detach = false;
        let owned = self.service.owned();
        let busy = self.stopping.busy;
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Terracotta  /  陶瓦联机").size(18.).strong());
                if ui.small_button(if self.en { "中文" } else { "English" }).clicked() {
                    self.en = !self.en;
                }
            });
            let l = |zh, en| label(self.en, zh, en);
            let linked = self.session.is_some();
            ui.horizontal_wrapped(|ui| {
                if self.existing.busy {
                    spinner_label(ui, l("检查本机服务…", "Checking local service…"));
                } else if busy {
                    spinner_label(ui, l("正在停止陶瓦…", "Stopping Terracotta…"));
                } else if linked || owned && !self.job.busy {
                    let caption = if !linked {
                        l("进程运行中，连接已中断", "Process running, connection lost")
                    } else if owned {
                        l("运行中 · 由 OpenCraft 启动", "Running · Started by OpenCraft")
                    } else {
                        l("已连接到本机服务", "Connected to local service")
                    };
                    ui.colored_label(if linked { t.success } else { t.warn }, format!("●  {caption}"));
                    if terracotta::auto_install() {
                        let button = egui::Button::new(RichText::new(l("停止陶瓦", "Stop Terracotta")).color(t.danger));
                        stop = ui
                            .add(button)
                            .on_hover_text(l("退出房间并结束陶瓦进程", "Leave the room and stop the service"))
                            .clicked();
                    }
                    if !owned {
                        detach = ui.button(l("断开连接", "Disconnect")).clicked();
                    }
                } else if self.job.busy {
                    spinner_label(ui, l("正在启动陶瓦…", "Starting Terracotta…"));
                    stop = ui.button(l("取消启动", "Cancel startup")).clicked();
                } else {
                    let text = if terracotta::auto_install() {
                        l("启动陶瓦联机", "Start Terracotta")
                    } else {
                        l("连接本机陶瓦", "Connect to Terracotta")
                    };
                    start = primary(ui, t, text).clicked();
                }
            });
            if !linked && !owned {
                ui.label(weak(
                    t,
                    if terracotta::auto_install() {
                        l(
                            "无需登录。首次启动会下载并校验官方程序，可能会打开浏览器。",
                            "No login needed. First launch downloads and verifies the app and may open a browser.",
                        )
                    } else {
                        l(
                            "请先启动官方陶瓦。外部服务由系统管理，断开连接后仍会运行。",
                            "Start the official app first. The external service stays running after disconnect.",
                        )
                    },
                ));
            } else if owned {
                ui.label(weak(
                    t,
                    l(
                        "切换页面会保持联机。关闭启动器会停止陶瓦。",
                        "Switching pages keeps you online. Quitting OpenCraft stops Terracotta.",
                    ),
                ));
            }
            ui.label(weak(
                t,
                l(
                    "房间使用第三方节点，只向信任的朋友分享邀请码。",
                    "Rooms use third-party nodes. Share invitations privately.",
                ),
            ));
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("© burningtnt & Terracotta contributors", "https://github.com/burningtnt/Terracotta");
                ui.hyperlink_to("AGPL-3.0+", "https://github.com/burningtnt/Terracotta/blob/v0.4.2/LICENSE");
                ui.hyperlink_to(format!("v{}", terracotta::VERSION), terracotta::RELEASE);
            });
        });
        let l = |zh, en| label(self.en, zh, en);
        if stop {
            self.stop();
            return;
        }
        if busy {
            return;
        }
        if detach {
            self.job = Async::default();
            self.session = None;
            self.error = None;
            self.next = None;
            return;
        }
        if let Some(error) = &self.error {
            ui.colored_label(t.danger, error);
        }
        if let Some(session) = &self.session {
            ui.add_enabled_ui(!self.job.busy || self.polling, |ui| match &session.room {
                Room::Idle => {
                    section(ui, t, l("创建房间", "Host a world"), |ui| {
                        ui.label(weak(
                            t,
                            l(
                                "进入单人世界，按 Esc → 对局域网开放。陶瓦会选取检测到的第一个世界。",
                                "Open a singleplayer world to LAN from the pause menu. Terracotta picks the first detected world.",
                            ),
                        ));
                        if primary(ui, t, l("查找世界并创建", "Find world and host")).clicked() {
                            action = Some(Action::Host);
                        }
                    });
                    section(ui, t, l("加入房间", "Join a room"), |ui| {
                        ui.label(weak(
                            t,
                            l(
                                "粘贴含 U/ 邀请码的消息。旧版 PCL2CE 和陶瓦旧房间码不适用。",
                                "Paste an invitation containing a U/ code. Legacy Terracotta and PCL2CE codes are unsupported.",
                            ),
                        ));
                        ui.horizontal_wrapped(|ui| {
                            let entry = ui.add(
                                egui::TextEdit::singleline(&mut self.code)
                                    .desired_width(245.)
                                    .char_limit(1024)
                                    .hint_text("U/XXXX-XXXX-XXXX-XXXX"),
                            );
                            if primary(ui, t, l("加入", "Join")).clicked()
                                || (entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                match terracotta::invitation(&self.code) {
                                    Ok(code) => action = Some(Action::Join(code)),
                                    Err(e) => self.error = Some(e.0),
                                }
                            }
                        });
                    });
                }
                room => section(ui, t, l("当前房间", "Current room"), |ui| {
                    match room {
                        Room::Scanning => spinner_label(ui, l("寻找已对局域网开放的世界…", "Scanning for LAN worlds…")),
                        Room::Hosting => spinner_label(ui, l("正在创建房间…", "Creating room…")),
                        Room::Connecting => spinner_label(ui, l("正在连接房主…", "Connecting to host…")),
                        Room::Host(code) => {
                            ui.label(l(
                                "房间已创建，请将邀请码发给朋友。",
                                "Room ready. Share your invitation with friends.",
                            ));
                            copy(ui, t, code, l("复制邀请码", "Copy invite"));
                        }
                        Room::Guest(addr) => {
                            ui.label(l(
                                "已连接。在 Minecraft 多人游戏 → 直接连接中输入以下地址。",
                                "Connected. In Minecraft, select Multiplayer → Direct Connection and use this address.",
                            ));
                            copy(ui, t, addr, l("复制地址", "Copy address"));
                        }
                        Room::Failed(kind) => {
                            let msg = match kind {
                                0 | 1 => l("房主不可达或房间已关闭。", "Host unavailable or room closed."),
                                2 | 3 => l("EasyTier 已停止，请重新连接。", "EasyTier stopped. Reconnect to try again."),
                                4 => l("游戏世界已关闭。", "World closed."),
                                5 => l("房主协议不兼容。", "Incompatible host protocol."),
                                _ => l("联机失败。", "Connection failed."),
                            };
                            ui.colored_label(t.warn, msg);
                        }
                        Room::Idle => unreachable!(),
                    }
                    let text = match room {
                        Room::Failed(_) => l("返回", "Back"),
                        Room::Host(_) => l("关闭房间", "Close room"),
                        Room::Guest(_) => l("退出房间", "Leave room"),
                        _ => l("取消", "Cancel"),
                    };
                    if ui.button(text).clicked() {
                        action = Some(Action::Leave);
                    }
                }),
            });
            if !self.job.busy {
                let remaining = self.next.unwrap_or_else(Instant::now).saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    action.get_or_insert(Action::Poll);
                } else {
                    ui.ctx().request_repaint_after(remaining);
                }
            }
            if let Some(a) = action {
                self.polling = matches!(a, Action::Poll);
                if !self.polling {
                    self.error = None;
                }
                let s = session.clone();
                self.job.start(move || s.run(a).map_err(|e| e.0));
            }
        }
        if start {
            self.error = None;
            self.polling = false;
            self.service = Default::default();
            let service = self.service.clone();
            self.job.start(move || service.start().map_err(|e| e.0));
        }
    }
}

fn copy(ui: &mut Ui, t: &Theme, text: &str, button: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).monospace().size(16.).color(t.success));
        if primary(ui, t, button).clicked() {
            ui.ctx().copy_text(text.to_string());
        }
    });
}
