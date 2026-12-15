//! Settings: game, appearance, download, launcher, remote service, about.

use super::theme::{self, Layout, Theme};
use super::widgets::*;
use super::App;
use crate::core::{self, config, paths, platform};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    pub tab: usize,
    javas: Async<Vec<core::java::JavaInfo>>,
    game_dir: Option<String>,
    update: Async<Option<core::selfupdate::Release>>,
    update_dl: Async<std::path::PathBuf>,
}

impl State {
    pub fn at_tab(tab: usize) -> Self {
        Self { tab, ..Default::default() }
    }
}

pub const TAB_ABOUT: usize = 5;
pub const TAB_SYSINFO: usize = 6;
pub const TAB_LOGS: usize = 7;

pub fn show(app: &mut App, ui: &mut Ui) {
    // Groups follow PCL CE's 设置 page: 游戏 / 启动器 / 关于 (软件信息, 查看日志 …).
    let tabs = [
        (ph::GAME_CONTROLLER, "全局游戏设置"),
        (ph::SLIDERS_HORIZONTAL, "通用"),
        (ph::PALETTE, "个性化"),
        (ph::DOWNLOAD_SIMPLE, "下载"),
        (ph::BROADCAST, "远程服务"),
        (ph::INFO, "软件信息"),
        (ph::CPU, "系统信息"),
        (ph::TERMINAL_WINDOW, "查看日志"),
    ];
    let mut tab = app.settings.tab.min(tabs.len() - 1);
    let th = app.theme.clone();
    super::tabbed_groups(&th, ui, "settings", &tabs, &[(0, "游戏"), (1, "启动器"), (TAB_ABOUT, "关于")], &mut tab, |ui, i| match i {
        0 => game(app, ui),
        1 => launcher(app, ui),
        2 => appearance(app, ui),
        3 => download(app, ui),
        4 => super::remotepage::show(app, ui),
        TAB_ABOUT => about(app, ui),
        TAB_SYSINFO => super::more::sysinfo(app, ui),
        _ => super::more::logs(app, ui),
    });
    app.settings.tab = tab;
}

