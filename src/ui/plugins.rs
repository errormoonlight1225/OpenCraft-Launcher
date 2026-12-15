//! Plugins: App Store–style store, installed plugins, sources.

use super::theme::{self, mix};
use super::widgets::*;
use super::{tabbed, App, Page};
use crate::core::{self, config, ToastKind};
use crate::plugins::{self as host, sources};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    pub tab: usize,
    store: Async<Vec<sources::Source>>,
    detail: Option<sources::Entry>,
    search: String,
    new_source: String,
    local_path: String,
    installing: Async<String>,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let tabs = [(ph::STOREFRONT, "商店"), (ph::PUZZLE_PIECE, "已安装"), (ph::BROADCAST, "插件源")];
    let mut tab = app.plugins.tab;
    let th = app.theme.clone();
    tabbed(&th, ui, "plugins", &tabs, &mut tab, |ui, i| match i {
        0 => store(app, ui),
        1 => installed(app, ui),
        _ => source_list(app, ui),
    });
    app.plugins.tab = tab;
}

fn installed_version(id: &str) -> Option<String> {
    host::list().iter().find_map(|p| {
        let g = p.lock().unwrap();
        (g.manifest.id == id).then(|| g.manifest.version.clone())
    })
}

fn entry_color(e: &sources::Entry) -> Color32 {
    theme::hex(&e.color).unwrap_or(Color32::from_rgb(0x4a, 0x7b, 0xd0))
}

fn icon(app: &mut App, ui: &mut Ui, e: &sources::Entry, size: f32) {
    match app.images.uri(ui.ctx(), &e.icon) {
        Some(uri) => {
            ui.add(egui::Image::new(uri).fit_to_exact_size(Vec2::splat(size)).corner_radius((size * 0.22) as u8));
        }
        None => {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
            let c = entry_color(e);
            ui.painter().rect_filled(r, size * 0.22, c);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, e.name.chars().next().unwrap_or('?').to_string(), FontId::proportional(size * 0.45), Color32::WHITE);
        }
    }
}

/// "获取" / "打开" / "更新" pill button.
fn get_button(app: &mut App, ui: &mut Ui, e: &sources::Entry) {
    let t = app.theme.clone();
    let inst = installed_version(&e.id);
    let label = match &inst {
        Some(v) if core::platform::compare_versions(&e.version, v) == std::cmp::Ordering::Greater => "更新",
        Some(_) => "已安装",
        None => "获取",
    };
    let busy = app.plugins.installing.busy;
    let b = egui::Button::new(RichText::new(label).strong().color(if label == "已安装" { t.weak } else { t.accent }))
        .fill(mix(t.panel, t.accent, if t.dark { 0.2 } else { 0.1 }))
        .corner_radius(14)
        .min_size(Vec2::new(68.0, 28.0));
    if ui.add_enabled(!busy && label != "已安装", b).clicked() {
        let e2 = e.clone();
        app.plugins.installing.start(move || {
            let id = sources::install(&e2).map_err(|e| e.0)?;
            host::load_all();
            Ok(id)
        });
    }
}

