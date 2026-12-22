//! Download page: game versions (with loaders), Modrinth content, modpacks.

use super::theme::{mix, Layout};
use super::widgets::*;
use super::App;
use crate::core::{self, curseforge, instances, loaders, modrinth, tasks, versions, ToastKind};
use egui::{RichText, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    pub tab: usize,
    filter: usize,
    search: String,
    manifest: Async<versions::Manifest>,
    picked: Option<String>,
    name: String,
    loader: usize,
    loader_versions: Async<Vec<loaders::LoaderVersion>>,
    loader_for: String,
    loader_pick: usize,
    open: [bool; 4],
    // Content sources share one project and version view.
    curse: bool,
    query: String,
    query_for: String,
    results: Async<(Vec<modrinth::Project>, u64)>,
    project: Option<modrinth::Project>,
    pversions: Async<Vec<modrinth::ProjectVersion>>,
    target: Option<String>,
    with_deps: bool,
    only_compatible: bool,
    page: usize,
}

const KINDS: [(&str, &str); 4] = [("mod", "Mod"), ("modpack", "整合包"), ("resourcepack", "资源包"), ("shader", "光影")];

pub fn show(app: &mut App, ui: &mut Ui) {
    let tabs = [(ph::CUBE, "游戏版本"), (ph::PUZZLE_PIECE, "Mod"), (ph::PACKAGE, "整合包"), (ph::PAINT_BRUSH, "资源包"), (ph::SUN, "光影")];
    let mut tab = app.download.tab;
    let th = app.theme.clone();
    super::tabbed_groups(&th, ui, "download", &tabs, &[(0, "Minecraft"), (1, "社区资源")], &mut tab, |ui, i| {
        if i == 0 {
            game_versions(app, ui);
        } else {
            content(app, ui, KINDS[i - 1].0);
        }
    });
    app.download.tab = tab;
}

fn game_versions(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.download;
    st.manifest.poll();
    if st.manifest.idle() {
        st.manifest.start(|| versions::manifest(false).map_err(|e| e.0));
    }
    if st.picked.is_some() {
        install_panel(app, ui);
        return;
    }
    super::scroll_page(ui, "dl-versions", |ui| {
        let st = &mut app.download;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(format!("{}  搜索版本", ph::MAGNIFYING_GLASS)).desired_width(220.0));
            if ui.button(format!("{}  刷新", ph::ARROWS_CLOCKWISE)).clicked() {
                st.manifest.start(|| versions::manifest(true).map_err(|e| e.0));
            }
        });
        if st.manifest.busy {
            spinner_label(ui, "正在获取版本列表…");
            return;
        }
        if let Some(e) = st.manifest.err() {
            ui.colored_label(t.danger, format!("获取版本列表失败：{e}"));
            return;
        }
        let Some(m) = st.manifest.ok().cloned() else { return };
        let q = st.search.trim().to_lowercase();
        let fool = |v: &versions::ManifestEntry| APRIL_FOOLS.contains(&v.id.as_str());
        let cats: [(&str, Vec<&versions::ManifestEntry>); 4] = [
            ("正式版", m.versions.iter().filter(|v| v.kind == "release").collect()),
            ("预览版", m.versions.iter().filter(|v| v.kind == "snapshot" && !fool(v)).collect()),
            ("远古版", m.versions.iter().filter(|v| v.kind.starts_with("old_")).collect()),
            ("愚人节版", m.versions.iter().filter(|v| fool(v)).collect()),
        ];
        // latest card: one row per latest version
        let fmt_time = |s: &str| -> String {
            // 2025-07-17T20:04:00+00:00 -> 2025/07/17 20:04
            let d = s.get(..10).unwrap_or("").replace('-', "/");
            let h = s.get(11..16).unwrap_or("");
            format!("{d} {h}").trim().to_string()
        };
        let mut picked: Option<String> = None;
        card(ui, &t, |ui| {
            ui.label(RichText::new("最新版本").strong().size(15.0));
            ui.add_space(2.0);
            for (what, id, loader) in [("最新正式版", m.latest_release(), "vanilla"), ("最新预览版", m.latest_snapshot(), "snapshot")] {
                let Some(id) = id else { continue };
                let time = m.versions.iter().find(|v| v.id == id).map(|v| fmt_time(&v.release_time)).unwrap_or_default();
                if version_row(ui, &t, loader, id, &format!("{what}，发布于 {time}")) {
                    picked = Some(id.to_string());
                }
            }
        });
        let st = &mut app.download;
        if let Some(id) = picked {
            st.picked = Some(id.clone());
            st.name = id;
        }
        for (ci, (label, list)) in cats.iter().enumerate() {
            let list: Vec<&&versions::ManifestEntry> = list.iter().filter(|v| q.is_empty() || v.id.to_lowercase().contains(&q)).collect();
            if list.is_empty() {
                continue;
            }
            let open = st.open[ci] || !q.is_empty();
            let mut toggled = false;
            let mut pick = None;
            card(ui, &t, |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), egui::Sense::click());
                ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, format!("{label} ({})", list.len()), egui::FontId::proportional(15.0), t.text);
                ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, if open { ph::CARET_UP } else { ph::CARET_DOWN }, egui::FontId::proportional(15.0), if resp.hovered() { t.accent } else { t.text });
                toggled = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                if open {
                    ui.add_space(4.0);
                    for v in list.iter().take(if q.is_empty() { 300 } else { 1000 }) {
                        let loader = if v.kind == "release" { "vanilla" } else if ci == 3 { "fool" } else if v.kind == "snapshot" { "snapshot" } else { "old" };
                        if version_row(ui, &t, loader, &v.id, &fmt_time(&v.release_time)) {
                            pick = Some(v.id.clone());
                        }
                    }
                }
            });
            if toggled {
                st.open[ci] = !open;
            }
            if let Some(id) = pick {
                st.picked = Some(id.clone());
                st.name = id;
            }
        }
    });
}

