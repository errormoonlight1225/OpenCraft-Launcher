//! Instance list and per-instance settings (mods, saves, server sync, export).

use super::widgets::*;
use super::{launch_instance, tabbed, App, Page};
use crate::core::{self, instances, launch, sync, tasks, ToastKind};
use egui::{RichText, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum LibraryPage {
    #[default]
    Games,
    Pack,
    Folders,
}

#[derive(Default)]
pub struct State {
    pub(super) section: LibraryPage,
    pub tab: usize,
    pub group_edit: Option<(String, String)>,
    filter: String,
    edit: Option<(String, instances::InstanceSettings)>,
    rename: String,
    sync_url: String,
    manifest_base: String,
    import_picker: Async<Option<String>>,
    import_path: String,
    import_name: String,
    dir_path: String,
    migration: Async<Option<core::migration::Plan>>,
    java_list: Async<Vec<core::java::JavaInfo>>,
}

pub(super) fn handle_pack_drop(app: &mut App, ctx: &egui::Context) {
    let pack = ctx.input(|i| {
        i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mrpack") || e.eq_ignore_ascii_case("zip"))
                && p.is_file()
        })
    });
    if let Some(path) = pack {
        app.instances.import_path = path.display().to_string();
        app.instances.import_name.clear();
        open_library(app, LibraryPage::Pack);
    }
}

pub(super) fn open_library(app: &mut App, section: LibraryPage) {
    app.go(Page::Instances);
    app.instances.section = section;
}

pub fn show_list(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    app.home.tick(app.frame_time);
    let tabs = [(ph::STACK, "我的游戏"), (ph::PACKAGE, "导入整合包"), (ph::FOLDER, "游戏目录与迁移")];
    let sections = [LibraryPage::Games, LibraryPage::Pack, LibraryPage::Folders];
    let mut tab = sections.iter().position(|s| *s == app.instances.section).unwrap_or(0);
    let mut body = |ui: &mut Ui, i: usize| {
        app.instances.section = sections[i];
        super::scroll_page(ui, ("inst-list", i), |ui| match sections[i] {
            LibraryPage::Games => games(app, ui),
            LibraryPage::Pack => import_panel(app, ui),
            LibraryPage::Folders => card(ui, &t, |ui| gamedir_bar(app, ui)),
        });
    };
    if t.layout == super::theme::Layout::OpenCraft {
        super::opencraft::tabs(ui, &t, "library", &tabs, &mut tab, body);
    } else {
        ui.horizontal_wrapped(|ui| {
            for (i, (icon, label)) in tabs.iter().enumerate() {
                ui.selectable_value(&mut tab, i, format!("{icon}  {label}"));
            }
        });
        body(ui, tab);
    }
}

fn import_panel(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    section(ui, &t, "导入整合包", |ui| {
        ui.label(weak(
            &t,
            "拖入 .mrpack 或 CurseForge、MultiMC、Prism 的 .zip 文件。仅安装可信来源的整合包。",
        ));
        let st = &mut app.instances;
        if st.import_picker.poll() {
            if let Some(Ok(Some(path))) = st.import_picker.value.take() {
                st.import_path = path;
                st.import_name.clear();
            }
        }
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 340.).max(180.);
            ui.add(
                egui::TextEdit::singleline(&mut st.import_path)
                    .hint_text("整合包文件路径")
                    .desired_width(width),
            );
            if ui.add_enabled(!st.import_picker.busy, egui::Button::new("浏览…")).clicked() {
                st.import_picker.start(|| {
                    let picked = pollster::block_on(
                        rfd::AsyncFileDialog::new()
                            .set_title("选择整合包")
                            .add_filter("Minecraft 整合包", &["mrpack", "zip"])
                            .pick_file(),
                    );
                    Ok(picked.map(|h| h.path().display().to_string()))
                });
            }
            ui.add(
                egui::TextEdit::singleline(&mut st.import_name)
                    .hint_text("新实例名称（可选）")
                    .desired_width(160.),
            );
            if primary(ui, &t, "导入").clicked() {
                let path = std::path::PathBuf::from(st.import_path.trim().trim_matches('"'));
                import_pack(path, st.import_name.clone());
            }
        });
        if !core::curseforge::available() && app.instances.import_path.to_lowercase().ends_with(".zip") {
            ui.label(weak(&t, "如需从 CurseForge 下载清单文件，请配置 OCL_CURSEFORGE_API_KEY。"));
        }
    });
}

