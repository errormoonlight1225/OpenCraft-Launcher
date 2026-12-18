//! Home screens, one per layout.

use super::theme::{mix, Layout};
use super::widgets::*;
use super::{launch_instance, App, Page};
use crate::core::{self, accounts, config, instances::Instance, launch, platform};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    pub list: Vec<Instance>,
    job: Async<Vec<Instance>>,
    last: f64,
    pub collapsed: HashSet<String>,
    pub prism_sel: Option<String>,
    pub prism_menu: Option<(String, Rect)>,
    pub dirty: bool,
    /// PCL pane: account kind pill picked while no account of that kind is selected.
    pub kind_pick: Option<usize>,
    pub offline_name: String,
}

impl State {
    pub fn tick(&mut self, now: f64) {
        if self.job.poll() {
            if let Some(Ok(v)) = self.job.value.take() {
                self.list = v;
            }
        }
        if !self.job.busy && (self.dirty || now - self.last > 4.0 || self.last == 0.0) {
            self.dirty = false;
            self.last = now;
            self.job.start(|| Ok(core::instances::list()));
        }
    }
    pub fn selected_instance(&self) -> Option<Instance> {
        let sel = config::get().selected_instance;
        sel.and_then(|s| self.list.iter().find(|i| i.id == s).cloned()).or_else(|| self.list.first().cloned())
    }
}

pub fn select_instance(id: &str) {
    let id = id.to_string();
    config::update(|c| c.selected_instance = Some(id));
}

fn running_of(id: &str) -> Option<std::sync::Arc<launch::GameProcess>> {
    launch::processes().into_iter().find(|p| p.instance == id && p.running())
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.home.tick(app.frame_time);
    match app.theme.layout {
        Layout::Pcl => pcl(app, ui),
        Layout::Hmcl => hmcl(app, ui),
        Layout::Prism => prism(app, ui),
        Layout::Baka => baka(app, ui),
    }
}

/// Big launch button behaviour shared by layouts. Returns (label, sub).
fn launch_or_kill(app: &mut App, inst: Option<&Instance>) {
    let Some(i) = inst else {
        app.go(Page::Download);
        return;
    };
    if let Some(p) = running_of(&i.id) {
        p.kill();
        return;
    }
    if accounts::list().is_empty() {
        core::toast("请先添加一个账户", core::ToastKind::Warn);
        app.go(Page::Accounts);
        return;
    }
    launch_instance(&i.id, None);
}

fn tip_card(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    if !config::get().tips {
        return;
    }
    let tip = app.current_tip();
    card(ui, &t, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ph::LIGHTBULB).size(18.0).color(t.warn));
            ui.label(RichText::new("你知道吗").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("下一条").clicked() {
                    app.next_tip();
                }
            });
        });
        ui.add(egui::Label::new(tip).wrap());
    });
}

fn running_card(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let procs: Vec<_> = launch::processes().into_iter().collect();
    if procs.is_empty() {
        return;
    }
    let mut clear = false;
    section(ui, &t, "游戏进程", |ui| {
        for p in &procs {
            ui.horizontal(|ui| {
                let running = p.running();
                ui.label(RichText::new(if running { ph::PLAY_CIRCLE } else { ph::STOP_CIRCLE }).color(if running { t.success } else { t.weak }).size(18.0));
                ui.label(RichText::new(&p.instance).strong());
                if running {
                    ui.label(weak(&t, format!("PID {} · 已运行 {}", p.pid, human_duration((platform::now_ms() - p.started) / 1000))));
                } else {
                    let code = p.exit.lock().unwrap().unwrap_or(0);
                    ui.label(RichText::new(format!("已退出 ({code})")).color(if code == 0 { t.weak } else { t.danger }).size(12.5));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running && danger(ui, &t, "结束").clicked() {
                        p.kill();
                    }
                    if ui.button("日志").clicked() {
                        app.open_logs(Some(p.id));
                    }
                });
            });
            if let Some(c) = p.crash.lock().unwrap().as_ref() {
                for r in &c.reasons {
                    ui.label(RichText::new(format!("{}  {r}", ph::WARNING)).color(t.warn).size(12.5));
                }
            }
        }
        if procs.iter().any(|p| !p.running()) && ui.small_button("清除已退出").clicked() {
            clear = true;
        }
    });
    if clear {
        launch::clear_finished();
    }
}

fn recent_card(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let list: Vec<Instance> = app.home.list.iter().take(5).cloned().collect();
    section(ui, &t, "最近游玩", |ui| {
        if list.is_empty() {
            ui.label(weak(&t, "还没有实例，去「下载」安装一个 Minecraft 版本吧"));
            if primary(ui, &t, format!("{}  下载游戏", ph::DOWNLOAD_SIMPLE)).clicked() {
                app.go(Page::Download);
            }
            return;
        }
        for i in list {
            let resp = ui
                .horizontal(|ui| {
                    instance_tile(ui, &i.loader, 30.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&i.id).strong());
                        ui.label(weak(&t, format!("{} · {}", i.display_loader(), human_ago(i.settings.last_played))));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(ph::PLAY).on_hover_text("启动").clicked() {
                            select_instance(&i.id);
                            launch_instance(&i.id, None);
                        }
                    });
                })
                .response;
            if resp.interact(Sense::click()).clicked() {
                select_instance(&i.id);
            }
        }
    });
}