fn game(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let mut c = config::get();
    let before = serde_json::to_string(&c).unwrap();
    app.settings.javas.poll();
    if app.settings.javas.idle() {
        app.settings.javas.start(|| Ok(core::java::detect()));
    }
    super::scroll_page(ui, "set-game", |ui| {
        section(ui, &t, "Java", |ui| {
            ui.checkbox(&mut c.java_auto_download, "自动下载合适的 Java（Mojang 官方运行时 / Eclipse Temurin）");
            form_row(ui, "Java 路径", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.java_path).hint_text("自动选择（推荐）").desired_width(340.0));
                if ui.button(format!("{}  重新检测", ph::ARROWS_CLOCKWISE)).clicked() {
                    app.settings.javas.start(|| Ok(core::java::detect()));
                }
            });
            if app.settings.javas.busy {
                spinner_label(ui, "正在检测 Java…");
            }
            if let Some(list) = app.settings.javas.ok() {
                if ui.selectable_label(c.java_path.is_empty(), "自动选择").clicked() {
                    c.java_path.clear();
                }
                for j in list {
                    let p = j.path.display().to_string();
                    if ui.selectable_label(c.java_path == p, format!("Java {} · {} · {}  {}", j.major, j.arch, if j.vendor.is_empty() { "?" } else { &j.vendor }, p)).clicked() {
                        c.java_path = p;
                    }
                }
            }
        });
        section(ui, &t, "内存", |ui| {
            let total = platform::total_memory_mb();
            let auto = c.memory_mb == 0;
            let mut a = auto;
            ui.checkbox(&mut a, format!("自动分配（当前约 {} MB）", config::auto_memory_mb()));
            if a != auto {
                c.memory_mb = if a { 0 } else { config::auto_memory_mb() };
            }
            if !a {
                let mut m = c.memory_mb as f32;
                ui.add(egui::Slider::new(&mut m, 512.0..=(total as f32).max(2048.0)).step_by(256.0).suffix(" MB"));
                c.memory_mb = m as u32;
            }
            ui.label(weak(&t, format!("物理内存 {} MB，可用 {} MB", total, platform::free_memory_mb())));
            ui.checkbox(&mut c.optimize, "启用系统优化（G1 GC 调优、进程优先级、各平台专属参数）");
        });
        section(ui, &t, "游戏窗口", |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut c.width).range(320..=7680).prefix("宽 "));
                ui.add(egui::DragValue::new(&mut c.height).range(240..=4320).prefix("高 "));
                ui.checkbox(&mut c.fullscreen, "全屏");
            });
            form_row(ui, "启动后", |ui| {
                for (k, l) in [("keep", "保持启动器"), ("minimize", "最小化"), ("close", "关闭启动器")] {
                    ui.radio_value(&mut c.after_launch, k.to_string(), l);
                }
            });
        });
        section(ui, &t, "高级", |ui| {
            form_row(ui, "JVM 参数", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.jvm_args).desired_width(380.0));
            });
            form_row(ui, "游戏参数", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.game_args).desired_width(380.0));
            });
            ui.checkbox(&mut c.version_isolation, "原版实例也启用版本隔离");
        });
        section(ui, &t, "游戏目录", |ui| {
            let gd = app.settings.game_dir.get_or_insert_with(|| c.game_dir.clone());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(gd).hint_text(paths::data().join(".minecraft").display().to_string()).desired_width(380.0));
                if ui.button("应用").clicked() {
                    c.game_dir = gd.trim().to_string();
                    app.home.dirty = true;
                }
            });
            ui.horizontal(|ui| {
                if ui.button("使用启动器目录").clicked() {
                    c.game_dir.clear();
                    *gd = String::new();
                    app.home.dirty = true;
                }
                if ui.button("使用官方启动器的 .minecraft").clicked() {
                    c.game_dir = paths::official_game_dir().display().to_string();
                    *gd = c.game_dir.clone();
                    app.home.dirty = true;
                }
                if ui.button(format!("{}  打开", ph::FOLDER)).clicked() {
                    paths::open_path(&paths::game());
                }
            });
        });
    });
    if serde_json::to_string(&c).unwrap() != before {
        config::update(|x| *x = c);
    }
}