pub(super) fn store(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.plugins;
    st.store.poll();
    if st.installing.poll() {
        match st.installing.value.take() {
            Some(Ok(id)) => core::toast(format!("插件 {id} 已安装并启用"), ToastKind::Success),
            Some(Err(e)) => core::toast(format!("安装失败：{e}"), ToastKind::Error),
            None => {}
        }
    }
    if st.store.idle() {
        st.store.start(|| Ok(sources::load_all()));
    }
    if let Some(e) = st.detail.clone() {
        detail(app, ui, &e);
        return;
    }
    super::scroll_page(ui, "store", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("插件商店").size(24.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(ph::ARROWS_CLOCKWISE).on_hover_text("刷新").clicked() {
                    app.plugins.store.start(|| Ok(sources::load_all()));
                }
                ui.add(egui::TextEdit::singleline(&mut app.plugins.search).hint_text(format!("{}  搜索", ph::MAGNIFYING_GLASS)).desired_width(200.0));
            });
        });
        if app.plugins.store.busy {
            spinner_label(ui, "正在加载插件源…");
            return;
        }
        let Some(srcs) = app.plugins.store.ok().cloned() else { return };
        for s in srcs.iter().filter(|s| s.error.is_some()) {
            ui.colored_label(t.warn, format!("{}  插件源 {} 加载失败：{}", ph::WARNING, s.url, s.error.clone().unwrap_or_default()));
        }
        let all: Vec<sources::Entry> = srcs.iter().flat_map(|s| s.plugins.clone()).collect();
        let q = app.plugins.search.to_lowercase();
        if q.is_empty() {
            // Featured banners
            let featured: Vec<sources::Entry> = srcs.iter().flat_map(|s| s.featured.iter().filter_map(|id| s.plugins.iter().find(|p| &p.id == id).cloned())).collect();
            if !featured.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let w = ((ui.available_width() - 24.0) / 3.0).max(200.0);
                    for e in featured.iter().take(3) {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 150.0), Sense::click());
                        let c = entry_color(e);
                        gradient_diag(ui, r, mix(c, Color32::WHITE, 0.15), mix(c, Color32::BLACK, 0.35));
                        let p = ui.painter();
                        p.text(r.left_top() + Vec2::new(16.0, 14.0), Align2::LEFT_TOP, "精选", FontId::proportional(11.5), Color32::from_white_alpha(200));
                        p.text(r.left_top() + Vec2::new(16.0, 32.0), Align2::LEFT_TOP, &e.name, FontId::proportional(21.0), Color32::WHITE);
                        let sub = if e.subtitle.is_empty() { &e.description } else { &e.subtitle };
                        let g = p.layout(sub.clone(), FontId::proportional(13.0), Color32::from_white_alpha(225), w - 32.0);
                        p.galley(r.left_top() + Vec2::new(16.0, 62.0), g, Color32::WHITE);
                        let mut iu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.left_bottom() + Vec2::new(16.0, -46.0), Vec2::new(36.0, 36.0))));
                        icon(app, &mut iu, e, 34.0);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            app.plugins.detail = Some(e.clone());
                        }
                    }
                });
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new(if q.is_empty() { "全部插件" } else { "搜索结果" }).size(18.0).strong());
        let list: Vec<&sources::Entry> = all.iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q) || e.description.to_lowercase().contains(&q) || e.tags.iter().any(|x| x.contains(&q))).collect();
        if list.is_empty() {
            empty_state(ui, &t, ph::PUZZLE_PIECE, "这里还什么都没有");
        }
        // Two-column app rows like the App Store
        let col_w = ((ui.available_width() - 12.0) / 2.0).max(260.0);
        for row in list.chunks(2) {
            ui.horizontal_top(|ui| {
                for e in row {
                    ui.allocate_ui_with_layout(Vec2::new(col_w, 72.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(col_w);
                        ui.set_min_height(72.0);
                        let resp = ui
                            .horizontal(|ui| {
                                icon(app, ui, e, 56.0);
                                ui.vertical(|ui| {
                                    ui.set_width(col_w - 160.0);
                                    ui.label(RichText::new(&e.name).strong().size(15.0));
                                    let sub = if e.subtitle.is_empty() { &e.description } else { &e.subtitle };
                                    ui.add(egui::Label::new(RichText::new(sub).color(t.weak).size(12.5)).truncate());
                                    ui.label(weak(&t, format!("{} · v{}", e.author, e.version)));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| get_button(app, ui, e));
                            })
                            .response;
                        if resp.interact(Sense::click()).clicked() {
                            app.plugins.detail = Some((*e).clone());
                        }
                    });
                }
            });
            ui.separator();
        }
    });
}

fn detail(app: &mut App, ui: &mut Ui, e: &sources::Entry) {
    let t = app.theme.clone();
    super::scroll_page(ui, ("plugin-detail", &e.id), |ui| {
        if ui.button(format!("{}  商店", ph::CARET_LEFT)).clicked() {
            app.plugins.detail = None;
        }
        ui.horizontal(|ui| {
            icon(app, ui, e, 96.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(&e.name).size(24.0).strong());
                ui.label(RichText::new(if e.subtitle.is_empty() { &e.description } else { &e.subtitle }).color(t.weak));
                ui.add_space(8.0);
                get_button(app, ui, e);
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            for (k, v) in [("版本", e.version.clone()), ("作者", e.author.clone()), ("大小", human_bytes(e.size)), ("来源", e.source.clone())] {
                ui.vertical(|ui| {
                    ui.label(weak(&t, k));
                    ui.label(RichText::new(v).strong());
                });
                ui.add_space(24.0);
            }
        });
        if !e.permissions.is_empty() {
            card(ui, &t, |ui| {
                ui.label(RichText::new(format!("{}  此插件需要的权限", ph::SHIELD_WARNING)).strong().color(t.warn));
                ui.label(weak(&t, "插件以完整权限运行，请只安装你信任的来源。"));
                ui.horizontal_wrapped(|ui| {
                    for p in &e.permissions {
                        let name = match p.as_str() {
                            "network" => "网络访问",
                            "fs" => "读写文件",
                            "exec" => "运行程序",
                            "launch" => "修改启动参数",
                            "ui" => "添加界面",
                            "theme" => "主题",
                            o => o,
                        };
                        tag(ui, t.warn, name);
                    }
                });
            });
        }
        section(ui, &t, "介绍", |ui| {
            ui.add(egui::Label::new(if e.long_description.is_empty() { &e.description } else { &e.long_description }).wrap());
        });
        if !e.changelog.is_empty() {
            section(ui, &t, "新功能", |ui| {
                for c in &e.changelog {
                    ui.label(RichText::new(format!("v{}  {}", c.version, c.date)).strong());
                    for n in &c.notes {
                        ui.label(format!("• {n}"));
                    }
                }
            });
        }
        if !e.homepage.is_empty() {
            ui.hyperlink_to(format!("{}  主页", ph::ARROW_SQUARE_OUT), &e.homepage);
        }
    });
}