fn games(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let list = app.home.list.clone();
    let selected = app.home.selected_instance().map(|i| i.id);
    ui.horizontal_wrapped(|ui| {
        if primary(ui, &t, format!("{}  安装新版本", ph::PLUS)).clicked() {
            app.download.tab = 0;
            app.go(Page::Download);
        }
        ui.add(
            egui::TextEdit::singleline(&mut app.instances.filter)
                .hint_text(format!("{}  名称、版本或加载器", ph::MAGNIFYING_GLASS))
                .desired_width(197.0),
        );
        if !app.instances.filter.is_empty() && ui.button("清除").clicked() {
            app.instances.filter.clear();
        }
        if ui.button(ph::ARROWS_CLOCKWISE).on_hover_text("刷新游戏库").clicked() {
            app.home.dirty = true;
        }
        if ui
            .button(format!("{}  打开目录", ph::FOLDER_OPEN))
            .on_hover_text("打开 versions 文件夹")
            .clicked()
        {
            core::paths::open_path(&core::paths::versions());
        }
    });
    let query = app.instances.filter.trim().to_lowercase();
    let mut found = false;
    for i in &list {
        if !query.is_empty() && !format!("{} {}", i.id, i.display_loader()).to_lowercase().contains(&query) {
            continue;
        }
        found = true;
        let current = selected.as_deref() == Some(&i.id);
        let mut select = false;
        let mut edit = false;
        let mut launch = false;
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                instance_tile(ui, &i.loader, 40.0);
                let width = (ui.available_width() - 270.).max(100.);
                let label = ui
                    .allocate_ui_with_layout(Vec2::new(width, 46.), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        let title = if i.settings.group.is_empty() {
                            i.id.clone()
                        } else {
                            format!("{}  ·  {}", i.id, i.settings.group)
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .strong()
                                    .size(15.)
                                    .color(if current { t.accent } else { t.text }),
                            )
                            .truncate(),
                        );
                        let detail = format!(
                            "{}  ·  游玩 {}  ·  上次 {}",
                            i.display_loader(),
                            human_duration(i.settings.play_time),
                            human_ago(i.settings.last_played)
                        );
                        ui.add(egui::Label::new(weak(&t, detail)).truncate());
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                edit = label.on_hover_text(format!("管理 {}", i.id)).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if super::home::running_of(&i.id).is_some() {
                        tag(ui, t.success, "运行中");
                    } else if super::launch_pending(&i.id) {
                        spinner_label(ui, "启动中");
                    } else {
                        launch = primary(ui, &t, format!("{} 启动", ph::PLAY)).clicked();
                    }
                    edit |= ui.button("管理").on_hover_text("模组、存档与版本设置").clicked();
                    if ui.button(ph::FOLDER).on_hover_text("打开游戏文件夹").clicked() {
                        core::paths::open_path(&i.game_dir());
                    }
                    if current {
                        tag(ui, t.accent, "当前");
                    } else {
                        select = ui.button("选用").on_hover_text("设为首页使用的版本").clicked();
                    }
                });
            });
        });
        if select || launch {
            super::home::select_instance(&i.id);
        }
        if launch {
            if core::accounts::list().is_empty() {
                core::toast("请先添加一个账户", ToastKind::Warn);
                app.go(Page::Accounts);
            } else if super::home::running_of(&i.id).is_none() && !super::launch_pending(&i.id) {
                launch_instance(&i.id, None);
            }
        } else if edit {
            app.instances.tab = 0;
            app.go(Page::Instance(i.id.clone()));
        }
    }
    if !found {
        if list.is_empty() {
            empty_state(ui, &t, ph::CUBE, "还没有游戏版本，可以安装或导入已有游戏");
            ui.horizontal_wrapped(|ui| {
                if ui.button("从 HMCL / PCL CE 迁移").clicked() {
                    app.instances.section = LibraryPage::Folders;
                }
                if ui.button("导入整合包").clicked() {
                    app.instances.section = LibraryPage::Pack;
                }
            });
        } else {
            empty_state(ui, &t, ph::MAGNIFYING_GLASS, "没有匹配的版本");
        }
    }
}