fn layout_preview(ui: &mut Ui, l: Layout, dark: bool, selected: bool, accent: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(170.0, 116.0), Sense::click());
    let mut th = Theme::preset(l, dark);
    th.accent = accent;
    let p = ui.painter();
    let screen = Rect::from_min_size(r.min + Vec2::new(6.0, 6.0), Vec2::new(158.0, 84.0));
    p.rect_filled(screen, 4.0, th.bg);
    match l {
        Layout::Pcl => {
            p.rect_filled(Rect::from_min_size(screen.min, Vec2::new(158.0, 14.0)), 0.0, if dark { th.title_bg } else { accent });
            for i in 0..4 {
                p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(46.0 + i as f32 * 18.0, 4.0), Vec2::new(14.0, 6.0)), 3.0, Color32::from_white_alpha(if i == 0 { 230 } else { 90 }));
            }
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(0.0, 14.0), Vec2::new(46.0, 70.0)), 0.0, th.side);
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(6.0, 66.0), Vec2::new(34.0, 12.0)), 2.0, accent);
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(52.0, 20.0), Vec2::new(100.0, 22.0)), 3.0, th.panel);
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(52.0, 46.0), Vec2::new(100.0, 32.0)), 3.0, th.panel);
        }
        Layout::Hmcl => {
            p.rect_filled(Rect::from_min_size(screen.min, Vec2::new(158.0, 12.0)), 0.0, accent);
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(0.0, 12.0), Vec2::new(44.0, 72.0)), 0.0, th.side);
            for i in 0..5 {
                p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(6.0, 18.0 + i as f32 * 11.0), Vec2::new(30.0, 5.0)), 1.0, th.weak.gamma_multiply(0.6));
            }
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(100.0, 66.0), Vec2::new(52.0, 13.0)), 2.0, accent);
        }
        Layout::Prism => {
            p.rect_filled(Rect::from_min_size(screen.min, Vec2::new(158.0, 12.0)), 0.0, th.title_bg);
            for (i, c) in [Color32::from_rgb(0x27, 0xae, 0x60), Color32::from_rgb(0xf6, 0xb9, 0x3b), Color32::GRAY].iter().enumerate() {
                p.circle_filled(screen.min + Vec2::new(8.0 + i as f32 * 14.0, 6.0), 3.0, *c);
            }
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(3.0, 15.0), Vec2::new(118.0, 62.0)), 1.0, th.panel);
            for i in 0..6 {
                p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(9.0 + (i % 4) as f32 * 28.0, 21.0 + (i / 4) as f32 * 28.0), Vec2::new(18.0, 18.0)), 2.0, Color32::from_rgb(0x5c, 0xa1, 0x4e));
            }
            for i in 0..5 {
                p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(126.0, 17.0 + i as f32 * 11.0), Vec2::new(28.0, 8.0)), 1.0, th.side);
            }
            p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(0.0, 78.0), Vec2::new(158.0, 6.0)), 0.0, th.side);
        }
        Layout::Baka => {
            super::widgets::gradient_diag(ui, screen, th.bg2, th.bg);
            let p = ui.painter();
            let tiles = [(0.0, 0.0, 2.0, accent), (2.0, 0.0, 1.0, Color32::from_rgb(0x60, 0xa9, 0x17)), (3.0, 0.0, 2.0, Color32::from_rgb(0x1b, 0x58, 0xb8)), (0.0, 1.0, 1.0, Color32::from_rgb(0xf0, 0x96, 0x09)), (1.0, 1.0, 1.0, Color32::from_rgb(0xa2, 0x00, 0xff)), (2.0, 1.0, 1.0, Color32::from_rgb(0x00, 0xab, 0xa9))];
            for (x, y, w, c) in tiles {
                p.rect_filled(Rect::from_min_size(screen.min + Vec2::new(10.0 + x * 24.0, 24.0 + y * 24.0), Vec2::new(w * 24.0 - 3.0, 21.0)), 0.0, c);
            }
            p.text(screen.min + Vec2::new(10.0, 6.0), Align2::LEFT_TOP, "开始", FontId::proportional(11.0), th.text);
        }
    }
    let p = ui.painter();
    p.rect_stroke(r, 6.0, Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { accent } else { th.border }), egui::StrokeKind::Inside);
    p.text(egui::pos2(r.left() + 10.0, r.bottom() - 13.0), Align2::LEFT_CENTER, l.name(), FontId::proportional(13.5), ui.visuals().text_color());
    if selected {
        p.text(egui::pos2(r.right() - 12.0, r.bottom() - 13.0), Align2::RIGHT_CENTER, ph::CHECK_CIRCLE, FontId::proportional(15.0), accent);
    }
    resp.on_hover_text(l.desc())
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let mut c = config::get();
    let before = serde_json::to_string(&c).unwrap();
    let mut reload = false;
    super::scroll_page(ui, "set-look", |ui| {
        section(ui, &t, "界面布局", |ui| {
            ui.horizontal_wrapped(|ui| {
                for l in Layout::ALL {
                    let sel = c.layout == l.id() && !crate::plugins::themes().iter().any(|x| x.id == c.theme);
                    if layout_preview(ui, l, t.dark, sel, t.accent).clicked() {
                        c.layout = l.id().into();
                        c.theme = l.id().into();
                    }
                }
            });
        });
        let pts = crate::plugins::themes();
        if !pts.is_empty() {
            section(ui, &t, "插件主题", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for pt in &pts {
                        let on = c.theme == pt.id;
                        let accent = pt.accent.as_deref().and_then(theme::hex).unwrap_or(t.accent);
                        ui.allocate_ui_with_layout(Vec2::new(170.0, 140.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            if layout_preview(ui, Layout::from_id(&pt.layout), pt.dark.unwrap_or(t.dark), on, accent).on_hover_text(format!("{}（来自插件 {}）", pt.name, pt.plugin)).clicked() {
                                c.theme = pt.id.clone();
                                c.layout = pt.layout.clone();
                            }
                            ui.label(RichText::new(&pt.name).color(if on { t.accent } else { t.text }));
                        });
                    }
                });
            });
        }
        let prism_ui = c.layout == "prism" && !pts.iter().any(|x| x.id == c.theme);
        if prism_ui {
            // Prism: Settings → Launcher → User Interface
            section(ui, &t, "用户界面（Prism）", |ui| {
                let list = super::prism::themes();
                let cur = list.iter().find(|e| e.id == c.prism.theme).map(|e| e.name.clone()).unwrap_or_else(|| c.prism.theme.clone());
                form_row(ui, "主题", |ui| {
                    egui::ComboBox::from_id_salt("prism-theme").width(220.0).selected_text(cur).show_ui(ui, |ui| {
                        for e in &list {
                            ui.selectable_value(&mut c.prism.theme, e.id.clone(), &e.name).on_hover_text(&e.tooltip);
                        }
                    });
                });
                let cur = super::prism::ICON_THEMES.iter().find(|(k, _)| *k == c.prism.icons).map(|(_, n)| *n).unwrap_or("彩色");
                form_row(ui, "图标", |ui| {
                    egui::ComboBox::from_id_salt("prism-icons").width(220.0).selected_text(cur).show_ui(ui, |ui| {
                        for (k, n) in super::prism::ICON_THEMES {
                            ui.selectable_value(&mut c.prism.icons, k.to_string(), n);
                        }
                    });
                });
                let cats = super::prism::catpacks();
                let cur = match c.prism.cat.as_str() {
                    "" => "默认猫猫".to_string(),
                    "none" => "无".to_string(),
                    id => cats.iter().find(|(k, _)| k == id).map(|(_, n)| n.clone()).unwrap_or_else(|| id.to_string()),
                };
                form_row(ui, "猫猫", |ui| {
                    egui::ComboBox::from_id_salt("prism-cat").width(220.0).selected_text(cur).show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.prism.cat, String::new(), "默认猫猫");
                        ui.selectable_value(&mut c.prism.cat, "none".to_string(), "无");
                        for (k, n) in &cats {
                            ui.selectable_value(&mut c.prism.cat, k.clone(), n);
                        }
                    });
                });
                form_row(ui, "猫猫透明度", |ui| {
                    ui.spacing_mut().slider_width = 220.0;
                    ui.add_enabled(c.prism.cat != "none", egui::Slider::new(&mut c.prism.cat_opacity, 0..=100).suffix("%"));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("{}  打开主题文件夹", ph::FOLDER_OPEN)).clicked() {
                        let d = core::paths::themes();
                        let _ = std::fs::create_dir_all(&d);
                        core::paths::open_path(&d);
                    }
                    if ui.button(format!("{}  打开猫猫包文件夹", ph::FOLDER_OPEN)).clicked() {
                        let d = core::paths::catpacks();
                        let _ = std::fs::create_dir_all(&d);
                        core::paths::open_path(&d);
                    }
                    if ui.button(format!("{}  重新加载", ph::ARROWS_CLOCKWISE)).clicked() {
                        reload = true;
                    }
                });
                ui.label(RichText::new("自定义主题：在主题文件夹里放一个含 theme.json 的文件夹（与 Prism Launcher 的格式相同）。猫猫包：放图片，或含 catpack.json 的文件夹。").small().color(t.weak));
            });
        }
        section(ui, &t, "颜色", |ui| {
            if !prism_ui {
                form_row(ui, "外观", |ui| {
                    for (k, l) in [("light", "浅色"), ("dark", "深色"), ("auto", "跟随系统")] {
                        ui.radio_value(&mut c.mode, k.to_string(), l);
                    }
                });
            }
            form_row(ui, "主题色", |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(1.5, t.weak));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "A", FontId::proportional(11.0), t.weak);
                    if resp.on_hover_text("跟随布局默认").clicked() {
                        c.accent = None;
                    }
                    for (hex, name) in theme::ACCENTS {
                        let col = theme::hex(hex).unwrap();
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 10.0, col);
                        if c.accent.as_deref() == Some(hex) {
                            ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0, col));
                        }
                        if resp.on_hover_text(name).clicked() {
                            c.accent = Some(hex.into());
                        }
                    }
                    let mut col = c.accent.as_deref().and_then(theme::hex).unwrap_or(t.accent);
                    if ui.color_edit_button_srgba(&mut col).changed() {
                        c.accent = Some(theme::to_hex(col));
                    }
                });
            });
        });
        section(ui, &t, "背景与提示", |ui| {
            form_row(ui, "背景图片", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.background).hint_text("图片路径（png / jpg），留空使用默认").desired_width(320.0));
                if ui.button("清除").clicked() {
                    c.background.clear();
                }
            });
            ui.checkbox(&mut c.tips, "显示「你知道吗」");
        });
    });
    if reload {
        app.last_theme_key.clear();
    }
    if serde_json::to_string(&c).unwrap() != before {
        config::update(|x| *x = c);
    }
}

