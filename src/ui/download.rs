//! Download page: game versions (with loaders), Modrinth content, modpacks.

use super::theme::Layout;
use super::widgets::*;
use super::{tabbed, App};
use crate::core::{self, instances, loaders, modrinth, tasks, versions, ToastKind};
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
    open: [bool; 3],
    // modrinth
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
    tabbed(&th, ui, "download", &tabs, &mut tab, |ui, i| {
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
        let cats: [(&str, Vec<&versions::ManifestEntry>); 3] = [
            ("正式版", m.versions.iter().filter(|v| v.kind == "release").collect()),
            ("快照版", m.versions.iter().filter(|v| v.kind == "snapshot").collect()),
            ("远古版", m.versions.iter().filter(|v| v.kind.starts_with("old_")).collect()),
        ];
        // latest card
        card(ui, &t, |ui| {
            ui.label(RichText::new("最新版本").strong());
            ui.horizontal(|ui| {
                for (label, id) in [("正式版", m.latest_release()), ("快照", m.latest_snapshot())] {
                    if let Some(id) = id {
                        if ui.add(egui::Button::new(format!("{}  {label} {id}", ph::CUBE)).min_size(Vec2::new(180.0, 34.0))).clicked() {
                            app.download.picked = Some(id.to_string());
                            app.download.name = id.to_string();
                        }
                    }
                }
            });
        });
        let st = &mut app.download;
        for (ci, (label, list)) in cats.iter().enumerate() {
            let list: Vec<&&versions::ManifestEntry> = list.iter().filter(|v| q.is_empty() || v.id.to_lowercase().contains(&q)).collect();
            if list.is_empty() {
                continue;
            }
            let open = st.open[ci] || !q.is_empty() || ci == 0 && !st.open.iter().any(|o| *o);
            let fold_open = card(ui, &t, |ui| {
                let h = ui.horizontal(|ui| {
                    ui.label(RichText::new(if open { ph::CARET_DOWN } else { ph::CARET_RIGHT }).color(t.weak));
                    ui.label(RichText::new(format!("{label} ({})", list.len())).strong());
                    ui.allocate_space(Vec2::new(ui.available_width(), 1.0));
                });
                let toggled = h.response.interact(egui::Sense::click()).clicked();
                if open {
                    ui.separator();
                    for v in list.iter().take(if q.is_empty() { 300 } else { 1000 }) {
                        let r = ui.horizontal(|ui| {
                            instance_tile(ui, if v.kind == "release" { "vanilla" } else { "optifine" }, 26.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&v.id).strong());
                                ui.label(weak(&t, v.release_time.get(..10).unwrap_or("")));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("安装").clicked()).inner
                        });
                        if r.inner || r.response.interact(egui::Sense::click()).clicked() {
                            st.picked = Some(v.id.clone());
                            st.name = v.id.clone();
                        }
                    }
                }
                toggled
            });
            if fold_open {
                st.open[ci] = !open;
            }
        }
    });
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
    super::scroll_page(ui, "dl-install", |ui| {
        let st = &mut app.download;
        ui.horizontal(|ui| {
            if ui.button(format!("{}  返回", ph::ARROW_LEFT)).clicked() {
                st.picked = None;
            }
            ui.heading(format!("安装 Minecraft {mc}"));
        });
        section(ui, &t, "实例名称", |ui| {
            ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(320.0));
            if !instances::valid_name(&st.name) {
                ui.colored_label(t.danger, "名称不能为空，也不能包含 \\ / : * ? \" < > |");
            } else if core::paths::version_json(&st.name).exists() && st.name != mc {
                ui.colored_label(t.warn, "已存在同名实例");
            }
        });
        section(ui, &t, "模组加载器", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, (id, name, desc)) in loaders::LOADERS.iter().enumerate() {
                    let on = st.loader == i;
                    let (icon, color) = loader_icon(id);
                    let b = egui::Button::new(RichText::new(format!("{icon}  {name}")).color(if on { t.accent_text } else { t.text }))
                        .fill(if on { t.accent } else { egui::Color32::TRANSPARENT })
                        .min_size(Vec2::new(110.0, 34.0));
                    let r = ui.add(b).on_hover_text(*desc);
                    if r.clicked() {
                        st.loader = i;
                        let suffix = if i == 0 { String::new() } else { format!("-{name}") };
                        if st.name.starts_with(&mc) {
                            st.name = format!("{mc}{suffix}");
                        }
                    }
                    let _ = color;
                }
            });
            if st.loader > 0 {
                ui.add_space(4.0);
                if st.loader_versions.busy {
                    spinner_label(ui, "正在获取加载器版本…");
                } else if let Some(e) = st.loader_versions.err() {
                    ui.colored_label(t.danger, format!("获取失败：{e}"));
                } else if let Some(list) = st.loader_versions.ok() {
                    if list.is_empty() {
                        ui.colored_label(t.warn, format!("{} 不支持 Minecraft {mc}", loaders::LOADERS[st.loader].1));
                    } else {
                        let cur = list.get(st.loader_pick).map(|v| format!("{}{}", v.version, if v.stable { "（推荐）" } else { "" })).unwrap_or_default();
                        egui::ComboBox::from_id_salt("loader-ver").selected_text(cur).width(260.0).show_ui(ui, |ui| {
                            for (i, v) in list.iter().enumerate().take(200) {
                                ui.selectable_value(&mut st.loader_pick, i, format!("{}{}", v.version, if v.stable { "（推荐）" } else { "" }));
                            }
                        });
                    }
                }
            }
        });
        let can = instances::valid_name(&st.name) && (st.loader == 0 || st.loader_versions.ok().map(|l| !l.is_empty()).unwrap_or(false));
        ui.add_enabled_ui(can, |ui| {
            if primary(ui, &t, format!("{}  开始安装", ph::DOWNLOAD_SIMPLE)).clicked() {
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
        });
    });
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
    let key = format!("{kind}|{}|{}|{}|{}", st.query, st.only_compatible, target.as_ref().map(|i| i.id.as_str()).unwrap_or(""), st.page);
    if st.query_for != key && !st.results.busy {
        st.query_for = key;
        let q = st.query.clone();
        let (mc, loader) = match (&target, st.only_compatible && kind != "modpack") {
            (Some(i), true) => (Some(i.mc_version.clone()), Some(i.loader.clone())),
            _ => (None, None),
        };
        let off = st.page * 20;
        st.results.start(move || modrinth::search(&q, kind, mc.as_deref(), loader.as_deref(), off).map_err(|e| e.0));
    }
    if st.project.is_some() {
        project_panel(app, ui, kind);
        return;
    }
    super::scroll_page(ui, ("dl-content", kind), |ui| {
        let st = &mut app.download;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(format!("{}  在 Modrinth 上搜索", ph::MAGNIFYING_GLASS)).desired_width(260.0));
            if r.changed() {
                st.page = 0;
            }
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
                st.pversions.start(move || modrinth::project_versions(&id, mc.as_deref(), loader.as_deref()).map_err(|e| e.0));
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
                if ui.button(format!("{}  Modrinth 页面", ph::ARROW_SQUARE_OUT)).clicked() {
                    let _ = open::that_detached(format!("https://modrinth.com/{}/{}", kind, p.slug));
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
                                    let tmp = core::paths::tmp().join(&v.file_name);
                                    task.stage("下载整合包");
                                    core::net::download(&core::net::Download { url: v.file_url.clone(), path: tmp.clone(), sha1: v.sha1.clone(), size: None }, Some(task))?;
                                    let id = modrinth::install_mrpack(&tmp, &name, task)?;
                                    let _ = std::fs::remove_file(&tmp);
                                    let id2 = id.clone();
                                    core::config::update(|c| c.selected_instance = Some(id2));
                                    core::toast(format!("整合包 {id} 安装完成"), ToastKind::Success);
                                    Ok(())
                                });
                            } else if let Some(target) = target.clone() {
                                tasks::spawn(format!("安装 {}", v.name), move |task| {
                                    modrinth::install_into(&target, kind, &v, with_deps, Some(task))?;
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
    }
}