pub fn add_gamedir(app: &mut App, p: &std::path::Path) {
    match core::gamedirs::add(p) {
        Ok(d) => {
            app.home.dirty = true;
            super::cache::invalidate();
            core::toast(format!("已添加并切换到游戏文件夹：{}", d.display()), ToastKind::Success);
        }
        Err(e) => core::toast(e, ToastKind::Error),
    }
}

/// 游戏文件夹: switch between `.minecraft` folders, add one (picker, typed
/// path or a folder dropped on the window), remove a user-added one.
pub fn gamedir_bar(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let dirs = core::gamedirs::all();
    let cur = dirs.iter().find(|d| core::gamedirs::is_current(&d.path)).cloned();
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{}  游戏文件夹", ph::FOLDER_SIMPLE));
        let text = cur.as_ref().map(|d| d.name.clone()).unwrap_or_default();
        let mut pick = None;
        egui::ComboBox::from_id_salt("gamedir").selected_text(text).width(220.0).show_ui(ui, |ui| {
            for d in &dirs {
                let on = cur.as_ref() == Some(d);
                if ui.selectable_label(on, &d.name).on_hover_text(d.path.display().to_string()).clicked() && !on {
                    pick = Some(d.path.clone());
                }
            }
        });
        if let Some(p) = pick {
            core::gamedirs::select(&p);
            app.home.dirty = true;
            super::cache::invalidate();
        }
        if ui.button(format!("{}  添加文件夹…", ph::FOLDER_PLUS)).on_hover_text("选择一个 .minecraft 文件夹，或者包含 .minecraft 的文件夹（PCL / HMCL 的便携目录）。也可以直接把文件夹拖进窗口").clicked() {
            core::gamedirs::pick_and_add();
        }
        if ui.button(format!("{}  打开", ph::FOLDER_OPEN)).clicked() {
            core::paths::open_path(&core::paths::ensure(core::paths::game()));
        }
        if let Some(d) = cur.as_ref().filter(|d| d.custom) {
            if ui.button(format!("{}  从列表移除", ph::X)).on_hover_text("只从列表中移除，不会删除文件").clicked() {
                core::gamedirs::remove(&d.path);
                app.home.dirty = true;
                super::cache::invalidate();
            }
        }
    });
    if let Some(d) = &cur {
        ui.label(weak(&t, d.path.display().to_string()));
    }
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut app.instances.dir_path).hint_text("或输入文件夹路径").desired_width(320.0));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("添加").clicked() || enter) && !app.instances.dir_path.trim().is_empty() {
            let p = std::path::PathBuf::from(app.instances.dir_path.trim().trim_matches('"'));
            add_gamedir(app, &p);
            app.instances.dir_path.clear();
        }
    });
    ui.separator();
    let st = &mut app.instances;
    st.migration.poll();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("从 PCL CE / HMCL 迁移").strong());
        if ui.add_enabled(!st.migration.busy, egui::Button::new("选择目录并预览…")).clicked() {
            st.migration.value = None;
            st.migration.start(|| {
                let selected = pollster::block_on(rfd::AsyncFileDialog::new()
                    .set_title("选择原启动器目录或 .minecraft").pick_folder());
                let Some(selected) = selected else { return Ok(None) };
                core::migration::scan(selected.path()).map(Some).map_err(|e| e.0)
            });
        }
        if !st.dir_path.trim().is_empty() && !st.migration.busy && ui.button("预览上方路径").clicked() {
            let path = std::path::PathBuf::from(st.dir_path.trim().trim_matches('"'));
            st.migration.value = None;
            st.migration.start(move || core::migration::scan(&path).map(Some).map_err(|e| e.0));
        }
    });
    ui.label(weak(&t, "复制版本、存档、模组、资源包、服务器列表与游戏设置到新目录，保留原文件。也可先在上方输入路径。"));
    if st.migration.busy { spinner_label(ui, "正在读取游戏目录…"); }
    if let Some(err) = st.migration.err() { ui.colored_label(t.danger, err); }
    if let Some(Some(plan)) = st.migration.ok() {
        ui.label(format!("{}  ·  {} 个版本  ·  {} 个文件  ·  {:.1} MiB", plan.source.display(), plan.versions.len(), plan.files.len(), plan.bytes as f64 / 1048576.));
        ui.label(weak(&t, format!("完成后切换到 {} 下的新目录。账号需重新登录。请先退出游戏，只导入可信版本，模组配置可能含私人信息。", core::paths::data().join("imports").display())));
        ui.collapsing(format!("查看版本和跳过项（{}）", plan.skipped.len()), |ui| {
            ui.label(plan.versions.join(" · "));
            ui.label(weak(&t, "跳过登录文件、链接、缓存及无法转换的启动器配置。"));
            egui::ScrollArea::vertical().max_height(110.).show_rows(ui, 18., plan.skipped.len(), |ui, range| {
                for i in range { ui.label(plan.skipped[i].display().to_string()); }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if primary(ui, &t, "复制并导入").clicked() {
                if let Some(Ok(Some(plan))) = st.migration.value.take() {
                    tasks::spawn("导入 PCL CE / HMCL 游戏数据", move |task| {
                        let n = plan.versions.len();
                        task.stage("复制文件");
                        let dest = plan.import(task)?;
                        core::toast(format!("已导入 {n} 个版本，已切换到 {}", dest.display()), ToastKind::Success);
                        Ok(())
                    });
                }
            }
            if ui.button("取消").clicked() { st.migration.value = None; }
        });
    }
}

fn import_pack(p: std::path::PathBuf, name: String) {
    if !p.is_file() {
        core::toast("文件不存在", ToastKind::Error);
        return;
    }
    tasks::spawn("导入整合包", move |task| {
        let id = core::packs::install(&p, &name, task)?;
        core::config::update(|c| c.selected_instance = Some(id.clone()));
        core::toast(format!("整合包 {id} 导入完成"), ToastKind::Success);
        Ok(())
    });
}

pub fn show_detail(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(inst) = super::cache::get(&format!("inst:{id}"), || instances::load(id)) else {
        ui.label("实例不存在");
        if ui.button("返回").clicked() {
            app.go(Page::Instances);
        }
        return;
    };
    if app.instances.edit.as_ref().map(|(i, _)| i != id).unwrap_or(true) {
        app.instances.edit = Some((id.to_string(), inst.settings.clone()));
        app.instances.rename = id.to_string();
        app.instances.sync_url = inst.settings.sync_url.clone();
    }
    if let Some((gid, g)) = app.instances.group_edit.clone() {
        if gid == id {
            if let Some((_, s)) = app.instances.edit.as_mut() {
                s.group = g;
            }
            app.instances.group_edit = None;
            app.instances.tab = 0;
        }
    }
    let tabs = [(ph::SLIDERS, "概览与设置"), (ph::PUZZLE_PIECE, "模组"), (ph::GLOBE, "存档"), (ph::ARROWS_CLOCKWISE, "服务器同步"), (ph::EXPORT, "导出与高级")];
    let mut tab = app.instances.tab;
    let th = app.theme.clone();
    tabbed(&th, ui, "inst", &tabs, &mut tab, |ui, i| match i {
        0 => overview(app, ui, &inst),
        1 => mods(app, ui, &inst),
        2 => saves(app, ui, &inst),
        3 => server_sync(app, ui, &inst),
        _ => advanced(app, ui, &inst),
    });
    app.instances.tab = tab;
}

fn overview(app: &mut App, ui: &mut Ui, inst: &instances::Instance) {
    let t = app.theme.clone();
    app.instances.java_list.poll();
    super::scroll_page(ui, ("inst-ov", &inst.id), |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                instance_tile(ui, &inst.loader, 56.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&inst.id).size(18.0).strong());
                    ui.label(weak(&t, inst.display_loader()));
                    ui.label(weak(&t, format!("游玩 {} · 上次 {}", human_duration(inst.settings.play_time), human_ago(inst.settings.last_played))));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, &t, format!("{}  启动", ph::PLAY)).clicked() {
                        launch_instance(&inst.id, None);
                    }
                    if ui.button(format!("{}  文件夹", ph::FOLDER)).clicked() {
                        core::paths::open_path(&inst.game_dir());
                    }
                });
            });
        });
        let Some((_, s)) = app.instances.edit.as_mut() else { return };
        let mut save = false;
        section(ui, &t, "基本", |ui| {
            form_row(ui, "名称", |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.instances.rename).desired_width(220.0));
                if app.instances.rename != inst.id && ui.button("重命名").clicked() {
                    match instances::rename(&inst.id, app.instances.rename.trim()) {
                        Ok(()) => {
                            let n = app.instances.rename.trim().to_string();
                            core::config::update(|c| {
                                if c.selected_instance.as_deref() == Some(&inst.id) {
                                    c.selected_instance = Some(n.clone())
                                }
                            });
                            app.home.dirty = true;
                            app.page = Page::Instance(n);
                        }
                        Err(e) => core::toast(e.0, ToastKind::Error),
                    }
                }
            });
            form_row(ui, "分组", |ui| {
                save |= ui.add(egui::TextEdit::singleline(&mut s.group).hint_text("未分组").desired_width(220.0)).lost_focus();
            });
            form_row(ui, "版本隔离", |ui| {
                let mut v = inst.isolated();
                if ui.checkbox(&mut v, "存档、模组、配置保存在版本文件夹内").changed() {
                    s.isolation = Some(v);
                    save = true;
                }
            });
            form_row(ui, "自动进服", |ui| {
                save |= ui.add(egui::TextEdit::singleline(&mut s.server).hint_text("mc.example.com:25565").desired_width(220.0)).lost_focus();
            });
        });
        section(ui, &t, "游戏 Java 与内存（留空则使用全局设置）", |ui| {
            form_row(ui, "Java", |ui| {
                save |= ui.add(egui::TextEdit::singleline(&mut s.java_path).hint_text("自动选择").desired_width(300.0)).lost_focus();
                let jl = &mut app.instances.java_list;
                if ui.button("检测").clicked() {
                    jl.start(|| Ok(core::java::detect()));
                }
            });
            if let Some(list) = app.instances.java_list.ok() {
                for j in list {
                    if ui.selectable_label(s.java_path == j.path.display().to_string(), format!("Java {} ({}, {}) {}", j.major, j.arch, j.vendor, j.path.display())).clicked() {
                        s.java_path = j.path.display().to_string();
                        save = true;
                    }
                }
            }
            form_row(ui, "最大内存", |ui| {
                let mut m = s.memory_mb as f32;
                let max = core::platform::total_memory_mb() as f32;
                if ui.add(egui::Slider::new(&mut m, 0.0..=max.max(2048.0)).step_by(256.0).custom_formatter(|v, _| if v == 0.0 { "跟随全局".into() } else { format!("{v:.0} MB") })).drag_stopped() {
                    save = true;
                }
                s.memory_mb = m as u32;
            });
            form_row(ui, "JVM 参数", |ui| {
                save |= ui.add(egui::TextEdit::singleline(&mut s.jvm_args).desired_width(360.0)).lost_focus();
            });
            form_row(ui, "游戏参数", |ui| {
                save |= ui.add(egui::TextEdit::singleline(&mut s.game_args).desired_width(360.0)).lost_focus();
            });
            form_row(ui, "窗口大小", |ui| {
                save |= ui.add(egui::DragValue::new(&mut s.width).range(0..=7680).prefix("宽 ")).lost_focus();
                save |= ui.add(egui::DragValue::new(&mut s.height).range(0..=4320).prefix("高 ")).lost_focus();
                ui.label(weak(&t, "0 = 跟随全局"));
            });
        });
        section(ui, &t, "备注", |ui| {
            save |= ui.add(egui::TextEdit::multiline(&mut s.notes).desired_rows(3).desired_width(f32::INFINITY)).lost_focus();
        });
        if save || ui.button(format!("{}  保存", ph::FLOPPY_DISK)).clicked() {
            let s2 = s.clone();
            let _ = instances::update(&inst.id, |x| {
                let (pt, lp, ls) = (x.play_time, x.last_played, x.last_sync);
                *x = s2;
                x.play_time = pt;
                x.last_played = lp;
                x.last_sync = ls;
            });
            app.home.dirty = true;
        }
    });
}