fn download(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let mut c = config::get();
    let before = serde_json::to_string(&c).unwrap();
    super::scroll_page(ui, "set-dl", |ui| {
        section(ui, &t, "下载源", |ui| {
            for (k, l, d) in [
                ("auto", "自动", "优先官方源，失败时使用 BMCLAPI 镜像"),
                ("official", "官方源", "Mojang / Fabric / Forge 官方服务器"),
                ("bmclapi", "BMCLAPI 镜像", "国内下载更快（由 bangbang93 提供）"),
            ] {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut c.mirror, k.to_string(), l);
                    ui.label(weak(&t, d));
                });
            }
        });
        section(ui, &t, "并发", |ui| {
            ui.add(egui::Slider::new(&mut c.concurrency, 1..=64).text("同时下载的文件数"));
            ui.add(egui::Slider::new(&mut c.download_threads, 1..=32).text("单个大文件的下载线程数"));
            ui.label(weak(&t, "4 MB 以上的文件（游戏本体、Java、整合包、插件、启动器更新等）会分块多线程下载。"));
        });
        section(ui, &t, "版本列表", |ui| {
            ui.checkbox(&mut c.show_snapshots, "显示快照版");
            ui.checkbox(&mut c.show_old, "显示远古版");
        });
    });
    if serde_json::to_string(&c).unwrap() != before {
        config::update(|x| *x = c);
    }
}

