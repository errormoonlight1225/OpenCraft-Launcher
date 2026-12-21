//! Launcher update UI. One controller (core::selfupdate), four looks:
//! - PCL: 设置 → 软件更新 page + a PCL-style message box (PCL CE's
//!   PageSetupUpdate texts: 下载并安装 / 重启安装, 更新通道, 自动更新设置).
//! - HMCL: the 「发现更新：x / 点击此处进行升级」 bubble at the top right of
//!   the main page → 更新日志 dialog → download → confirm restart.
//! - Prism: the 「有可用更新」 dialog (跳过此版本 / 稍后提醒 / 安装更新).
//! - BakaXL: a Metro banner across the top of the window.

use super::theme::Layout;
use super::widgets::*;
use super::{App, Page};
use crate::core::selfupdate::{self as su, Phase};
use crate::core::{self, config, ToastKind};
use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;

/// First-frame work: the message after an update restart, the launch-time check.
pub fn startup(app: &mut App) {
    let updated = match su::take_after_update() {
        Some(Ok(v)) => {
            core::toast(format!("已更新到 Open Craft Launcher {v}"), ToastKind::Success);
            true
        }
        Some(Err(e)) => {
            app.info("更新失败", &format!("{e}\n\n你可以再次尝试更新，或到发布页手动下载新版本。"));
            false
        }
        None => false,
    };
    // Just updated: no need to ask the feed again this run.
    if !updated && config::get().update_mode != "off" {
        su::start_check(true, true);
    }
}

fn progress_bar(ui: &mut Ui, t: &super::theme::Theme) {
    let (p, detail) = su::progress().unwrap_or((None, String::new()));
    let w = ui.available_width().min(440.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, super::theme::mix(t.panel, t.text, 0.12));
    let f = match p {
        Some(p) => egui::Rect::from_min_size(r.min, Vec2::new(r.width() * p.clamp(0.0, 1.0), r.height())),
        // Indeterminate (校验): a sliding segment, like PCL / HMCL.
        None => {
            let x = (ui.input(|i| i.time) as f32 * 0.8).fract();
            egui::Rect::from_x_y_ranges((r.left() + r.width() * (x * 1.3 - 0.3)).max(r.left())..=(r.left() + r.width() * (x * 1.3)).min(r.right()), r.y_range())
        }
    };
    ui.painter().rect_filled(f, 3.0, t.accent);
    let pct = p.map(|p| format!("{:.0}%  ", p * 100.0)).unwrap_or_default();
    ui.label(weak(t, format!("{pct}{detail}")));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(if p.is_some() { 200 } else { 16 }));
}

fn notes_box(ui: &mut Ui, text: &str, h: f32) {
    egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text);
    });
}

/* ---------------- 设置 → 软件更新 (all layouts; PCL CE wording) ---------------- */