fn mods(app: &mut App, ui: &mut Ui, inst: &instances::Instance) {
    let t = app.theme.clone();
    let list = super::cache::get(&format!("mods:{}", inst.id), || instances::list_mods(inst));
    super::scroll_page(ui, ("inst-mods", &inst.id), |ui| {
        ui.horizontal(|ui| {
            if ui.button(format!("{}  打开 mods 文件夹", ph::FOLDER)).clicked() {
                core::paths::open_path(&inst.mods_dir());
            }
            if ui.button(format!("{}  下载模组", ph::DOWNLOAD_SIMPLE)).clicked() {
                app.download.tab = 1;
                app.download.target_set(&inst.id);
                app.go(Page::Download);
            }
            ui.label(weak(&t, format!("{} 个文件，{} 个已启用", list.len(), list.iter().filter(|m| m.enabled).count())));
        });
        if inst.loader == "vanilla" {
            ui.colored_label(t.warn, "这是原版实例，模组不会被加载。请安装 Fabric / Forge 等加载器。");
        }
        if list.is_empty() {
            empty_state(ui, &t, ph::PUZZLE_PIECE, "没有模组");
            return;
        }
        let mut delete: Option<String> = None;
        card(ui, &t, |ui| {
            for m in &list {
                ui.horizontal(|ui| {
                    let mut on = m.enabled;
                    if ui.checkbox(&mut on, "").changed() {
                        if let Err(e) = instances::toggle_mod(inst, m) {
                            core::toast(e.0, ToastKind::Error);
                        }
                        super::cache::invalidate();
                    }
                    let name = m.file.trim_end_matches(".disabled");
                    ui.label(if m.enabled { RichText::new(name) } else { RichText::new(name).strikethrough().color(t.weak) });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(ph::TRASH).on_hover_text("删除").clicked() {
                            delete = Some(m.file.clone());
                        }
                        ui.label(weak(&t, human_bytes(m.size)));
                    });
                });
            }
        });
        if let Some(file) = delete {
            let path = inst.mods_dir().join(&file);
            let name = file.trim_end_matches(".disabled").to_string();
            app.ask("删除模组", &format!("确定删除 {name} 吗？文件会被直接删除，无法撤销。\n只是暂时不用的话，取消勾选即可停用。"), move |_| {
                match std::fs::remove_file(&path) {
                    Ok(()) => core::toast(format!("已删除 {name}"), ToastKind::Success),
                    Err(e) => core::toast(format!("删除失败：{e}"), ToastKind::Error),
                }
            });
        }
    });
}