fn launcher(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let mut c = config::get();
    let before = serde_json::to_string(&c).unwrap();
    super::scroll_page(ui, "set-launcher", |ui| {
        section(ui, &t, "窗口", |ui| {
            ui.checkbox(&mut c.native_titlebar, "使用系统标题栏（重启后生效）");
        });
        section(ui, &t, "微软登录", |ui| {
            form_row(ui, "Azure Client ID", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.ms_client_id).hint_text("xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx").desired_width(320.0));
            });
            ui.label(weak(&t, "需要在 Azure 注册应用（公共客户端、启用设备代码流），并向 Mojang 申请 Minecraft API 访问权限。"));
        });
        section(ui, &t, "数据", |ui| {
            ui.label(format!("启动器数据：{}", paths::data().display()));
            ui.horizontal(|ui| {
                if ui.button(format!("{}  打开数据目录", ph::FOLDER)).clicked() {
                    paths::open_path(&paths::data());
                }
                if ui.button("清理下载缓存").clicked() {
                    let _ = std::fs::remove_dir_all(paths::tmp());
                    core::toast("已清理", core::ToastKind::Success);
                }
            });
            ui.label(weak(&t, "在启动器所在目录放一个名为 portable 的空文件即可启用便携模式。"));
        });
    });
    if serde_json::to_string(&c).unwrap() != before {
        config::update(|x| *x = c);
    }
}