/// April Fools versions in Mojang's manifest (they are listed as snapshots).
const APRIL_FOOLS: &[&str] = &["15w14a", "1.RV-Pre1", "3D Shareware v1.34", "20w14infinite", "22w13oneblockatatime", "23w13a_or_b", "24w14potato", "25w14craftmine"];

/// A clickable version row: block icon, version, grey subtitle.
fn version_row(ui: &mut Ui, t: &super::theme::Theme, loader: &str, id: &str, sub: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.accent.gamma_multiply(0.08));
    }
    let icon = egui::Rect::from_min_size(egui::pos2(r.left() + 14.0, r.center().y - 15.0), Vec2::splat(30.0));
    let mut iu = ui.new_child(egui::UiBuilder::new().max_rect(icon));
    instance_tile(&mut iu, loader, 30.0);
    ui.painter().text(egui::pos2(icon.right() + 12.0, r.center().y - 9.0), egui::Align2::LEFT_CENTER, id, egui::FontId::proportional(15.0), t.text);
    ui.painter().text(egui::pos2(icon.right() + 12.0, r.center().y + 11.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(12.0), t.weak);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn install_panel(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.download;
    let mc = st.picked.clone().unwrap();
    let loader_id = loaders::LOADERS[st.loader].0;
    let key = format!("{loader_id}|{mc}");
    st.loader_versions.poll();
    if loader_id != "vanilla" && st.loader_for != key {
        st.loader_for = key;
        st.loader_pick = 0;
        let (l, m) = (loader_id.to_string(), mc.clone());
        st.loader_versions.start(move || loaders::versions_for(&l, &m).map_err(|e| e.0));
    }
    let full = ui.max_rect();
    let mut start = false;
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(full.min, egui::pos2(full.right(), full.bottom() - 70.0))));
    super::scroll_page(&mut cu, "dl-install", |ui| {
        let st = &mut app.download;
        ui.horizontal(|ui| {
            if ui.button(format!("{}  返回", ph::ARROW_LEFT)).clicked() {
                st.picked = None;
            }
            ui.label(RichText::new(format!("安装新游戏 - {mc}")).size(17.0));
        });
        // instance name
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("游戏实例名称").size(14.5));
                ui.add_space(10.0);
                ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(280.0).margin(Vec2::new(10.0, 8.0)));
            });
            if !instances::valid_name(&st.name) {
                ui.colored_label(t.danger, "名称不能为空，也不能包含 \\ / : * ? \" < > |");
            } else if core::paths::version_json(&st.name).exists() && st.name != mc {
                ui.colored_label(t.warn, "已存在同名实例");
            }
        });
        // component cards: Minecraft + one per loader
        let gap = 14.0;
        let cols = ((ui.available_width() + gap) / (190.0 + gap)).floor().max(2.0) as usize;
        let cw = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
        let ch = 150.0;
        let n = loaders::LOADERS.len();
        let mut clicked: Option<usize> = None;
        let mut removed = false;
        for row in 0..n.div_ceil(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for col in 0..cols {
                    let i = row * cols + col;
                    if i >= n {
                        break;
                    }
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, ch), egui::Sense::click());
                    let (id, name, desc) = loaders::LOADERS[i];
                    let selectable = i > 0;
                    // card body
                    let radius = match t.layout {
                        Layout::Pcl => 7,
                        Layout::OpenCraft | Layout::Hmcl => 3,
                        Layout::Prism => 2,
                        Layout::Baka => 0,
                    };
                    if matches!(t.layout, Layout::Pcl | Layout::Hmcl) {
                        ui.painter().rect_filled(r.translate(Vec2::new(0.0, 2.0)), radius, egui::Color32::from_black_alpha(if t.dark { 60 } else { 22 }));
                    }
                    ui.painter().rect_filled(r, radius, if selectable && resp.hovered() { mix(t.panel, t.accent, 0.06) } else { t.panel });
                    if t.layout == Layout::Prism {
                        ui.painter().rect_stroke(r, radius, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                    }
                    let on = i == 0 || st.loader == i;
                    if i > 0 && st.loader == i {
                        ui.painter().rect_stroke(r, radius, egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
                    }
                    let icon = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 38.0), Vec2::splat(40.0));
                    let mut iu = ui.new_child(egui::UiBuilder::new().max_rect(icon));
                    instance_tile(&mut iu, if i == 0 { "vanilla" } else { id }, 40.0);
                    let title = if i == 0 { "Minecraft" } else { name };
                    ui.painter().text(egui::pos2(r.center().x, r.top() + 78.0), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(15.0), t.text);
                    let status = if i == 0 {
                        mc.clone()
                    } else if st.loader == i {
                        if st.loader_versions.busy {
                            "正在获取版本…".into()
                        } else if let Some(list) = st.loader_versions.ok() {
                            if list.is_empty() { format!("不支持 {mc}") } else { list.get(st.loader_pick).map(|v| v.version.clone()).unwrap_or_default() }
                        } else {
                            "获取失败".into()
                        }
                    } else if st.loader > 0 {
                        format!("与 {} 不兼容", loaders::LOADERS[st.loader].1)
                    } else {
                        "不安装".into()
                    };
                    let scol = if on { t.text } else { t.weak };
                    ui.painter().text(egui::pos2(r.center().x, r.top() + 100.0), egui::Align2::CENTER_CENTER, status, egui::FontId::proportional(13.5), scol);
                    // bottom actions
                    let ay = r.top() + 128.0;
                    if i > 0 && st.loader == i {
                        // remove + pick version
                        let x_r = egui::Rect::from_center_size(egui::pos2(r.center().x - 22.0, ay), Vec2::splat(26.0));
                        let xr = ui.interact(x_r, ui.scope_id().with(("ld-x", i)), egui::Sense::click()).on_hover_text("不安装");
                        ui.painter().text(x_r.center(), egui::Align2::CENTER_CENTER, ph::X, egui::FontId::proportional(18.0), if xr.hovered() { t.danger } else { t.text });
                        if xr.clicked() {
                            removed = true;
                        }
                        let v_r = egui::Rect::from_center_size(egui::pos2(r.center().x + 22.0, ay), Vec2::splat(26.0));
                        let mut vu = ui.new_child(egui::UiBuilder::new().max_rect(v_r));
                        vu.style_mut().visuals.button_frame = false;
                        if let Some(list) = st.loader_versions.ok().filter(|l| !l.is_empty()) {
                            let vr = egui::containers::menu::MenuButton::new(RichText::new(ph::CLOCK_COUNTER_CLOCKWISE).size(18.0)).ui(&mut vu, |ui| {
                                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                    for (k, v) in list.iter().enumerate().take(300) {
                                        if ui.selectable_label(k == st.loader_pick, format!("{}{}", v.version, if v.stable { "（推荐）" } else { "" })).clicked() {
                                            st.loader_pick = k;
                                        }
                                    }
                                });
                            });
                            vr.0.on_hover_text("选择版本");
                        }
                    } else if selectable && st.loader == 0 {
                        ui.painter().text(egui::pos2(r.center().x, ay), egui::Align2::CENTER_CENTER, ph::ARROW_RIGHT, egui::FontId::proportional(18.0), if resp.hovered() { t.accent } else { t.text });
                    }
                    if selectable && resp.on_hover_text(desc).clicked() {
                        clicked = Some(i);
                    }
                }
            });
            ui.add_space(gap - 10.0);
        }
        if removed {
            st.loader = 0;
            if st.name.starts_with(&mc) {
                st.name = mc.clone();
            }
        } else if let Some(i) = clicked {
            st.loader = i;
            if st.name.starts_with(&mc) {
                st.name = format!("{mc}-{}", loaders::LOADERS[i].1);
            }
        }
        if let Some(e) = st.loader_versions.err().filter(|_| st.loader > 0) {
            ui.colored_label(t.danger, format!("获取加载器版本失败：{e}"));
        }
    });
    // raised install button, bottom-right
    let st = &mut app.download;
    let can = instances::valid_name(&st.name) && (st.loader == 0 || st.loader_versions.ok().map(|l| !l.is_empty()).unwrap_or(false));
    let br = egui::Rect::from_min_size(egui::pos2(full.right() - 150.0, full.bottom() - 60.0), Vec2::new(130.0, 44.0));
    let bresp = ui.interact(br, ui.scope_id().with("dl-install-go"), if can { egui::Sense::click() } else { egui::Sense::hover() });
    if matches!(t.layout, Layout::Pcl | Layout::Hmcl) {
        for k in 1..=3 {
            ui.painter().rect_filled(br.translate(Vec2::new(0.0, k as f32)).expand(k as f32 * 0.5), t.radius, egui::Color32::from_black_alpha(16));
        }
    }
    let fill = if !can { mix(t.accent, t.bg, 0.55) } else if bresp.hovered() { mix(t.accent, egui::Color32::WHITE, 0.1) } else { t.accent };
    ui.painter().rect_filled(br, t.radius, fill);
    ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, "安装", egui::FontId::proportional(16.0), t.accent_text);
    if bresp.on_hover_cursor(if can { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed }).clicked() {
        start = true;
    }
    if start {
        let name = st.name.trim().to_string();
        let loader = loaders::LOADERS[st.loader].0.to_string();
        let lv = st.loader_versions.ok().and_then(|l| l.get(st.loader_pick).cloned());
        let mc2 = mc.clone();
        tasks::spawn(format!("安装 {name}"), move |task| {
            let base = if loader == "vanilla" {
                versions::get_version_json(&mc2)?;
                mc2.clone()
            } else {
                loaders::install_loader(&loader, &mc2, lv.as_ref().ok_or("请选择加载器版本")?, Some(task))?
            };
            let id = instances::create_from(&base, &name)?;
            let v = versions::resolve(&id)?;
            let inst = instances::load(&id).ok_or("实例创建失败")?;
            core::install::install(&v, &inst.game_dir(), Some(task))?;
            let id2 = id.clone();
            crate::core::config::update(|c| c.selected_instance = Some(id2));
            core::toast(format!("{id} 安装完成"), ToastKind::Success);
            Ok(())
        });
        st.picked = None;
        app.home.dirty = true;
    }
}