pub fn settings_page(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = su::state();
    let mut c = config::get();
    let before = (c.update_mode.clone(), c.update_channel.clone());
    super::scroll_page(ui, "update-page", |ui| {
        section(ui, &t, "软件更新", |ui| {
            let (icon, title) = match &st.phase {
                Phase::Idle => (ph::INFO, format!("当前版本 {}", core::VERSION)),
                Phase::Checking => (ph::ARROWS_CLOCKWISE, "正在检查更新...".to_string()),
                Phase::Latest => (ph::CHECK_CIRCLE, format!("已是最新版本（{}）", core::VERSION)),
                Phase::Available => (ph::ARROW_CIRCLE_UP, format!("发现新版本 {}", st.release.as_ref().map(|r| r.version.as_str()).unwrap_or(""))),
                Phase::Downloading => (ph::DOWNLOAD_SIMPLE, format!("正在下载 {}", st.release.as_ref().map(|r| r.version.as_str()).unwrap_or(""))),
                Phase::Ready => (ph::CHECK_CIRCLE, format!("{} 已下载完成，重启即可安装", st.release.as_ref().map(|r| r.version.as_str()).unwrap_or(""))),
                Phase::Failed(e) => (ph::WARNING, e.clone()),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(22.0).color(if matches!(st.phase, Phase::Failed(_)) { t.danger } else { t.accent }));
                ui.label(RichText::new(title).size(15.0).strong());
            });
            if st.phase == Phase::Downloading {
                progress_bar(ui, &t);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                match st.phase {
                    Phase::Available | Phase::Failed(_) if st.release.as_ref().is_some_and(|r| r.asset.is_some()) => {
                        if accent_button(ui, &t, "下载更新").clicked() {
                            su::start_download();
                        }
                    }
                    Phase::Downloading => {
                        if ui.button("取消下载").clicked() { su::cancel_download(); }
                    }
                    Phase::Ready => {
                        if accent_button(ui, &t, "重启安装").clicked() {
                            su::install_now();
                        }
                    }
                    _ => {}
                }
                let busy = matches!(st.phase, Phase::Checking | Phase::Downloading);
                if ui.add_enabled(!busy, egui::Button::new(if st.phase == Phase::Idle { "检查更新" } else { "再次检查" })).clicked() {
                    su::start_check(false, false);
                }
                if let Some(r) = &st.release {
                    if ui.button("打开下载页").clicked() {
                        let _ = open::that_detached(&r.html_url);
                    }
                }
            });
            ui.label(weak(&t, "从本项目 GitHub 发布直接下载，中断时尝试续传。通过 SHA-256 校验后可重启安装。"));
        });
        if let Some(r) = &st.release {
            section(ui, &t, "关于此更新", |ui| {
                notes_box(ui, &su::notes_text(r), 260.0);
            });
        }
        section(ui, &t, "更新通道", |ui| {
            ui.radio_value(&mut c.update_channel, "release".into(), "正式版 / Release").on_hover_text("较为稳定的版本，适合大多数用户使用。");
            ui.radio_value(&mut c.update_channel, "beta".into(), "测试版 / Beta").on_hover_text("可能不稳定的测试版本，适合希望帮助测试的用户。");
        });
        section(ui, &t, "自动更新设置", |ui| {
            for (k, label, tip) in [
                ("notify", "提示更新", "启动器会自动检查可用更新，然后提示你下载并安装。"),
                ("download", "自动下载并提示更新", "自动检查并下载可用更新，完成后提示你安装。"),
                ("install_on_exit", "自动下载并安装更新", "自动检查并下载可用更新，在关闭启动器后自动安装。"),
                ("off", "不自动检查更新（不推荐）", "关闭自动更新检查。这可能导致你无法及时获得更新。"),
            ] {
                ui.radio_value(&mut c.update_mode, k.to_string(), label).on_hover_text(tip);
            }
        });
    });
    if (c.update_mode.clone(), c.update_channel.clone()) != before {
        config::update(|x| {
            x.update_mode = c.update_mode;
            x.update_channel = c.update_channel;
        });
    }
}

fn accent_button(ui: &mut Ui, t: &super::theme::Theme, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(t.accent_text)).fill(t.accent))
}

/* ---------------- prompts ---------------- */

/// A compact task stays available after the normal task list expires.
fn background(app: &mut App, ctx: &egui::Context, st: &su::UpdateState, rel: &su::Release) {
    let t = app.theme.clone();
    let progress = su::progress().unwrap_or_default();
    let (label, color) = match st.phase {
        Phase::Downloading => {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            let pct = progress.0.map(|p| format!("{:.0}%", p * 100.)).unwrap_or_else(|| "处理中".to_owned());
            (format!("{}  更新下载  {pct}", ph::DOWNLOAD_SIMPLE), t.accent)
        }
        Phase::Ready => (format!("{}  已就绪  {}", ph::CHECK_CIRCLE, rel.version), t.success),
        Phase::Failed(_) => (format!("{}  更新失败 · 查看详情", ph::WARNING), t.danger),
        _ => return,
    };
    egui::Area::new(egui::Id::unique("update-background"))
        .anchor(Align2::LEFT_BOTTOM, Vec2::new(16., -9.))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(t.panel).inner_margin(8).corner_radius(8).show(ui, |ui| {
                ui.set_width(242.);
                ui.horizontal(|ui| {
                    if ui.link(RichText::new(label).color(color).strong()).on_hover_text("查看更新详情").clicked() {
                        su::show_details();
                        app.update_dialog = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if st.phase == Phase::Downloading {
                            if ui.small_button("取消下载").clicked() { su::cancel_download(); }
                        } else if ui.small_button(ph::X).clicked() {
                            su::dismiss();
                        }
                    });
                });
                if st.phase == Phase::Downloading {
                    ui.add(egui::ProgressBar::new(progress.0.unwrap_or_default()).desired_height(4.).animate(progress.0.is_none()).fill(t.accent))
                        .on_hover_text(progress.1);
                }
            });
        });
}