fn saves(app: &mut App, ui: &mut Ui, inst: &instances::Instance) {
    let t = app.theme.clone();
    let list = super::cache::get(&format!("saves:{}", inst.id), || instances::list_saves(inst));
    super::scroll_page(ui, ("inst-saves", &inst.id), |ui| {
        if ui.button(format!("{}  打开 saves 文件夹", ph::FOLDER)).clicked() {
            core::paths::open_path(&inst.game_dir().join("saves"));
        }
        if list.is_empty() {
            empty_state(ui, &t, ph::GLOBE, "还没有存档");
        }
        for s in list {
            card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::GLOBE_HEMISPHERE_EAST).size(22.0).color(t.success));
                    ui.label(RichText::new(&s).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("备份").clicked() {
                            let src = inst.game_dir().join("saves").join(&s);
                            let dst = inst.game_dir().join("backups").join(format!("{s}-{}.zip", core::platform::now_ms() / 1000));
                            tasks::spawn(format!("备份 {s}"), move |_| {
                                zip_dir(&src, &dst)?;
                                core::toast(format!("已备份到 {}", dst.display()), ToastKind::Success);
                                Ok(())
                            });
                        }
                        if ui.button("打开").clicked() {
                            core::paths::open_path(&inst.game_dir().join("saves").join(&s));
                        }
                    });
                });
            });
        }
    });
}