/* ---------------- PCL ---------------- */
fn pcl(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let full = ui.max_rect();
    let side = Rect::from_min_size(full.min, Vec2::new(290.0, full.height()));
    ui.painter().rect_filled(side, 0.0, t.side);
    // soft shadow along the panel's right edge, like PCL's
    for k in 0..8 {
        let a = (if t.dark { 40.0 } else { 18.0 }) * (1.0 - k as f32 / 8.0);
        let x = side.right() + k as f32;
        ui.painter().vline(x + 0.5, side.y_range(), Stroke::new(1.0, Color32::from_black_alpha(a as u8)));
    }
    let acc = accounts::selected();
    let inst = app.home.selected_instance();
    let inner = side.shrink2(Vec2::new(24.0, 0.0));
    // account kind pills (centred)
    let kinds = [(ph::SHIELD_CHECK, "正版"), (ph::LINK, "离线"), (ph::GLOBE_SIMPLE, "外置")];
    let cur = app.home.kind_pick.unwrap_or(match acc.as_ref().map(|a| a.kind.as_str()) {
        Some("msa") => 0,
        Some("yggdrasil") => 2,
        _ => 1,
    });
    let font = FontId::proportional(14.5);
    let widths: Vec<f32> = kinds.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), t.text).size().x + 50.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0 * (kinds.len() - 1) as f32;
    let mut x = side.center().x - total / 2.0;
    let py = side.top() + 30.0;
    let mut picked = None;
    for (n, (icon, label)) in kinds.iter().enumerate() {
        let r = Rect::from_min_size(egui::pos2(x, py), Vec2::new(widths[n], 32.0));
        let resp = ui.interact(r, ui.scope_id().with(("pcl-kind", n)), Sense::click());
        let on = n == cur;
        let p = ui.painter();
        if on {
            p.rect_filled(r, 16.0, t.accent);
        } else if resp.hovered() {
            p.rect_filled(r, 16.0, t.accent.gamma_multiply(0.12));
        }
        let fg = if on { Color32::WHITE } else { t.accent };
        p.text(r.left_center() + Vec2::new(19.0, 0.0), Align2::CENTER_CENTER, *icon, FontId::proportional(16.0), fg);
        p.text(r.left_center() + Vec2::new(33.0, 0.0), Align2::LEFT_CENTER, *label, font.clone(), fg);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            picked = Some(n);
        }
        x += widths[n] + 6.0;
    }
    if let Some(n) = picked.filter(|n| *n != cur) {
        let want = ["msa", "offline", "yggdrasil"][n];
        match accounts::list().into_iter().find(|a| a.kind == want) {
            Some(a) => {
                accounts::select(&a.id);
                app.home.kind_pick = None;
            }
            // Offline needs nothing but a name: stay here and let them type it.
            None if n == 1 => app.home.kind_pick = Some(1),
            None => {
                app.accounts.add_kind = n;
                app.accounts.adding = true;
                app.go(Page::Accounts);
            }
        }
    }
    // The pill only overrides while the chosen kind has no account selected.
    if app.home.kind_pick.is_some() && acc.as_ref().map(|a| a.kind == "offline").unwrap_or(false) {
        app.home.kind_pick = None;
    }
    // avatar + name selector
    let mut s = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(inner.left(), side.top() + 110.0), egui::pos2(inner.right(), side.top() + 280.0))));
    s.vertical_centered(|ui| {
        ui.add_space(30.0);
        let r = app.avatar(ui, acc.as_ref(), 64.0);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.go(Page::Accounts);
        }
    });
    let field = Rect::from_min_size(egui::pos2(inner.left(), side.top() + 238.0), Vec2::new(inner.width(), 34.0));
    let caret = Rect::from_min_max(egui::pos2(field.right() - 30.0, field.top()), field.max);
    let fid = ui.scope_id().with("pcl-name");
    let editing = cur == 1 && ui.memory(|m| m.has_focus(fid.with("edit")));
    {
        let p = ui.painter();
        let hovered = ui.rect_contains_pointer(field);
        p.rect_filled(field, 4.0, if t.dark { mix(t.side, Color32::BLACK, 0.2) } else { Color32::WHITE.gamma_multiply(0.85) });
        p.rect_stroke(field, 4.0, Stroke::new(1.0, if hovered || editing { t.accent } else { mix(t.side, t.accent, 0.45) }), egui::StrokeKind::Inside);
    }
    let same_kind = ["msa", "offline", "yggdrasil"][cur];
    let others: Vec<_> = accounts::list().into_iter().filter(|x| x.kind == same_kind).collect();
    let mut go_accounts = false;
    if cur == 1 {
        // Offline (PCL style): the field *is* the player name. Type it, press
        // Enter or click away, and that name is used.
        let st = &mut app.home;
        if !editing {
            st.offline_name = acc.as_ref().filter(|a| a.kind == "offline").map(|a| a.name.clone()).unwrap_or_default();
        }
        let te = egui::TextEdit::singleline(&mut st.offline_name)
            .id(fid.with("edit"))
            .frame(egui::Frame::NONE)
            .hint_text("输入玩家名")
            .char_limit(16)
            .font(FontId::proportional(14.0))
            .align(Align2::LEFT_CENTER);
        let r = ui.put(Rect::from_min_max(field.min + Vec2::new(10.0, 0.0), egui::pos2(caret.left(), field.bottom())), te);
        if r.lost_focus() {
            let name = st.offline_name.trim().to_string();
            let current = acc.as_ref().filter(|a| a.kind == "offline").map(|a| a.name.clone());
            if !name.is_empty() && Some(&name) != current.as_ref() {
                match accounts::add_offline(&name) {
                    Ok(a) => {
                        accounts::select(&a.id);
                        st.kind_pick = None;
                    }
                    Err(e) => core::toast(e.0, super::ToastKind::Error),
                }
            }
        }
    } else {
        let resp = ui.interact(Rect::from_min_max(field.min, egui::pos2(caret.left(), field.bottom())), fid, Sense::click());
        let (text, color) = match acc.as_ref().filter(|a| a.kind == same_kind) {
            Some(a) => (a.name.clone(), t.text),
            None => ((if cur == 0 { "登录正版账户…" } else { "添加外置登录账户…" }).to_string(), t.weak),
        };
        ui.painter().text(field.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(14.0), color);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && others.is_empty() {
            app.accounts.add_kind = cur;
            app.accounts.adding = true;
            go_accounts = true;
        }
    }
    // caret: switch between accounts of this kind, or manage them
    let cresp = ui.interact(caret, fid.with("caret"), Sense::click());
    ui.painter().text(caret.center(), Align2::CENTER_CENTER, ph::CARET_DOWN, FontId::proportional(12.0), if cresp.hovered() { t.accent } else { mix(t.weak, t.accent, 0.4) });
    egui::Popup::menu(&cresp.on_hover_cursor(egui::CursorIcon::PointingHand)).width(field.width()).show(|ui| {
        for x in &others {
            let on = acc.as_ref().map(|a| a.id == x.id).unwrap_or(false);
            if ui.selectable_label(on, &x.name).clicked() {
                accounts::select(&x.id);
            }
        }
        if !others.is_empty() {
            ui.separator();
        }
        if ui.button(format!("{}  管理账户…", ph::USERS)).clicked() {
            go_accounts = true;
        }
    });
    if go_accounts {
        app.go(Page::Accounts);
    }
    // bottom: outlined launch button and the two version buttons
    let bottom = Rect::from_min_max(egui::pos2(inner.left(), side.bottom() - 148.0), egui::pos2(inner.right(), side.bottom() - 24.0));
    let running = inst.as_ref().and_then(|i| running_of(&i.id)).is_some();
    let lr = Rect::from_min_size(bottom.min, Vec2::new(bottom.width(), 66.0));
    let resp = ui.interact(lr, ui.scope_id().with("pcl-launch"), Sense::click());
    let base = if running { t.danger } else { t.accent };
    let fill = if resp.is_pointer_button_down_on() { base.gamma_multiply(0.18) } else if resp.hovered() { base.gamma_multiply(0.09) } else { Color32::TRANSPARENT };
    let p = ui.painter();
    p.rect_filled(lr, 4.0, fill);
    p.rect_stroke(lr, 4.0, Stroke::new(1.0, base), egui::StrokeKind::Inside);
    let label = if inst.is_none() { "下载游戏" } else if running { "结束游戏" } else { "启动游戏" };
    p.text(lr.center() - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, label, FontId::proportional(15.5), base);
    p.text(lr.center() + Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, inst.as_ref().map(|i| i.id.as_str()).unwrap_or("还没有可用的版本"), FontId::proportional(12.0), t.weak);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        launch_or_kill(app, inst.as_ref());
    }
    let w = (bottom.width() - 12.0) / 2.0;
    for (k, label) in ["版本选择", "版本设置"].into_iter().enumerate() {
        let r = Rect::from_min_size(egui::pos2(bottom.left() + k as f32 * (w + 12.0), lr.bottom() + 12.0), Vec2::new(w, 44.0));
        // 版本设置 needs a version; without one it is shown disabled.
        let enabled = k == 0 || inst.is_some();
        let resp = ui.interact(r, ui.scope_id().with(("pcl-ver", k)), if enabled { Sense::click() } else { Sense::hover() });
        let resp = if enabled { resp } else { resp.on_hover_text("还没有可用的版本，先去「下载」安装一个") };
        let col = if resp.hovered() && enabled { t.accent } else { mix(t.text, t.side, if enabled { 0.25 } else { 0.7 }) };
        let p = ui.painter();
        if resp.is_pointer_button_down_on() {
            p.rect_filled(r, 4.0, t.accent.gamma_multiply(0.12));
        }
        p.rect_stroke(r, 4.0, Stroke::new(1.0, col), egui::StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), if !enabled { t.weak } else if resp.hovered() { t.accent } else { t.text });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            match (&inst, k) {
                (Some(i), 1) => app.go(Page::Instance(i.id.clone())),
                _ => app.go(Page::Instances),
            }
        }
    }
    // right content
    let content = Rect::from_min_max(egui::pos2(side.right(), full.top()), full.max);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(content));
    super::scroll_page(&mut c, "pcl-home", |ui| {
        running_card(app, ui);
        tip_card(app, ui);
        recent_card(app, ui);
        quick_links(app, ui);
    });
}