fn content(app: &mut App, ui: &mut Ui, kind: &'static str) {
    let t = app.theme.clone();
    let st = &mut app.download;
    if st.target.is_none() {
        st.target = app.home.selected_instance().map(|i| i.id);
        st.with_deps = true;
        st.only_compatible = true;
    }
    let target = st.target.clone().and_then(|id| app.home.list.iter().find(|i| i.id == id).cloned());
    st.results.poll();
    st.pversions.poll();
    if st.project.as_ref().is_some_and(|p| p.kind != kind) {
        st.project = None;
        st.pversions = Async::default();
    }
    let curse = st.curse;
    let disabled = curse && !curseforge::available();
    let key = format!("{curse}|{kind}|{}|{}|{}|{}", st.query, st.only_compatible, target.as_ref().map(|i| i.id.as_str()).unwrap_or(""), st.page);
    if st.query_for != key {
        st.results.value = None;
    }
    if !disabled && st.results.idle() {
        st.query_for = key;
        let q = st.query.clone();
        let (mc, loader) = match (&target, st.only_compatible && kind != "modpack") {
            (Some(i), true) => (Some(i.mc_version.clone()), Some(i.loader.clone())),
            _ => (None, None),
        };
        let off = st.page * 20;
        let search = if curse { curseforge::search } else { modrinth::search };
        st.results.start(move || search(&q, kind, mc.as_deref(), loader.as_deref(), off).map_err(|e| e.0));
    }
    if st.project.is_some() {
        project_panel(app, ui, kind);
        return;
    }
    let mut open_import = false;
    super::scroll_page(ui, ("dl-content", kind), |ui| {
        let st = &mut app.download;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut st.curse, false, "Modrinth");
            ui.selectable_value(&mut st.curse, true, "CurseForge");
            let source = if st.curse { "CurseForge" } else { "Modrinth" };
            let r = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(format!("{}  在 {source} 上搜索", ph::MAGNIFYING_GLASS)).desired_width(224.0));
            if r.changed() || st.curse != curse {
                st.page = 0;
                st.results.value = None;
            }
            if kind == "modpack" && ui.button("导入本地整合包").clicked() {
                open_import = true;
            }
        });
        if st.curse != curse {return;}
        if disabled {
            card(ui,&t,|ui| {
                ui.label("在官网搜索，或配置本机 API 密钥以在启动器内浏览、下载和安装。");
                ui.label(weak(&t, "启动前设置环境变量 OCL_CURSEFORGE_API_KEY，密钥仅用于 CurseForge 官方 API。"));
                ui.horizontal_wrapped(|ui| {
                    if primary(ui,&t,"在 CurseForge 搜索").clicked(){
                        let _=open::that_detached(format!("https://www.curseforge.com/minecraft/search?class={}&search={}",curseforge::website(kind),core::net::url_encode(&st.query)));
                    }
                    ui.hyperlink_to("申请 API 密钥","https://console.curseforge.com/");
                });
            });
            return;
        }
        let previous_target = st.target.clone();
        let previous_filter = st.only_compatible;
        ui.horizontal_wrapped(|ui| {
            if kind != "modpack" {
                ui.label("安装到");
                let cur = st.target.clone().unwrap_or("（选择实例）".into());
                egui::ComboBox::from_id_salt("dl-target").selected_text(cur).width(180.0).show_ui(ui, |ui| {
                    for i in &app.home.list {
                        ui.selectable_value(&mut st.target, Some(i.id.clone()), &i.id);
                    }
                });
                ui.checkbox(&mut st.only_compatible, "仅兼容");
            }
        });
        if previous_target != st.target || previous_filter != st.only_compatible {
            st.results.value = None;
            st.page = 0;
            return;
        }
        if st.results.busy {
            spinner_label(ui, "搜索中…");
        }
        if let Some(e) = st.results.err() {
            ui.colored_label(t.danger, format!("搜索失败：{e}"));
        }
        let Some((list, total)) = st.results.ok().cloned() else { return };
        if list.is_empty() {
            empty_state(ui, &t, ph::MAGNIFYING_GLASS, "没有找到结果");
        }
        for p in &list {
            let clicked = card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    match app.images.uri(ui.ctx(), &p.icon_url) {
                        Some(uri) => {
                            ui.add(egui::Image::new(uri).fit_to_exact_size(Vec2::splat(48.0)).corner_radius(6));
                        }
                        None => {
                            instance_tile(ui, "fabric", 48.0);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&p.title).strong().size(15.0));
                            ui.label(weak(&t, format!("by {}", p.author)));
                        });
                        ui.add(egui::Label::new(RichText::new(&p.description).color(t.weak)).truncate());
                        ui.horizontal(|ui| {
                            ui.label(weak(&t, format!("{} {}", ph::DOWNLOAD_SIMPLE, human_count(p.downloads))));
                            for c in p.categories.iter().take(4) {
                                tag(ui, t.accent, c);
                            }
                        });
                    });
                });
                ui.interact(ui.min_rect(), ui.scope_id().with(&p.id), egui::Sense::click()).clicked()
            });
            if clicked {
                let st = &mut app.download;
                st.project = Some(p.clone());
                let id = p.id.clone();
                let (mc, loader) = match (&target, st.only_compatible && kind != "modpack") {
                    (Some(i), true) => (Some(i.mc_version.clone()), if kind == "mod" { Some(i.loader.clone()) } else { None }),
                    _ => (None, None),
                };
                st.pversions.value = None;
                let versions = if curse { curseforge::files } else { modrinth::project_versions };
                st.pversions.start(move || versions(&id, mc.as_deref(), loader.as_deref()).map_err(|e| e.0));
            }
        }
        let st = &mut app.download;
        ui.horizontal(|ui| {
            if st.page > 0 && ui.button("上一页").clicked() {
                st.page -= 1;
            }
            ui.label(weak(&t, format!("第 {} 页 · 共 {} 个结果", st.page + 1, total)));
            if (st.page + 1) * 20 < total as usize && ui.button("下一页").clicked() {
                st.page += 1;
            }
        });
    });
    if open_import {
        super::instances::open_library(app, super::instances::LibraryPage::Pack);
    }
}