pub fn zip_dir(src: &std::path::Path, dst: &std::path::Path) -> core::Result<()> {
    std::fs::create_dir_all(dst.parent().unwrap())?;
    let f = std::fs::File::create(dst)?;
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    fn walk(z: &mut zip::ZipWriter<std::fs::File>, root: &std::path::Path, d: &std::path::Path, opts: zip::write::SimpleFileOptions) -> core::Result<()> {
        for e in std::fs::read_dir(d)?.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                walk(z, root, &p, opts)?;
            } else {
                z.start_file(rel, opts)?;
                std::io::copy(&mut std::fs::File::open(&p)?, z)?;
            }
        }
        Ok(())
    }
    walk(&mut z, src.parent().unwrap_or(src), src, opts)?;
    z.finish()?;
    Ok(())
}

fn server_sync(app: &mut App, ui: &mut Ui, inst: &instances::Instance) {
    let t = app.theme.clone();
    super::scroll_page(ui, ("inst-sync", &inst.id), |ui| {
        section(ui, &t, "订阅服务器模组清单", |ui| {
            ui.label(weak(&t, "填入服务器提供的同步清单（opencraft-sync.json）或 .mrpack 地址。每次启动前会自动同步：下载缺少的文件、删除服务器移除的文件，并禁用服务器未提供的模组。"));
            ui.add(egui::TextEdit::singleline(&mut app.instances.sync_url).hint_text("https://example.com/pack/opencraft-sync.json").desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if primary(ui, &t, "保存并立即同步").clicked() {
                    let url = app.instances.sync_url.trim().to_string();
                    let id = inst.id.clone();
                    let _ = instances::update(&id, |s| s.sync_url = url.clone());
                    tasks::spawn(format!("同步 {id}"), move |task| {
                        let r = sync::sync_instance(&id, None, Some(task))?;
                        core::toast(format!("{}：新增 {}，删除 {}，禁用 {}{}", r.name, r.downloaded, r.removed, r.disabled, r.message.map(|m| format!("\n{m}")).unwrap_or_default()), ToastKind::Success);
                        Ok(())
                    });
                }
                if !inst.settings.sync_url.is_empty() && ui.button("取消订阅").clicked() {
                    let _ = instances::update(&inst.id, |s| s.sync_url.clear());
                    app.instances.sync_url.clear();
                }
            });
            if inst.settings.last_sync > 0 {
                ui.label(weak(&t, format!("上次同步：{}", human_ago(inst.settings.last_sync))));
            }
        });
        section(ui, &t, "服主工具：从此实例生成清单", |ui| {
            ui.label(weak(&t, "扫描 mods 与 config 文件夹生成 opencraft-sync.json。把它和文件一起上传到静态托管，然后把清单地址发给玩家。"));
            form_row(ui, "文件基础地址", |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.instances.manifest_base).hint_text("https://cdn.example.com/pack/（可留空）").desired_width(320.0));
            });
            if ui.button(format!("{}  生成清单", ph::FILE_ARROW_DOWN)).clicked() {
                let dir = inst.game_dir();
                match sync::build_manifest(&dir, &inst.id, &["mods", "config"], &app.instances.manifest_base, &inst.mc_version, &inst.settings.server) {
                    Ok(m) => {
                        let out = dir.join("opencraft-sync.json");
                        if std::fs::write(&out, serde_json::to_vec_pretty(&m).unwrap()).is_ok() {
                            core::toast(format!("已生成 {}", out.display()), ToastKind::Success);
                            core::paths::open_path(&dir);
                        }
                    }
                    Err(e) => core::toast(e.0, ToastKind::Error),
                }
            }
        });
    });
}