fn quick_links(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    section(ui, &t, "快捷入口", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (icon, label, page, tab) in [
                (ph::CUBE, "安装新版本", Page::Download, 0usize),
                (ph::PUZZLE_PIECE, "下载 Mod", Page::Download, 1),
                (ph::PACKAGE, "整合包", Page::Download, 2),
                (ph::STOREFRONT, "插件商店", Page::Plugins, 0),
                (ph::GLOBE_HEMISPHERE_WEST, "联机大厅", Page::Network, 0),
            ] {
                if ui.add(egui::Button::new(format!("{icon}  {label}")).min_size(Vec2::new(120.0, 34.0))).clicked() {
                    match page {
                        Page::Download => app.download.tab = tab,
                        _ => {}
                    }
                    app.go(page);
                }
            }
        });
    });
}

/* ---------------- HMCL ---------------- */
fn hmcl(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let full = ui.max_rect();
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(full.min, egui::pos2(full.right(), full.bottom() - 90.0))));
    super::scroll_page(&mut c, "hmcl-home", |ui| {
        card(ui, &t, |ui| {
            ui.label(RichText::new("欢迎使用 Open Craft Launcher").size(17.0).strong());
            ui.label(weak(&t, format!("{} · Java 自动管理 · 插件 {} 个", platform::os_display(), crate::plugins::list().len())));
        });
        running_card(app, ui);
        tip_card(app, ui);
    });
    // HMCL's launch button: a raised rectangle, with a narrow version-picker segment
    let inst = app.home.selected_instance();
    let running = inst.as_ref().and_then(|i| running_of(&i.id)).is_some();
    let r = Rect::from_min_size(egui::pos2(full.right() - 262.0, full.bottom() - 84.0), Vec2::new(240.0, 62.0));
    let main = Rect::from_min_max(r.min, egui::pos2(r.right() - 46.0, r.bottom()));
    let side = Rect::from_min_max(egui::pos2(main.right(), r.top()), r.max);
    let resp = ui.interact(main, ui.scope_id().with("hmcl-launch"), Sense::click());
    let sresp = ui.interact(side, ui.scope_id().with("hmcl-launch-menu"), Sense::click());
    let base = if running { t.danger } else { t.accent };
    // material elevation shadow
    for k in 1..=4 {
        ui.painter().rect_filled(r.translate(Vec2::new(0.0, k as f32 * 0.8)).expand(k as f32 * 0.6), 4.0, Color32::from_black_alpha(14));
    }
    ui.painter().rect_filled(r, 3.0, base);
    if resp.hovered() {
        ui.painter().rect_filled(main, egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }, Color32::from_white_alpha(28));
    }
    if sresp.hovered() {
        ui.painter().rect_filled(side, egui::CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }, Color32::from_white_alpha(28));
    }
    ui.painter().vline(side.left(), side.y_range().shrink(12.0), Stroke::new(1.0, Color32::from_white_alpha(90)));
    ui.painter().text(main.center() - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, if inst.is_none() { "安装游戏" } else if running { "结束游戏" } else { "启动游戏" }, FontId::proportional(17.0), Color32::WHITE);
    ui.painter().text(main.center() + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, inst.as_ref().map(|i| i.id.as_str()).unwrap_or("前往下载页"), FontId::proportional(12.0), Color32::from_white_alpha(220));
    ui.painter().text(side.center(), Align2::CENTER_CENTER, ph::LIST, FontId::proportional(20.0), Color32::WHITE);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        launch_or_kill(app, inst.as_ref());
    }
    let mut go_list = false;
    let sresp = sresp.on_hover_text("选择版本");
    egui::Popup::menu(&sresp).width(220.0).show(|ui| {
        for i in app.home.list.clone() {
            let on = inst.as_ref().map(|x| x.id == i.id).unwrap_or(false);
            if ui.selectable_label(on, format!("{}  ·  {}", i.id, i.display_loader())).clicked() {
                select_instance(&i.id);
            }
        }
        ui.separator();
        if ui.button(format!("{}  版本列表…", ph::LIST_BULLETS)).clicked() {
            go_list = true;
        }
    });
    if go_list {
        app.go(Page::Instances);
    }
}

