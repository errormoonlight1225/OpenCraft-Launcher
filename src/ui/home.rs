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
    pub dirty: bool,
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
                        app.more.log_proc = Some(p.id);
                        app.more.tab = 2;
                        app.go(Page::More);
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
    ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0, t.border.gamma_multiply(0.6)));
    let mut s = ui.new_child(egui::UiBuilder::new().max_rect(side.shrink2(Vec2::new(22.0, 18.0))));
    let acc = accounts::selected();
    let inst = app.home.selected_instance();
    s.vertical_centered(|ui| {
        ui.add_space(26.0);
        // account kind pills
        let kinds = ["正版", "离线", "外置"];
        let cur = match acc.as_ref().map(|a| a.kind.as_str()) {
            Some("msa") => 0,
            Some("yggdrasil") => 2,
            _ => 1,
        };
        ui.scope(|ui| {
            ui.set_max_width(180.0);
            let n = pills(ui, &t, &kinds, cur);
            if n != cur {
                let want = ["msa", "offline", "yggdrasil"][n];
                match accounts::list().into_iter().find(|a| a.kind == want) {
                    Some(a) => accounts::select(&a.id),
                    None => {
                        app.accounts.add_kind = n;
                        app.accounts.adding = true;
                        app.go(Page::Accounts);
                    }
                }
            }
        });
        ui.add_space(24.0);
        let r = app.avatar(ui, acc.as_ref(), 72.0);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.go(Page::Accounts);
        }
        ui.add_space(8.0);
        ui.label(RichText::new(acc.as_ref().map(|a| a.name.clone()).unwrap_or("未登录".into())).size(18.0));
        // more accounts of this kind
        if let Some(a) = &acc {
            let same: Vec<_> = accounts::list().into_iter().filter(|x| x.kind == a.kind).collect();
            if same.len() > 1 {
                egui::ComboBox::from_id_salt("pcl-acc").selected_text(&a.name).width(170.0).show_ui(ui, |ui| {
                    for x in same {
                        if ui.selectable_label(x.id == a.id, &x.name).clicked() {
                            accounts::select(&x.id);
                        }
                    }
                });
            } else {
                ui.label(weak(&t, format!("{}账户", a.kind_name())));
            }
        } else if ui.link("添加账户").clicked() {
            app.go(Page::Accounts);
        }
    });
    // bottom: launch button and version buttons
    let bottom = Rect::from_min_max(egui::pos2(side.left() + 22.0, side.bottom() - 150.0), egui::pos2(side.right() - 22.0, side.bottom() - 18.0));
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(bottom));
    let running = inst.as_ref().and_then(|i| running_of(&i.id)).is_some();
    let (r, resp) = b.allocate_exact_size(Vec2::new(bottom.width(), 64.0), Sense::click());
    let base = if running { t.danger } else { t.accent };
    let fill = if resp.is_pointer_button_down_on() { mix(base, Color32::BLACK, 0.15) } else if resp.hovered() { mix(base, Color32::WHITE, 0.1) } else { base };
    b.painter().rect_filled(r, 6.0, fill);
    b.painter().rect_stroke(r, 6.0, Stroke::new(1.0, mix(base, Color32::BLACK, 0.12)), egui::StrokeKind::Inside);
    let label = if inst.is_none() { "下载游戏" } else if running { "结束游戏" } else { "启动游戏" };
    b.painter().text(r.center() - Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, label, FontId::proportional(17.0), Color32::WHITE);
    b.painter().text(r.center() + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, inst.as_ref().map(|i| i.id.as_str()).unwrap_or("还没有可用的版本"), FontId::proportional(12.0), Color32::from_white_alpha(210));
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        launch_or_kill(app, inst.as_ref());
    }
    b.add_space(8.0);
    b.horizontal(|ui| {
        let w = (bottom.width() - 8.0) / 2.0;
        if ui.add_sized([w, 32.0], egui::Button::new("版本选择")).clicked() {
            app.go(Page::Instances);
        }
        if ui.add_sized([w, 32.0], egui::Button::new("版本设置")).clicked() {
            if let Some(i) = &inst {
                app.go(Page::Instance(i.id.clone()));
            } else {
                app.go(Page::Instances);
            }
        }
    });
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
                (ph::WARNING_OCTAGON, "千万别点", Page::More, 0),
            ] {
                if ui.add(egui::Button::new(format!("{icon}  {label}")).min_size(Vec2::new(120.0, 34.0))).clicked() {
                    match page {
                        Page::Download => app.download.tab = tab,
                        Page::More => app.more.tab = 0,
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
    // Launch FAB bottom-right
    let inst = app.home.selected_instance();
    let running = inst.as_ref().and_then(|i| running_of(&i.id)).is_some();
    let r = Rect::from_min_size(egui::pos2(full.right() - 250.0, full.bottom() - 80.0), Vec2::new(230.0, 60.0));
    let resp = ui.interact(r, ui.scope_id().with("hmcl-launch"), Sense::click());
    let base = if running { t.danger } else { t.accent };
    ui.painter().rect_filled(r.translate(Vec2::new(0.0, 2.0)), 4.0, Color32::from_black_alpha(40));
    ui.painter().rect_filled(r, 4.0, if resp.hovered() { mix(base, Color32::WHITE, 0.1) } else { base });
    ui.painter().text(r.left_center() + Vec2::new(26.0, 0.0), Align2::CENTER_CENTER, if running { ph::STOP } else { ph::ROCKET_LAUNCH }, FontId::proportional(22.0), Color32::WHITE);
    ui.painter().text(r.left_center() + Vec2::new(48.0, -9.0), Align2::LEFT_CENTER, if inst.is_none() { "安装游戏" } else if running { "结束游戏" } else { "启动游戏" }, FontId::proportional(16.0), Color32::WHITE);
    ui.painter().text(r.left_center() + Vec2::new(48.0, 11.0), Align2::LEFT_CENTER, inst.as_ref().map(|i| i.id.as_str()).unwrap_or("前往下载页"), FontId::proportional(12.0), Color32::from_white_alpha(210));
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        launch_or_kill(app, inst.as_ref());
    }
}

/* ---------------- Prism ---------------- */
fn prism(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let full = ui.max_rect();
    // news bar
    let news = Rect::from_min_size(full.min, Vec2::new(full.width(), 28.0));
    ui.painter().rect_filled(news, 0.0, t.bg);
    ui.painter().hline(news.x_range(), news.bottom() - 0.5, Stroke::new(1.0, t.border));
    if config::get().tips {
        ui.painter().text(news.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, format!("{}  {}", ph::NEWSPAPER, app.current_tip()), FontId::proportional(12.5), t.text);
        let nr = Rect::from_min_size(egui::pos2(news.right() - 80.0, news.top() + 3.0), Vec2::new(72.0, 22.0));
        let resp = ui.interact(nr, ui.scope_id().with("prism-news"), Sense::click());
        ui.painter().text(nr.center(), Align2::CENTER_CENTER, "下一条…", FontId::proportional(12.0), if resp.hovered() { t.accent } else { t.weak });
        if resp.clicked() {
            app.next_tip();
        }
    }
    let bar_w = 190.0;
    let view = Rect::from_min_max(egui::pos2(full.left(), news.bottom()), egui::pos2(full.right() - bar_w, full.bottom()));
    let bar = Rect::from_min_max(egui::pos2(view.right(), news.bottom()), full.max);
    ui.painter().rect_filled(view.shrink(4.0), 2.0, t.panel);
    ui.painter().rect_stroke(view.shrink(4.0), 2.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    // background cat, bottom-right of the instance view (Prism's "cat")
    let pc = config::get().prism;
    if let Some(path) = super::prism::cat_image(&pc.cat) {
        let area = view.shrink(5.0);
        let img = egui::Image::new(format!("file://{}", path.display()));
        if let Ok(egui::load::TexturePoll::Ready { texture }) = img.load_for_size(ui.ctx(), area.size()) {
            let s = texture.size;
            let scale = (area.width() / s.x).min(area.height() / s.y).min(1.0);
            let size = s * scale;
            let r = Rect::from_min_size(area.max - size, size);
            let a = (pc.cat_opacity as f32 * 2.55).round() as u8;
            ui.painter().image(texture.id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(a));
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
    let mut v = ui.new_child(egui::UiBuilder::new().max_rect(view.shrink(6.0)));
    let mut clicked: Option<(String, bool)> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut v, |ui| {
        if groups.is_empty() {
            empty_state(ui, &t, ph::CUBE, "没有实例。点击工具栏的「添加实例」安装一个。");
        }
        for (g, items) in &groups {
            let collapsed = app.home.collapsed.contains(g);
            let hr = ui.horizontal(|ui| {
                ui.label(RichText::new(if collapsed { ph::CARET_RIGHT } else { ph::CARET_DOWN }).color(t.weak));
                ui.label(RichText::new(g).strong());
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.border));
            });
            if hr.response.interact(Sense::click()).clicked() {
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
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for i in items {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(96.0, 92.0), Sense::click());
                    let on = sel.as_deref() == Some(&i.id);
                    if on {
                        ui.painter().rect_filled(r, 2.0, mix(t.panel, t.accent, 0.35));
                        ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 2.0, t.hover);
                    }
                    let tile = Rect::from_center_size(egui::pos2(r.center().x, r.top() + 30.0), Vec2::splat(44.0));
                    let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(tile));
                    instance_tile(&mut tu, &i.loader, 44.0);
                    let name: String = if i.id.chars().count() > 13 { format!("{}…", i.id.chars().take(12).collect::<String>()) } else { i.id.clone() };
                    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, name, FontId::proportional(12.5), t.text);
                    if running_of(&i.id).is_some() {
                        ui.painter().circle_filled(tile.right_top(), 5.0, t.success);
                    }
                    if resp.double_clicked() {
                        clicked = Some((i.id.clone(), true));
                    } else if resp.clicked() {
                        clicked = Some((i.id.clone(), false));
                    }
                    resp.on_hover_text(i.display_loader());
                }
            });
            ui.add_space(6.0);
        }
    });
    if let Some((id, launch)) = clicked {
        select_instance(&id);
        app.home.prism_sel = Some(id.clone());
        if launch {
            launch_instance(&id, None);
        }
    }

    // right action bar
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(8.0, 8.0))));
    let inst = sel.and_then(|s| app.home.list.iter().find(|i| i.id == s).cloned());
    let Some(i) = inst else {
        b.label(weak(&t, "未选择实例"));
        return;
    };
    b.vertical_centered(|ui| {
        instance_tile(ui, &i.loader, 52.0);
        ui.label(RichText::new(&i.id).strong());
        ui.label(weak(&t, i.display_loader()));
    });
    b.add_space(6.0);
    let w = b.available_width();
    let running = running_of(&i.id);
    let btn = |ui: &mut Ui, icon: &str, label: &str, enabled: bool| ui.add_enabled(enabled, egui::Button::new(format!("{icon}  {label}")).min_size(Vec2::new(w, 26.0))).clicked();
    if btn(&mut b, ph::PLAY, "启动", running.is_none()) {
        launch_instance(&i.id, None);
    }
    if btn(&mut b, ph::STOP, "终止", running.is_some()) {
        if let Some(p) = &running {
            p.kill();
        }
    }
    b.separator();
    if btn(&mut b, ph::PENCIL_SIMPLE, "编辑…", true) {
        app.go(Page::Instance(i.id.clone()));
    }
    if btn(&mut b, ph::TAG, "更改分组…", true) {
        app.instances.group_edit = Some((i.id.clone(), i.settings.group.clone()));
        app.go(Page::Instance(i.id.clone()));
    }
    if btn(&mut b, ph::FOLDER, "文件夹", true) {
        core::paths::open_path(&i.game_dir());
    }
    if btn(&mut b, ph::PUZZLE_PIECE, "模组", true) {
        app.instances.tab = 1;
        app.go(Page::Instance(i.id.clone()));
    }
    if btn(&mut b, ph::ARROWS_CLOCKWISE, "服务器同步", true) {
        app.instances.tab = 3;
        app.go(Page::Instance(i.id.clone()));
    }
    if btn(&mut b, ph::TERMINAL_WINDOW, "日志", true) {
        app.more.tab = 2;
        app.go(Page::More);
    }
    b.separator();
    if btn(&mut b, ph::TRASH, "删除", running.is_none()) {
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