/// Draw the layout's update prompt, if any. Called once per frame.
pub fn overlay(app: &mut App, ctx: &egui::Context) {
    let st = su::state();
    // A check from a menu (Prism 帮助 → 检查更新) always answers.
    if st.prompt && !st.auto && !st.dismissed {
        match &st.phase {
            Phase::Latest => {
                su::dismiss();
                app.info("检查更新", &format!("你使用的已经是最新版本（{}）。", core::VERSION));
                return;
            }
            Phase::Failed(e) if st.release.is_none() => {
                su::dismiss();
                app.info("检查更新", e);
                return;
            }
            _ => {}
        }
    }
    let Some(rel) = st.release.clone() else { return };
    if st.dismissed { app.update_dialog = false; return; }
    if st.background {
        app.update_dialog = false;
        background(app, ctx, &st, &rel);
        return;
    }
    let mode = config::get().update_mode;
    // 自动下载并安装更新 installs on exit without asking.
    if mode == "install_on_exit" && st.auto && st.prompt && !matches!(st.phase, Phase::Failed(_)) {
        return;
    }
    if !st.prompt {
        return;
    }
    // Use one progress dialog across layouts. Closing it never cancels the
    // transfer, and reopening after completion never initiates a restart.
    if st.phase == Phase::Downloading {
        let r = egui::Modal::new(egui::Id::unique("update-progress")).show(ctx, |ui| {
            ui.set_width(420.);
            ui.label(RichText::new(format!("正在下载 Open Craft Launcher {}", rel.version)).strong().size(16.));
            ui.add_space(10.);
            progress_bar(ui, &app.theme);
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.button("取消下载").clicked() {
                    app.update_dialog = false;
                    su::cancel_download();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, &app.theme, "后台下载").clicked() {
                        su::background();
                    }
                });
            });
        });
        if r.should_close() { su::background(); }
        return;
    }
    if st.phase == Phase::Ready {
        app.update_dialog = false;
        pcl(app, ctx, &st, &rel);
        return;
    }
    match app.theme.layout {
        Layout::Hmcl => hmcl(app, ctx, &st, &rel),
        Layout::OpenCraft | Layout::Pcl => pcl(app, ctx, &st, &rel),
        Layout::Prism => prism(app, ctx, &st, &rel),
        Layout::Baka => baka(app, ctx, &st, &rel),
    }
}

/// PCL: MyMsgBox-style dialog, PCL CE wording.
fn pcl(app: &mut App, ctx: &egui::Context, st: &su::UpdateState, rel: &su::Release) {
    let t = app.theme.clone();
    let r = egui::Modal::new(egui::Id::unique("upd-pcl")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new("启动器更新").size(17.0).strong().color(t.accent));
        ui.add_space(6.0);
        ui.label(format!("发现新版本 {}（当前 {}）", rel.version, core::VERSION));
        ui.add_space(4.0);
        ui.label(RichText::new("关于此更新").strong());
        notes_box(ui, &su::notes_text(rel), 200.0);
        ui.add_space(6.0);
        match &st.phase {
            Phase::Downloading => progress_bar(ui, &t),
            Phase::Ready => {
                ui.label(RichText::new("更新已下载并校验完成，点击「重启安装」即可完成更新。").color(t.accent));
            }
            Phase::Failed(e) => {
                ui.label(RichText::new(e).color(t.danger));
            }
            _ => {}
        }
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(if st.phase == Phase::Ready { "稍后安装" } else { "取消" }).clicked() {
                su::dismiss();
            }
            match st.phase {
                Phase::Ready => {
                    if accent_button(ui, &t, "重启安装").clicked() {
                        su::install_now();
                    }
                }
                Phase::Downloading => {}
                _ => {
                    if accent_button(ui, &t, "下载更新").clicked() {
                        su::start_download();
                    }
                }
            }
            if ui.button("查看更新日志").clicked() {
                let _ = open::that_detached(&rel.html_url);
            }
        });
    });
    if r.should_close() && st.phase != Phase::Downloading {
        su::dismiss();
    }
}