/* ---------------- Prism ---------------- */
fn prism(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let full = ui.max_rect();
    let pc = config::get().prism;
    // news bar along the bottom, like Prism's
    let news_h = if config::get().tips { 30.0 } else { 0.0 };
    let news = Rect::from_min_max(egui::pos2(full.left(), full.bottom() - news_h), full.max);
    let bar_w = 150.0;
    let top = Rect::from_min_max(full.min, egui::pos2(full.right(), news.top()));
    let view = Rect::from_min_max(top.min, egui::pos2(top.right() - bar_w, top.bottom()));
    let bar = Rect::from_min_max(egui::pos2(view.right(), top.top()), top.max);
    ui.painter().rect_filled(view, 0.0, t.panel);
    ui.painter().vline(view.right() - 0.5, view.y_range(), Stroke::new(1.0, t.border));
    if news_h > 0.0 {
        ui.painter().rect_filled(news, 0.0, t.bg);
        ui.painter().hline(news.x_range(), news.top() + 0.5, Stroke::new(1.0, t.border));
        let more = Rect::from_min_size(egui::pos2(news.right() - 92.0, news.top() + 4.0), Vec2::new(86.0, 22.0));
        let resp = ui.interact(more, ui.scope_id().with("prism-news"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(more, 3.0, t.hover);
        }
        let green = Color32::from_rgb(0x2e, 0xb3, 0x50);
        let ic = |c: Color32| super::prism::icon_color(&pc.icons, c, &t);
        ui.painter().text(more.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, ph::CHAT_TEXT, FontId::proportional(14.0), ic(green));
        ui.painter().text(more.left_center() + Vec2::new(28.0, 0.0), Align2::LEFT_CENTER, "下一条", FontId::proportional(12.5), t.text);
        if resp.clicked() {
            app.next_tip();
        }
        let tip = app.current_tip();
        let g = ui.painter().layout_no_wrap(tip.clone(), FontId::proportional(12.5), t.text);
        let cx = (news.left() + more.left()) / 2.0;
        let x0 = (cx - (g.size().x + 20.0) / 2.0).max(news.left() + 8.0);
        ui.painter().text(egui::pos2(x0, news.center().y), Align2::LEFT_CENTER, ph::CHAT_TEXT, FontId::proportional(14.0), ic(green));
        ui.painter().with_clip_rect(Rect::from_min_max(news.min, egui::pos2(more.left() - 6.0, news.bottom()))).galley(egui::pos2(x0 + 20.0, news.center().y - g.size().y / 2.0), g, t.text);
    }
    // background cat, bottom-right of the instance view (Prism's "cat")
    if !pc.cat_hidden {
        let cat = super::prism::cat_image(&pc.cat);
        let area = view.shrink(4.0);
        let a = (pc.cat_opacity as f32 * 2.55).round() as u8;
        match cat {
            Some(path) => {
                let img = egui::Image::new(format!("file://{}", path.display()));
                if let Ok(egui::load::TexturePoll::Ready { texture }) = img.load_for_size(ui.ctx(), area.size()) {
                    let s = texture.size;
                    let scale = (area.width() / s.x).min(area.height() / s.y).min(1.0);
                    let r = Rect::from_min_size(area.max - s * scale, s * scale);
                    ui.painter().image(texture.id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(a));
                }
            }
            None if pc.cat.is_empty() => super::prism::paint_default_cat(ui.painter(), area, &t, pc.cat_opacity),
            None => {}
        }
    }

    // instance view, grouped
    let list = app.home.list.clone();
    let sel = app.home.prism_sel.clone().or_else(|| app.home.selected_instance().map(|i| i.id));
    let mut groups: Vec<(String, Vec<Instance>)> = vec![];
    for i in list {
        let g = if i.settings.group.is_empty() { "未分组".to_string() } else { i.settings.group.clone() };
        match groups.iter_mut().find(|(n, _)| *n == g) {
            Some((_, v)) => v.push(i),
            None => groups.push((g, vec![i])),
        }
    }
    let label_bg = if t.dark { mix(t.panel, Color32::BLACK, 0.45) } else { mix(t.panel, t.text, 0.07) };
    let mut v = ui.new_child(egui::UiBuilder::new().max_rect(view.shrink2(Vec2::new(6.0, 4.0))));
    let mut clicked: Option<(String, bool)> = None;
    let mut ctx_act: Option<(String, PAct)> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut v, |ui| {
        if groups.is_empty() {
            empty_state(ui, &t, ph::CUBE, "没有实例。点击工具栏的「添加实例」安装一个。");
        }
        for (g, items) in &groups {
            let collapsed = app.home.collapsed.contains(g);
            ui.add_space(4.0);
            let (hr, hresp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
            let p = ui.painter();
            p.text(hr.left_center() + Vec2::new(8.0, 0.0), Align2::CENTER_CENTER, if collapsed { ph::CARET_RIGHT } else { ph::CARET_DOWN }, FontId::proportional(13.0), t.weak);
            let gal = p.layout_no_wrap(g.clone(), FontId::proportional(13.0), t.weak);
            let gw = gal.size().x;
            let gp = egui::pos2(hr.left() + 22.0, hr.center().y - gal.size().y / 2.0);
            // faux bold: the group titles are bold in Prism
            p.galley(gp, gal.clone(), t.weak);
            p.galley(gp + Vec2::new(0.6, 0.0), gal, t.weak);
            p.hline((hr.left() + 30.0 + gw)..=(hr.right() - 20.0), hr.center().y, Stroke::new(1.0, mix(t.panel, t.text, 0.15)));
            if hresp.clicked() {
                if collapsed {
                    app.home.collapsed.remove(g);
                } else {
                    app.home.collapsed.insert(g.clone());
                }
            }
            if collapsed {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
                ui.add_space(2.0);
                for i in items {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(102.0, 96.0), Sense::click());
                    let on = sel.as_deref() == Some(&i.id);
                    let tile = Rect::from_center_size(egui::pos2(r.center().x, r.top() + 26.0), Vec2::splat(44.0));
                    let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(tile));
                    instance_tile(&mut tu, &i.loader, 44.0);
                    if running_of(&i.id).is_some() {
                        ui.painter().circle_filled(tile.right_top(), 5.0, t.success);
                    }
                    // the label gets the selection, not the icon
                    let fg = if on { t.accent_text } else { t.text };
                    let mut job = egui::text::LayoutJob::simple(i.id.clone(), FontId::proportional(12.5), fg, r.width() - 8.0);
                    job.wrap.max_rows = 2;
                    job.halign = egui::Align::Center;
                    let gal = ui.painter().layout_job(job);
                    let lr = Rect::from_center_size(egui::pos2(r.center().x, r.top() + 54.0 + gal.size().y / 2.0 + 3.0), Vec2::new(gal.size().x + 10.0, gal.size().y + 6.0));
                    let bg = if on { t.accent } else if resp.hovered() { mix(label_bg, t.accent, 0.25) } else { label_bg };
                    ui.painter().rect_filled(lr, 0.0, bg);
                    ui.painter().galley(egui::pos2(lr.center().x, lr.top() + 3.0), gal, fg);
                    if resp.double_clicked() {
                        clicked = Some((i.id.clone(), true));
                    } else if resp.clicked() || resp.secondary_clicked() {
                        clicked = Some((i.id.clone(), false));
                    }
                    // Right-click menu, like Prism's showInstanceContextMenu:
                    // the instance name as a header, then the instance actions.
                    let running = running_of(&i.id).is_some();
                    resp.context_menu(|ui| {
                        ui.set_min_width(170.0);
                        ui.label(weak(&t, &i.id));
                        ui.separator();
                        for (a, icon, label, enabled) in PRISM_ACTIONS.iter().map(|(a, ic, l)| (*a, *ic, *l, a.enabled(running))) {
                            if a == PAct::Delete {
                                ui.separator();
                            }
                            if ui.add_enabled(enabled, egui::Button::new(format!("{icon}  {label}")).shortcut_text(a.shortcut())).clicked() {
                                ctx_act = Some((i.id.clone(), a));
                                ui.close();
                            }
                        }
                    });
                    resp.on_hover_text(i.display_loader());
                }
            });
        }
    });
    if let Some((id, launch)) = clicked {
        select_instance(&id);
        app.home.prism_sel = Some(id.clone());
        if launch {
            launch_instance(&id, None);
        }
    }
    if let Some((id, a)) = ctx_act {
        if let Some(i) = app.home.list.iter().find(|x| x.id == id).cloned() {
            prism_act(app, &i, a);
        }
        return;
    }

    // right action bar: big icon, name, then flat tool buttons
    let mut bo = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(6.0, 10.0))));
    let inst = sel.and_then(|s| app.home.list.iter().find(|i| i.id == s).cloned());
    let Some(i) = inst else {
        bo.vertical_centered(|ui| ui.label(weak(&t, "未选择实例")));
        return;
    };
    let running = running_of(&i.id);
    let mut act = None;
    // Prism's shortcuts (Ctrl+K kill, Ctrl+G group, Ctrl+I edit) plus Enter / Delete,
    // only when no text field has focus and no dialog is open.
    if app.confirm.is_none() && app.message.is_none() && ui.ctx().memory(|m| m.focused().is_none()) {
        ui.input_mut(|inp| {
            for a in PRISM_ACTIONS.iter().map(|x| x.0) {
                if let Some(k) = a.key() {
                    if a.enabled(running.is_some()) && inp.consume_shortcut(&k) {
                        act = Some(a);
                    }
                }
            }
        });
    }
    let mut prism_menu = app.home.prism_menu.clone();
    // scrolls when the window is too short for every button
    egui::ScrollArea::vertical().id_salt("prism-bar").auto_shrink([false, false]).show(&mut bo, |b| {
        b.vertical_centered(|ui| {
            ui.add_space(4.0);
            instance_tile(ui, &i.loader, 64.0);
            ui.add_space(6.0);
            ui.label(RichText::new(&i.id).size(13.5));
        });
        b.add_space(6.0);
        let w = b.available_width();
        let icons = pc.icons.clone();
        // returns (main clicked, arrow response)
        let tool = |ui: &mut Ui, icon: &str, color: Color32, label: &str, enabled: bool, menu: bool| -> (bool, Option<egui::Response>) {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), if enabled { Sense::click() } else { Sense::hover() });
            let arrow_r = Rect::from_min_max(egui::pos2(r.right() - 20.0, r.top()), r.max);
            let over_arrow = menu && resp.hover_pos().map(|p| arrow_r.contains(p)).unwrap_or(false);
            if enabled && resp.hovered() {
                ui.painter().rect_filled(r, 3.0, t.hover);
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, mix(t.border, t.accent, 0.4)), egui::StrokeKind::Inside);
                if menu {
                    ui.painter().vline(arrow_r.left(), r.y_range().shrink(5.0), Stroke::new(1.0, t.border));
                }
            }
            let fg = if enabled { t.text } else { t.weak.gamma_multiply(0.7) };
            let ic = if enabled { super::prism::icon_color(&icons, color, &t) } else { fg };
            ui.painter().text(r.left_center() + Vec2::new(11.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), ic);
            ui.painter().text(r.left_center() + Vec2::new(24.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), fg);
            if menu {
                ui.painter().text(arrow_r.center(), Align2::CENTER_CENTER, ph::CARET_DOWN, FontId::proportional(11.0), fg);
            }
            let clicked = resp.clicked() && !over_arrow;
            let arrow = if menu && resp.clicked() && over_arrow { Some(resp) } else { None };
            (clicked, arrow)
        };
        let sep = |ui: &mut Ui| {
            ui.add_space(3.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.border));
            ui.add_space(3.0);
        };
        let green = Color32::from_rgb(0x27, 0xae, 0x60);
        let (go, menu) = tool(b, ph::PLAY, green, "启动", running.is_none(), true);
        if go {
            act = Some(PAct::Launch);
        }
        if let Some(m) = menu {
            prism_menu = Some(("launch".into(), m.rect));
        }
        if tool(b, ph::X_SQUARE, t.danger, "终止", running.is_some(), false).0 {
            act = Some(PAct::Kill);
        }
        sep(b);
        if tool(b, ph::NOTE_PENCIL, Color32::from_rgb(0x8e, 0x5c, 0x2e), "编辑", true, false).0 {
            act = Some(PAct::Edit);
        }
        if tool(b, ph::TAG, Color32::from_rgb(0x16, 0xa0, 0x85), "更改分组", true, false).0 {
            act = Some(PAct::Group);
        }
        if tool(b, ph::FOLDER, Color32::from_rgb(0xc0, 0x8a, 0x3e), "文件夹", true, false).0 {
            act = Some(PAct::Folder);
        }
        let (ex, menu) = tool(b, ph::EXPORT, Color32::from_rgb(0x27, 0xae, 0x60), "导出", true, true);
        if ex {
            act = Some(PAct::Export);
        }
        if let Some(m) = menu {
            prism_menu = Some(("export".into(), m.rect));
        }
        if tool(b, ph::PUZZLE_PIECE, Color32::from_rgb(0x9b, 0x59, 0xb6), "模组", true, false).0 {
            act = Some(PAct::Mods);
        }
        if tool(b, ph::ARROWS_CLOCKWISE, Color32::from_rgb(0x29, 0x80, 0xb9), "服务器同步", true, false).0 {
            act = Some(PAct::Sync);
        }
        if tool(b, ph::TERMINAL_WINDOW, Color32::from_rgb(0x5d, 0x6d, 0x7e), "日志", true, false).0 {
            act = Some(PAct::Logs);
        }
        if tool(b, ph::TRASH, t.danger, "删除", running.is_none(), false).0 {
            act = Some(PAct::Delete);
        }
    });
    app.home.prism_menu = prism_menu;
    if let Some(a) = act {
        prism_act(app, &i, a);
    }
    // drop-down menus of the split buttons
    if let Some((which, anchor)) = app.home.prism_menu.clone() {
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("prism-menu")).order(egui::Order::Foreground).pivot(Align2::RIGHT_TOP).fixed_pos(anchor.right_bottom()).show(ui.ctx(), |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.style_mut().visuals.button_frame = false;
                ui.set_min_width(160.0);
                if which == "launch" {
                    if ui.button(format!("{}  启动", ph::PLAY)).clicked() {
                        launch_instance(&i.id, None);
                        close = true;
                    }
                    if ui.button(format!("{}  演示模式启动", ph::PLAY_CIRCLE)).clicked() {
                        super::launch_instance_ex(&i.id, None, true);
                        close = true;
                    }
                    if !i.settings.server.is_empty() && ui.button(format!("{}  启动并进入 {}", ph::GLOBE, i.settings.server)).clicked() {
                        launch_instance(&i.id, Some(i.settings.server.clone()));
                        close = true;
                    }
                } else {
                    if ui.button(format!("{}  启动脚本", ph::TERMINAL)).clicked() {
                        export_script(&i.id);
                        close = true;
                    }
                    if ui.button(format!("{}  打开游戏目录", ph::FOLDER_OPEN)).clicked() {
                        core::paths::open_path(&i.game_dir());
                        close = true;
                    }
                }
            });
        });
        let clicked_elsewhere = ui.input(|x| x.pointer.any_click()) && !area.response.hovered() && !ui.rect_contains_pointer(anchor);
        if close || clicked_elsewhere || ui.input(|x| x.key_pressed(egui::Key::Escape)) {
            app.home.prism_menu = None;
        }
    }
}