fn advanced(app: &mut App, ui: &mut Ui, inst: &instances::Instance) {
    let t = app.theme.clone();
    super::scroll_page(ui, ("inst-adv", &inst.id), |ui| {
        section(ui, &t, "导出本地整合包", |ui| {
            ui.label("包含版本、加载器以及启用的模组、资源包和光影文件。不含账户、存档、配置和启动参数。");
            if !inst.isolated(){ui.colored_label(t.warn,"当前实例使用共享目录，会收录该目录中的内容。");}
            ui.label(weak(&t,"用于个人迁移。分享前请确认文件许可和隐私。"));
            if primary(ui,&t,format!("{}  导出 .mrpack",ph::PACKAGE)).clicked() {
                let instance=inst.clone();
                tasks::spawn(format!("导出 {} 整合包",inst.id), move |task| {
                    let (path,count)=core::packs::export(&instance,task)?;
                    core::toast(format!("已导出 {count} 个文件到 {}",path.display()),ToastKind::Success);
                    core::paths::open_path(path.parent().unwrap());
                    Ok(())
                });
            }
        });
        section(ui, &t, "导出启动脚本", |ui| {
            if ui.button(format!("{}  导出启动脚本", ph::TERMINAL)).clicked() {
                let id = inst.id.clone();
                let out = core::paths::data().join(format!("launch-{id}.{}", if cfg!(windows) { "bat" } else { "sh" }));
                tasks::spawn(format!("导出 {id} 启动脚本"), move |_| {
                    launch::export_script(&id, &out)?;
                    core::toast(format!("已导出到 {}（访问令牌已隐藏）", out.display()), ToastKind::Success);
                    core::paths::open_path(out.parent().unwrap());
                    Ok(())
                });
            }
        });
        section(ui, &t, "修复", |ui| {
            ui.horizontal(|ui| {
                if ui.button("补全游戏文件").on_hover_text("重新校验并下载缺失或损坏的文件").clicked() {
                    let id = inst.id.clone();
                    let gd = inst.game_dir();
                    tasks::spawn(format!("校验 {id}"), move |task| {
                        let v = core::versions::resolve(&id)?;
                        core::install::install(&v, &gd, Some(task))?;
                        core::toast("文件校验完成", ToastKind::Success);
                        Ok(())
                    });
                }
                if ui.button("清理本地库").clicked() {
                    let _ = std::fs::remove_dir_all(core::paths::natives(&inst.id));
                    core::toast("已清理，将在下次启动时重新解压", ToastKind::Info);
                }
            });
        });
        section(ui, &t, "危险操作", |ui| {
            if danger(ui, &t, format!("{}  删除实例", ph::TRASH)).clicked() {
                let id = inst.id.clone();
                app.ask("删除实例", &format!("确定删除 {id} 吗？版本文件夹（包括隔离的存档与模组）会被删除，无法撤销。"), move |app| {
                    match instances::delete(&id) {
                        Ok(()) => core::toast("已删除", ToastKind::Success),
                        Err(e) => core::toast(e.0, ToastKind::Error),
                    }
                    app.home.dirty = true;
                    app.go(Page::Instances);
                });
            }
        });
    });
    let _ = Vec2::ZERO;
}