pub(super) fn installed(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let list = host::list();
    super::scroll_page(ui, "plugins-installed", |ui| {
        ui.horizontal(|ui| {
            if ui.button(format!("{}  打开插件文件夹", ph::FOLDER)).clicked() {
                core::paths::open_path(&core::paths::plugins());
            }
            if ui.button(format!("{}  重新加载", ph::ARROWS_CLOCKWISE)).clicked() {
                std::thread::spawn(host::load_all);
            }
        });
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label("从本地安装");
                ui.add(egui::TextEdit::singleline(&mut app.plugins.local_path).hint_text(".ocplugin / .zip / 文件夹路径").desired_width(300.0));
                if ui.button("安装").clicked() {
                    let p = std::path::PathBuf::from(app.plugins.local_path.trim().trim_matches('"'));
                    match host::install_local(&p) {
                        Ok(id) => {
                            core::toast(format!("已安装 {id}"), ToastKind::Success);
                            std::thread::spawn(host::load_all);
                            app.plugins.local_path.clear();
                        }
                        Err(e) => core::toast(e.0, ToastKind::Error),
                    }
                }
            });
        });
        if !host::loaded() {
            spinner_label(ui, "插件加载中…");
        }
        if list.is_empty() && host::loaded() {
            empty_state(ui, &t, ph::PUZZLE_PIECE, "还没有安装插件，去商店看看吧");
        }
        let mut reload = false;
        let mut remove = None;
        for p in list {
            let (m, enabled, err, pages, actions) = {
                let g = p.lock().unwrap();
                (g.manifest.clone(), g.enabled, g.error.clone(), g.pages.iter().map(|x| (x.id.clone(), x.title.clone())).collect::<Vec<_>>(), g.actions.len())
            };
            card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    ui.painter().rect_filled(r, 10.0, theme::hex(&m.color).unwrap_or(t.accent));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, ph::PUZZLE_PIECE, FontId::proportional(22.0), Color32::WHITE);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&m.name).strong().size(15.0));
                            ui.label(weak(&t, format!("v{} · {}", m.version, m.author)));
                        });
                        ui.label(RichText::new(&m.description).color(t.weak).size(12.5));
                        if let Some(e) = &err {
                            ui.colored_label(t.danger, format!("加载失败：{e}"));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(ph::TRASH).on_hover_text("卸载").clicked() {
                            remove = Some(m.id.clone());
                        }
                        let mut en = enabled;
                        if ui.checkbox(&mut en, "启用").changed() {
                            host::set_enabled(&m.id, en);
                            reload = true;
                        }
                    });
                });
                if !pages.is_empty() || actions > 0 {
                    ui.horizontal_wrapped(|ui| {
                        for (id, title) in &pages {
                            if ui.button(format!("{}  {title}", ph::APP_WINDOW)).clicked() {
                                app.go(Page::Plugin(m.id.clone(), id.clone()));
                            }
                        }
                        for (pid, title, idx) in host::actions().into_iter().filter(|a| a.0 == m.id) {
                            if ui.button(format!("{}  {title}", ph::LIGHTNING)).clicked() {
                                host::run_action(&pid, idx);
                            }
                        }
                    });
                }
            });
        }
        if let Some(id) = remove {
            app.ask("卸载插件", &format!("确定卸载 {id} 吗？"), move |_| match host::uninstall(&id) {
                Ok(()) => core::toast("已卸载", ToastKind::Success),
                Err(e) => core::toast(e.0, ToastKind::Error),
            });
        }
        if reload {
            std::thread::spawn(host::load_all);
        }
    });
}

pub(super) fn source_list(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let mut c = config::get();
    let before = c.plugin_sources.clone();
    super::scroll_page(ui, "plugin-sources", |ui| {
        ui.label(weak(&t, "插件源是一个静态的 index.json，可以托管在任意网站上。官方源位于 OpenCraft-Launcher 仓库的 plugin-source 目录。"));
        let mut remove = None;
        for (i, s) in c.plugin_sources.iter().enumerate() {
            card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::BROADCAST).size(20.0).color(t.accent));
                    ui.vertical(|ui| {
                        let official = s == config::OFFICIAL_SOURCE;
                        ui.label(RichText::new(if official { "官方源" } else { "第三方源" }).strong());
                        ui.label(weak(&t, s));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(ph::TRASH).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
        }
        if let Some(i) = remove {
            c.plugin_sources.remove(i);
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.plugins.new_source).hint_text("https://example.com/index.json").desired_width(340.0));
            if ui.button("添加").clicked() && app.plugins.new_source.starts_with("http") {
                c.plugin_sources.push(app.plugins.new_source.trim().to_string());
                app.plugins.new_source.clear();
            }
        });
        if !c.plugin_sources.iter().any(|s| s == config::OFFICIAL_SOURCE) && ui.button("恢复官方源").clicked() {
            c.plugin_sources.insert(0, config::OFFICIAL_SOURCE.into());
        }
    });
    if c.plugin_sources != before {
        let s = c.plugin_sources.clone();
        config::update(|x| x.plugin_sources = s);
        app.plugins.store = Async::default();
    }
}