/// Instance actions of the Prism layout (tool bar, right-click menu, shortcuts).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PAct {
    Launch,
    Kill,
    Edit,
    Group,
    Folder,
    Export,
    Mods,
    Sync,
    Logs,
    Delete,
}

const PRISM_ACTIONS: &[(PAct, &str, &str)] = &[
    (PAct::Launch, ph::PLAY, "启动"),
    (PAct::Kill, ph::X_SQUARE, "终止"),
    (PAct::Edit, ph::NOTE_PENCIL, "编辑"),
    (PAct::Group, ph::TAG, "更改分组"),
    (PAct::Folder, ph::FOLDER, "文件夹"),
    (PAct::Export, ph::EXPORT, "导出启动脚本"),
    (PAct::Mods, ph::PUZZLE_PIECE, "模组"),
    (PAct::Sync, ph::ARROWS_CLOCKWISE, "服务器同步"),
    (PAct::Logs, ph::TERMINAL_WINDOW, "日志"),
    (PAct::Delete, ph::TRASH, "删除"),
];

impl PAct {
    fn enabled(self, running: bool) -> bool {
        match self {
            PAct::Launch | PAct::Delete => !running,
            PAct::Kill => running,
            _ => true,
        }
    }
    fn key(self) -> Option<egui::KeyboardShortcut> {
        use egui::{Key, KeyboardShortcut as K, Modifiers as M};
        Some(match self {
            PAct::Launch => K::new(M::NONE, Key::Enter),
            PAct::Kill => K::new(M::COMMAND, Key::K),
            PAct::Edit => K::new(M::COMMAND, Key::I),
            PAct::Group => K::new(M::COMMAND, Key::G),
            PAct::Delete => K::new(M::NONE, Key::Delete),
            _ => return None,
        })
    }
    fn shortcut(self) -> String {
        match self {
            PAct::Launch => "Enter".into(),
            PAct::Delete => "Del".into(),
            a => a.key().map(|k| format!("{}+{}", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" }, k.logical_key.name())).unwrap_or_default(),
        }
    }
}

fn prism_act(app: &mut App, i: &Instance, a: PAct) {
    match a {
        PAct::Launch => launch_instance(&i.id, None),
        PAct::Kill => {
            if let Some(p) = running_of(&i.id) {
                p.kill();
            }
        }
        PAct::Edit => app.go(Page::Instance(i.id.clone())),
        PAct::Group => {
            app.instances.group_edit = Some((i.id.clone(), i.settings.group.clone()));
            app.go(Page::Instance(i.id.clone()));
        }
        PAct::Folder => core::paths::open_path(&i.game_dir()),
        PAct::Export => export_script(&i.id),
        PAct::Mods => {
            app.instances.tab = 1;
            app.go(Page::Instance(i.id.clone()));
        }
        PAct::Sync => {
            app.instances.tab = 3;
            app.go(Page::Instance(i.id.clone()));
        }
        PAct::Logs => app.open_logs(running_of(&i.id).map(|p| p.id)),
        PAct::Delete => {
            let id = i.id.clone();
            app.ask("删除实例", &format!("确定删除 {id} 吗？此操作会删除该版本文件夹（包括隔离的存档与模组），无法撤销。"), move |app| {
                match core::instances::delete(&id) {
                    Ok(()) => core::toast("已删除", core::ToastKind::Success),
                    Err(e) => core::toast(e.0, core::ToastKind::Error),
                }
                app.home.dirty = true;
                app.home.prism_sel = None;
            });
        }
    }
}

fn export_script(id: &str) {
    let id = id.to_string();
    let out = core::paths::data().join(format!("launch-{id}.{}", if cfg!(windows) { "bat" } else { "sh" }));
    core::tasks::spawn(format!("导出 {id} 启动脚本"), move |_| {
        core::launch::export_script(&id, &out)?;
        core::toast(format!("已导出到 {}（访问令牌已隐藏）", out.display()), core::ToastKind::Success);
        core::paths::open_path(out.parent().unwrap());
        Ok(())
    });
}

/* ---------------- BakaXL (Metro start screen) ---------------- */
fn baka(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let full = ui.max_rect();
    let pad = 40.0;
    ui.painter().text(egui::pos2(full.left() + pad, full.top() + 44.0), Align2::LEFT_CENTER, "开始", FontId::proportional(40.0), t.text);
    // user tile (top right)
    let acc = accounts::selected();
    let ur = Rect::from_min_size(egui::pos2(full.right() - 230.0, full.top() + 20.0), Vec2::new(200.0, 48.0));
    let resp = ui.interact(ur, ui.scope_id().with("metro-user"), Sense::click());
    let mut uu = ui.new_child(egui::UiBuilder::new().max_rect(ur).layout(egui::Layout::right_to_left(egui::Align::Center)));
    app.avatar(&mut uu, acc.as_ref(), 40.0);
    uu.vertical(|ui| {
        ui.label(RichText::new(acc.as_ref().map(|a| a.name.clone()).unwrap_or("未登录".into())).size(16.0));
        ui.label(weak(&t, acc.as_ref().map(|a| format!("{}账户", a.kind_name())).unwrap_or("点击添加".into())));
    });
    if resp.clicked() {
        app.go(Page::Accounts);
    }

    let inst = app.home.selected_instance();
    let running = inst.as_ref().and_then(|i| running_of(&i.id)).is_some();
    let unit = 124.0;
    let gap = 8.0;
    let origin = egui::pos2(full.left() + pad, full.top() + 96.0);
    let mut tiles: Vec<(f32, f32, f32, f32, Color32, &str, String, String, u32)> = vec![
        // x, y, w, h (in units), color, icon, title, sub, action
        (0.0, 0.0, 2.0, 1.0, if running { t.danger } else { t.accent }, if running { ph::STOP } else { ph::PLAY }, if running { "结束游戏".into() } else { "启动游戏".into() }, inst.as_ref().map(|i| i.id.clone()).unwrap_or("没有版本".into()), 1),
        (2.0, 0.0, 1.0, 1.0, Color32::from_rgb(0x60, 0xa9, 0x17), ph::CUBE, "版本".into(), inst.as_ref().map(|i| i.mc_version.clone()).unwrap_or_default(), 2),
        (0.0, 1.0, 1.0, 1.0, Color32::from_rgb(0xf0, 0x96, 0x09), ph::DOWNLOAD_SIMPLE, "下载".into(), String::new(), 3),
        (1.0, 1.0, 1.0, 1.0, Color32::from_rgb(0xa2, 0x00, 0xff), ph::USER_CIRCLE, "账户".into(), String::new(), 4),
        (2.0, 1.0, 1.0, 1.0, Color32::from_rgb(0x00, 0xab, 0xa9), ph::GLOBE_HEMISPHERE_WEST, "联机".into(), String::new(), 5),
        (3.0, 0.0, 2.0, 1.0, Color32::from_rgb(0x1b, 0x58, 0xb8), ph::LIGHTBULB, "你知道吗".into(), app.current_tip(), 6),
        (3.0, 1.0, 1.0, 1.0, Color32::from_rgb(0xd8, 0x00, 0x73), ph::PUZZLE_PIECE, "插件".into(), String::new(), 7),
        (4.0, 1.0, 1.0, 1.0, Color32::from_rgb(0x64, 0x76, 0x87), ph::GEAR_SIX, "设置".into(), String::new(), 8),
        (0.0, 2.0, 1.0, 1.0, Color32::from_rgb(0x6d, 0x87, 0x64), ph::LIST, "实例管理".into(), String::new(), 9),
        (1.0, 2.0, 1.0, 1.0, Color32::from_rgb(0x87, 0x79, 0x4e), ph::DOTS_THREE_CIRCLE, "更多".into(), String::new(), 10),
        (2.0, 2.0, 0.5, 0.5, Color32::from_rgb(0xe5, 0x14, 0x00), ph::WARNING_OCTAGON, "千万别点".into(), String::new(), 11),
    ];
    for (k, (_, _, title, _)) in crate::plugins::pages().iter().enumerate() {
        let x = 3.0 + (k % 2) as f32;
        let y = 2.0 + (k / 2) as f32;
        tiles.push((x, y, 1.0, 1.0, Color32::from_rgb(0x00, 0x8a, 0x00), ph::PLUG, title.clone(), String::new(), 100 + k as u32));
    }
    let mut action = None;
    for (x, y, w, h, color, icon, title, sub, act) in tiles {
        let r = Rect::from_min_size(origin + Vec2::new(x * (unit + gap), y * (unit + gap)), Vec2::new(w * unit + (w - 1.0).max(0.0) * gap, h * unit + (h - 1.0).max(0.0) * gap));
        let resp = ui.interact(r, ui.scope_id().with(("tile", act)), Sense::click());
        let press = resp.is_pointer_button_down_on();
        let rr = if press { r.shrink(3.0) } else { r };
        ui.painter().rect_filled(rr, 0.0, if resp.hovered() { mix(color, Color32::WHITE, 0.08) } else { color });
        if resp.hovered() {
            ui.painter().rect_stroke(rr, 0.0, Stroke::new(2.0, Color32::from_white_alpha(120)), egui::StrokeKind::Inside);
        }
        if h < 1.0 {
            ui.painter().text(rr.center(), Align2::CENTER_CENTER, icon, FontId::proportional(22.0), Color32::WHITE);
            resp.clone().on_hover_text(&title);
        } else if act == 6 {
            ui.painter().text(rr.left_top() + Vec2::new(12.0, 14.0), Align2::LEFT_TOP, format!("{icon} {title}"), FontId::proportional(13.0), Color32::from_white_alpha(220));
            let galley = ui.painter().layout(sub.clone(), FontId::proportional(14.0), Color32::WHITE, rr.width() - 24.0);
            ui.painter().galley(rr.left_top() + Vec2::new(12.0, 38.0), galley, Color32::WHITE);
        } else {
            ui.painter().text(rr.center() - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, icon, FontId::proportional(if w > 1.0 { 40.0 } else { 34.0 }), Color32::WHITE);
            ui.painter().text(rr.left_bottom() + Vec2::new(10.0, -10.0), Align2::LEFT_BOTTOM, &title, FontId::proportional(14.0), Color32::WHITE);
            if !sub.is_empty() {
                ui.painter().text(rr.right_bottom() + Vec2::new(-10.0, -10.0), Align2::RIGHT_BOTTOM, &sub, FontId::proportional(12.0), Color32::from_white_alpha(200));
            }
        }
        if resp.clicked() {
            action = Some(act);
        }
    }
    // running processes summary under the tiles
    let procs = launch::processes().into_iter().filter(|p| p.running()).count();
    if procs > 0 {
        ui.painter().text(egui::pos2(origin.x, origin.y + 3.0 * (unit + gap) + 10.0), Align2::LEFT_TOP, format!("{}  {} 个游戏正在运行", ph::GAME_CONTROLLER, procs), FontId::proportional(14.0), t.text);
    }
    match action {
        Some(1) => launch_or_kill(app, inst.as_ref()),
        Some(2) => {
            if let Some(i) = &inst {
                app.go(Page::Instance(i.id.clone()))
            } else {
                app.go(Page::Instances)
            }
        }
        Some(3) => app.go(Page::Download),
        Some(4) => app.go(Page::Accounts),
        Some(5) => app.go(Page::Network),
        Some(6) => app.next_tip(),
        Some(7) => app.go(Page::Plugins),
        Some(8) => app.go(Page::Settings),
        Some(9) => app.go(Page::Instances),
        Some(10) => app.go(Page::More),
        Some(11) => super::more::dont_click(app),
        Some(n) if n >= 100 => {
            if let Some((p, id, _, _)) = crate::plugins::pages().into_iter().nth((n - 100) as usize) {
                app.go(Page::Plugin(p, id));
            }
        }
        _ => {}
    }
}