fn project_panel(app: &mut App, ui: &mut Ui, kind: &'static str) {
    let t = app.theme.clone();
    let p = app.download.project.clone().unwrap();
    super::scroll_page(ui, ("dl-project", &p.id), |ui| {
        ui.horizontal(|ui| {
            if ui.button(format!("{}  返回", ph::ARROW_LEFT)).clicked() {
                app.download.project = None;
            }
            if let Some(uri) = app.images.uri(ui.ctx(), &p.icon_url) {
                ui.add(egui::Image::new(uri).fit_to_exact_size(Vec2::splat(40.0)).corner_radius(6));
            }
            ui.vertical(|ui| {
                ui.heading(&p.title);
                ui.label(weak(&t, format!("by {} · {} 次下载", p.author, human_count(p.downloads))));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (site,url) = if app.download.curse {
                    ("CurseForge", format!("https://www.curseforge.com/minecraft/{}/{}", curseforge::website(kind),p.slug))
                } else {
                    ("Modrinth",format!("https://modrinth.com/{}/{}", kind, p.slug))
                };
                if ui.button(format!("{}  {site} 页面", ph::ARROW_SQUARE_OUT)).clicked() {
                    let _ = open::that_detached(url);
                }
            });
        });
        card(ui, &t, |ui| {
            ui.add(egui::Label::new(&p.description).wrap());
        });
        let st = &mut app.download;
        if kind == "mod" {
            ui.checkbox(&mut st.with_deps, "同时安装必需的前置模组");
        }
        if st.pversions.busy {
            spinner_label(ui, "正在获取版本…");
        }
        if let Some(e) = st.pversions.err() {
            ui.colored_label(t.danger, e);
        }
        let Some(list) = st.pversions.ok().cloned() else { return };
        if list.is_empty() {
            empty_state(ui, &t, ph::WARNING, "没有与所选实例兼容的版本（可以取消勾选「仅兼容」）");
        }
        let target = st.target.clone();
        let with_deps = st.with_deps;
        let curse = st.curse;
        section(ui, &t, "版本", |ui| {
            for v in list.iter().take(60) {
                ui.horizontal(|ui| {
                    let c = match v.kind.as_str() {
                        "release" => t.success,
                        "beta" => t.warn,
                        _ => t.danger,
                    };
                    tag(ui, c, &v.kind);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&v.name).strong());
                        ui.label(weak(&t, format!("{} · {} · {}", v.game_versions.iter().rev().take(4).cloned().collect::<Vec<_>>().join(", "), v.loaders.join("/"), human_bytes(v.size))));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if kind == "modpack" { "安装为新实例" } else { "安装" };
                        if ui.button(label).clicked() {
                            let v = v.clone();
                            if kind == "modpack" {
                                let name = p.title.clone();
                                tasks::spawn(format!("安装整合包 {name}"), move |task| {
                                    let tmp = core::paths::tmp().join(format!("pack-{:016x}.zip",rand::random::<u64>()));
                                    task.stage("下载整合包");
                                    core::net::download(&core::net::Download { url: v.file_url.clone(), path: tmp.clone(), sha1: v.sha1.clone(), size: None }, Some(task))?;
                                    let result = core::packs::install(&tmp, &name, task);
                                    let _ = std::fs::remove_file(&tmp);
                                    let id = result?;
                                    let id2 = id.clone();
                                    core::config::update(|c| c.selected_instance = Some(id2));
                                    core::toast(format!("整合包 {id} 安装完成"), ToastKind::Success);
                                    Ok(())
                                });
                            } else if let Some(target) = target.clone() {
                                let project = p.id.clone();
                                tasks::spawn(format!("安装 {}", v.name), move |task| {
                                    if curse {
                                        curseforge::install(&target,kind,&project,&v,with_deps,task)?;
                                    } else {
                                        modrinth::install_into(&target, kind, &v, with_deps, Some(task))?;
                                    }
                                    core::toast(format!("已安装到 {target}"), ToastKind::Success);
                                    Ok(())
                                });
                            } else {
                                core::toast("请先选择要安装到的实例", ToastKind::Warn);
                            }
                        }
                    });
                });
                ui.separator();
            }
        });
    });
    let _ = Layout::Pcl;
}

impl State {
    pub fn target_set(&mut self, id: &str) {
        self.target = Some(id.to_string());
        self.with_deps = true;
        self.only_compatible = true;
        self.query_for.clear();
        self.project = None;
        self.pversions = Async::default();
    }
}