/// HMCL: top-right bubble on the main page; clicking opens the upgrade dialog.
fn hmcl(app: &mut App, ctx: &egui::Context, st: &su::UpdateState, rel: &su::Release) {
    let t = app.theme.clone();
    if app.page == Page::Home && !app.update_dialog {
        let screen = ctx.content_rect();
        let pos = egui::pos2(screen.right() - 230.0 - 16.0, screen.top() + 40.0 + 16.0);
        egui::Area::new(egui::Id::unique("hmcl-update-bubble")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(230.0, 55.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(r.translate(Vec2::new(0.0, 2.0)), 4.0, Color32::from_black_alpha(30));
            p.rect_filled(r, 4.0, if resp.hovered() { super::theme::mix(t.panel, t.accent, 0.08) } else { t.panel });
            p.text(r.left_center() + Vec2::new(26.0, 0.0), Align2::CENTER_CENTER, ph::ARROW_CIRCLE_UP, FontId::proportional(20.0), t.accent);
            p.text(egui::pos2(r.left() + 48.0, r.top() + 18.0), Align2::LEFT_CENTER, format!("发现更新：{}", rel.version), FontId::proportional(13.5), t.text);
            p.text(egui::pos2(r.left() + 48.0, r.top() + 37.0), Align2::LEFT_CENTER, "点击此处进行升级", FontId::proportional(12.0), t.weak);
            let close = egui::Rect::from_center_size(egui::pos2(r.right() - 11.0, r.top() + 11.0), Vec2::splat(16.0));
            let cr = ui.interact(close, egui::Id::unique("hmcl-update-bubble-x"), Sense::click());
            p.text(close.center(), Align2::CENTER_CENTER, ph::X, FontId::proportional(10.0), if cr.hovered() { t.text } else { t.weak });
            if cr.clicked() {
                su::dismiss();
            } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.update_dialog = true;
            }
        });
    }
    if !app.update_dialog {
        return;
    }
    let r = egui::Modal::new(egui::Id::unique("upd-hmcl")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new("更新日志").size(16.0).strong());
        ui.add_space(6.0);
        notes_box(ui, &su::notes_text(rel), 260.0);
        if let Phase::Failed(e) = &st.phase {
            ui.label(RichText::new(format!("更新失败：{e}")).color(t.danger));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.link("在浏览器中查看").clicked() {
                let _ = open::that_detached(&rel.html_url);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("取消").clicked() {
                    app.update_dialog = false;
                }
                if accent_button(ui, &t, "更新").clicked() {
                    su::start_download();
                }
            });
        });
    });
    if r.should_close() && st.phase != Phase::Downloading {
        app.update_dialog = false;
    }
}

/// Prism: 「有可用更新」 (UpdateAvailableDialog), then a progress dialog.
fn prism(app: &mut App, ctx: &egui::Context, st: &su::UpdateState, rel: &su::Release) {
    let t = app.theme.clone();
    egui::Modal::new(egui::Id::unique("upd-prism")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.label(RichText::new("Open Craft Launcher 有新版本可用！").size(16.0).strong());
        ui.add_space(4.0);
        ui.label(format!("版本 {} 已发布，你现在使用的是 {}。要现在下载吗？", rel.version, core::VERSION));
        ui.add_space(8.0);
        ui.label("更新说明：");
        egui::Frame::NONE.stroke(Stroke::new(1.0, t.border)).inner_margin(6).show(ui, |ui| notes_box(ui, &su::notes_text(rel), 240.0));
        if let Phase::Failed(e) = &st.phase {
            ui.label(RichText::new(e).color(t.danger));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("跳过此版本").clicked() {
                su::skip_version();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("安装更新").clicked() {
                    su::start_download();
                }
                if ui.button("稍后提醒").clicked() {
                    su::dismiss();
                }
            });
        });
    });
}

/// BakaXL: a Metro banner across the top of the window.
fn baka(app: &mut App, ctx: &egui::Context, st: &su::UpdateState, rel: &su::Release) {
    let t = app.theme.clone();
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("baka-update")).order(egui::Order::Foreground).fixed_pos(screen.left_top() + Vec2::new(0.0, 30.0)).show(ctx, |ui| {
        let w = screen.width();
        egui::Frame::NONE.fill(t.accent).inner_margin(egui::Margin::symmetric(30, 12)).show(ui, |ui| {
            ui.set_width(w - 60.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::ARROW_CIRCLE_UP).size(26.0).color(t.accent_text));
                ui.vertical(|ui| {
                    let head = match st.phase {
                        Phase::Ready => format!("{} 已准备就绪", rel.version),
                        Phase::Downloading => format!("正在下载 {}", rel.version),
                        _ => format!("发现新版本 {}", rel.version),
                    };
                    ui.label(RichText::new(head).size(18.0).color(t.accent_text));
                    match &st.phase {
                        Phase::Failed(e) => {
                            ui.label(RichText::new(e).size(12.0).color(t.accent_text));
                        }
                        _ => {
                            ui.label(RichText::new(format!("当前版本 {}", core::VERSION)).size(12.0).color(t.accent_text));
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let flat = |s: &str| egui::Button::new(RichText::new(s).color(t.accent_text)).fill(Color32::TRANSPARENT).stroke(Stroke::new(2.0, t.accent_text)).corner_radius(0);
                    if ui.add(flat("以后再说")).clicked() {
                        su::dismiss();
                    }
                    if ui.add(flat("立即更新")).clicked() {
                        su::start_download();
                    }
                });
            });
        });
    });
}