fn about(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    super::scroll_page(ui, "set-about", |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                instance_tile(ui, "vanilla", 56.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Open Craft Launcher").size(20.0).strong());
                    ui.label(weak(&t, format!("版本 {} · {} · Rust + egui + Lua", core::VERSION, platform::os_display())));
                });
            });
            ui.add_space(6.0);
            ui.label("开源的 Minecraft 启动器。支持 Fabric / Quilt / Forge / NeoForge、微软与外置登录、Lua 插件、服务器模组同步和 OpenCraft 联机。");
            ui.horizontal(|ui| {
                ui.hyperlink_to(format!("{}  GitHub", ph::GITHUB_LOGO), "https://github.com/errormoonlight1225/OpenCraft-Launcher");
                ui.hyperlink_to("问题反馈", "https://github.com/errormoonlight1225/OpenCraft-Launcher/issues");
            });
        });
        section(ui, &t, "更新", |ui| {
            let st = &mut app.settings;
            st.update.poll();
            st.update_dl.poll();
            ui.horizontal(|ui| {
                if ui.add_enabled(!st.update.busy, egui::Button::new(format!("{}  检查更新", ph::ARROWS_CLOCKWISE))).clicked() {
                    st.update_dl.value = None;
                    st.update.start(|| core::selfupdate::check(false).map_err(|e| e.0));
                }
                if st.update.busy {
                    ui.spinner();
                    ui.label(weak(&t, "正在检查官方发布…"));
                }
            });
            ui.label(weak(&t, "只会从本项目官方 GitHub 发布检查并下载，经 SHA-256 校验；服务器和插件无法触发或替换安装包。"));
            match &st.update.value {
                Some(Ok(None)) => {
                    ui.label(format!("{}  已是最新版本（{}）", ph::CHECK_CIRCLE, core::VERSION));
                }
                Some(Ok(Some(rel))) => {
                    let rel = rel.clone();
                    ui.add_space(2.0);
                    ui.label(RichText::new(format!("发现新版本 {}{}", rel.version, if rel.prerelease { "（预发布）" } else { "" })).strong());
                    ui.horizontal(|ui| {
                        if ui.button(format!("{}  打开发布页", ph::ARROW_SQUARE_OUT)).clicked() {
                            let _ = open::that_detached(&rel.html_url);
                        }
                        if rel.asset.is_some()
                            && ui.add_enabled(!st.update_dl.busy, egui::Button::new(format!("{}  下载安装包", ph::DOWNLOAD_SIMPLE))).clicked()
                        {
                            let r = rel.clone();
                            st.update_dl.start(move || core::selfupdate::download(&r, None).map_err(|e| e.0));
                        }
                        if st.update_dl.busy {
                            ui.spinner();
                        }
                    });
                    if rel.asset.is_none() {
                        ui.label(weak(&t, "没有适用于当前平台的安装包，请在发布页手动下载。"));
                    }
                    match &st.update_dl.value {
                        Some(Ok(path)) => {
                            let path = path.clone();
                            ui.label(format!("{}  已下载并校验，请手动安装：", ph::CHECK_CIRCLE));
                            ui.horizontal(|ui| {
                                ui.label(weak(&t, path.display().to_string()));
                                if ui.small_button("打开所在文件夹").clicked() {
                                    let _ = open::that_detached(path.parent().unwrap_or(&path));
                                }
                            });
                        }
                        Some(Err(e)) => {
                            ui.colored_label(Color32::from_rgb(0xd9, 0x53, 0x4f), format!("下载失败：{e}"));
                        }
                        None => {}
                    }
                }
                Some(Err(e)) => {
                    ui.colored_label(Color32::from_rgb(0xd9, 0x53, 0x4f), format!("检查失败：{e}"));
                }
                None => {}
            }
        });
        section(ui, &t, "致谢", |ui| {
            for (n, d) in [
                ("BMCLAPI", "国内下载镜像"),
                ("authlib-injector", "外置登录"),
                ("Modrinth", "模组与整合包"),
                ("Fabric / Quilt / Forge / NeoForge", "模组加载器"),
                ("egui / mlua", "界面与插件运行时"),
                ("PCL、HMCL、Prism Launcher、BakaXL", "界面布局灵感（本项目未使用它们的素材）"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(n).strong());
                    ui.label(weak(&t, d));
                });
            }
        });
        section(ui, &t, "许可", |ui| {
            ui.label("MIT License。Minecraft 是 Mojang Studios 的商标，本项目与 Mojang 和微软无关。");
        });
    });
}
