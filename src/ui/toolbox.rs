//! 百宝箱 — the tools page. Contents and wording follow PCL CE's
//! PageToolsTest (PCL-Community/PCL2-CE, Apache-2.0), rewritten for egui.

use super::widgets::*;
use super::App;
use crate::core::{self, net, paths, platform, serverping, skins, ToastKind};
use egui::{RichText, Ui, Vec2};
use egui_phosphor::regular as ph;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct State {
    cleaning: Async<usize>,
    dl_url: String,
    dl_dir: String,
    dl_name: String,
    skin_name: String,
    skin: Async<PathBuf>,
    server: String,
    ping: Async<serverping::Status>,
    avatar_path: String,
    avatar_size: u32,
    avatar: Option<Result<Vec<u8>, String>>,
}

fn default_dir() -> String {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(paths::data).display().to_string()
}

/// 今日人品: stable per day and per launcher install (PCL CE seeds with the
/// date + launcher id; we use the date + data folder).
pub fn luck_today() -> u32 {
    let day = (platform::now_ms() / 1000 + 8 * 3600) / 86400;
    let seed = format!("{day}{}", paths::data().display());
    // djb2, like PCL CE's GenerateDailySeed
    let h = seed.bytes().fold(5381u64, |h, c| (h * 33 + c as u64) % 0x1_0000_0000);
    let mixed = core::net::sha256_bytes(&h.to_le_bytes());
    (u32::from_str_radix(&mixed[..8], 16).unwrap_or(0) % 101) as u32
}

/// PCL CE's rating lines (Tools.Test.Luck.Rating*).
fn luck_rating(v: u32) -> &'static str {
    match v {
        100 => "100！100！\n今天做什么都会顺利的！",
        95.. => "差一点就到100了呢...",
        90.. => "好评如潮！",
        60.. => "还行啦，还行啦",
        40.. => "勉强还行吧...",
        30.. => "呜...",
        10.. => "不会吧！",
        _ => "（是百分制哦）",
    }
}

fn show_luck(app: &mut App) {
    let v = luck_today();
    let secs = platform::now_ms() / 1000 + 8 * 3600;
    let (y, m, d) = civil_from_days((secs / 86400) as i64);
    let title = format!("今日人品 - {y}/{m}/{d}");
    let text = if v >= 60 { format!("你今天的人品值是：{v}！{}", luck_rating(v)) } else { format!("你今天的人品值是：{v}... {}", luck_rating(v)) };
    app.info(&title, &text);
}

/// Days since 1970-01-01 → (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Files PCL CE's 清理游戏垃圾 removes: logs, crash reports, hs_err / *.log
/// files and *-natives folders in the game folder and each version folder,
/// plus the launcher's temp folder. Returns the number of files deleted.
fn clean_junk() -> usize {
    fn del_dir(p: &Path) -> usize {
        let Ok(rd) = std::fs::read_dir(p) else { return 0 };
        let mut n = 0;
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                n += del_dir(&path);
            } else if std::fs::remove_file(&path).is_ok() {
                n += 1;
            }
        }
        let _ = std::fs::remove_dir_all(p);
        n
    }
    let mut folders = vec![paths::game()];
    if let Ok(rd) = std::fs::read_dir(paths::versions()) {
        folders.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    for i in core::instances::list() {
        let d = i.dir();
        if !folders.contains(&d) {
            folders.push(d);
        }
    }
    let mut n = 0;
    for f in &folders {
        n += del_dir(&f.join("crash-reports"));
        n += del_dir(&f.join("logs"));
        let Ok(rd) = std::fs::read_dir(f) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let p = e.path();
            if p.is_file() && (name.starts_with("hs_err_pid") || name.to_lowercase().ends_with(".log") || name == "WailaErrorOutput.txt") {
                if std::fs::remove_file(&p).is_ok() {
                    n += 1;
                }
            } else if p.is_dir() && (name.ends_with("-natives") || name == "natives") {
                n += del_dir(&p);
            }
        }
    }
    n + del_dir(&paths::tmp())
}

fn field(ui: &mut Ui, t: &super::theme::Theme, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized([90.0, 24.0], egui::Label::new(weak(t, label)));
        add(ui);
    });
}

fn file_name_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let n = path.rsplit('/').next().unwrap_or("");
    let n = url::form_urlencoded::parse(n.as_bytes()).map(|(k, v)| if v.is_empty() { k.to_string() } else { format!("{k}={v}") }).collect::<String>();
    n.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.toolbox;
    if st.dl_dir.is_empty() {
        st.dl_dir = default_dir();
    }
    if st.avatar_size == 0 {
        st.avatar_size = 64;
    }
    if st.cleaning.poll() {
        match st.cleaning.value.take() {
            Some(Ok(0)) => core::toast("没有找到任何可以清理的文件！", ToastKind::Info),
            Some(Ok(n)) => core::toast(format!("缓存已清理：清理了 {n} 个文件！"), ToastKind::Success),
            Some(Err(e)) => core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    if st.skin.poll() {
        match st.skin.value.take() {
            Some(Ok(p)) => core::toast(format!("玩家 {} 的皮肤已保存！\n{}", st.skin_name.trim(), p.display()), ToastKind::Success),
            Some(Err(e)) => core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    st.ping.poll();
    // Skin files dropped on the window feed the avatar generator.
    if let Some(p) = ui.ctx().input(|i| i.raw.dropped_files.iter().find_map(|f| { let p = f.path(); (!p.as_os_str().is_empty()).then(|| p.to_path_buf()) })) {
        st.avatar_path = p.display().to_string();
        st.avatar = None;
    }

    let mut luck = false;
    let mut dont = false;
    let mut clean = false;
    super::scroll_page(ui, "toolbox", |ui| {
        section(ui, &t, "百宝箱", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let b = |icon: &str, s: &str| egui::Button::new(format!("{icon}  {s}")).min_size(Vec2::new(0.0, 32.0));
                if ui.add_enabled(!st.cleaning.busy, b(ph::BROOM, if st.cleaning.busy { "正在清理…" } else { "清理游戏垃圾" })).on_hover_text("清理启动器的临时文件与 MC 的日志、崩溃报告等垃圾文件").clicked() {
                    clean = true;
                }
                if ui.add(b(ph::DICE_FIVE, "今日人品")).clicked() {
                    luck = true;
                }
                if ui.add(b(ph::CHART_BAR, "查看启动计数")).clicked() {
                    let n = core::config::get().launch_count;
                    core::toast(format!("Open Craft 已经为你启动了 {n} 次游戏了。"), ToastKind::Info);
                }
                let d = egui::Button::new(RichText::new(format!("{}  千万别点", ph::WARNING)).color(t.danger)).min_size(Vec2::new(0.0, 32.0));
                if ui.add(d).clicked() {
                    dont = true;
                }
            });
        });

        section(ui, &t, "下载自定义文件", |ui| {
            ui.label(weak(&t, "使用启动器的下载引擎下载任意文件。部分网站（例如网盘）可能会拒绝访问 (403)，无法正常下载。"));
            ui.add_space(4.0);
            field(ui, &t, "下载地址", |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut st.dl_url).hint_text("https://").desired_width(f32::INFINITY));
                if r.changed() {
                    st.dl_name = file_name_of(&st.dl_url);
                }
            });
            field(ui, &t, "保存到", |ui| {
                ui.add(egui::TextEdit::singleline(&mut st.dl_dir).desired_width(f32::INFINITY));
            });
            field(ui, &t, "文件名", |ui| {
                ui.add(egui::TextEdit::singleline(&mut st.dl_name).desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                ui.add_space(94.0);
                let ok = st.dl_url.trim().starts_with("http") && !st.dl_name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(format!("{}  开始下载", ph::DOWNLOAD_SIMPLE))).clicked() {
                    let url = st.dl_url.trim().to_string();
                    let name = st.dl_name.trim().to_string();
                    let path = PathBuf::from(st.dl_dir.trim()).join(&name);
                    core::tasks::spawn(format!("自定义下载 ({name})"), move |task| {
                        if let Some(p) = path.parent() {
                            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                        }
                        net::download(&net::Download::new(url, path), Some(task))?;
                        core::toast(format!("{name} 下载完成！"), ToastKind::Success);
                        Ok(())
                    });
                    core::toast("已开始下载，可以在任务列表里查看进度", ToastKind::Info);
                }
                if ui.button(format!("{}  打开文件夹", ph::FOLDER_OPEN)).clicked() {
                    paths::open_path(Path::new(st.dl_dir.trim()));
                }
            });
        });

        section(ui, &t, "下载正版玩家的皮肤", |ui| {
            field(ui, &t, "正版玩家名", |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut st.skin_name).char_limit(16).desired_width(200.0));
                let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!st.skin.busy && !st.skin_name.trim().is_empty(), egui::Button::new(if st.skin.busy { "正在获取皮肤..." } else { "保存皮肤" })).clicked() || go) && !st.skin.busy {
                    let name = st.skin_name.trim().to_string();
                    let dir = PathBuf::from(st.dl_dir.trim());
                    st.skin.start(move || {
                        let png = skins::fetch_skin(&name)?;
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        let p = dir.join(format!("{name}.png"));
                        std::fs::write(&p, png).map_err(|e| e.to_string())?;
                        Ok(p)
                    });
                }
            });
            ui.label(weak(&t, format!("保存到：{}", st.dl_dir)));
        });

        section(ui, &t, "瞅眼服务器", |ui| {
            field(ui, &t, "服务器地址", |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut st.server).hint_text("mc.example.com 或 1.2.3.4:25565").desired_width(260.0));
                let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!st.ping.busy && !st.server.trim().is_empty(), egui::Button::new(if st.ping.busy { "正在查询…" } else { "查询" })).clicked() || go) && !st.ping.busy {
                    let a = st.server.trim().to_string();
                    st.ping.start(move || serverping::ping(&a));
                }
            });
            match &st.ping.value {
                Some(Ok(s)) => {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if let Some(icon) = &s.favicon {
                            let uri = format!("bytes://server-icon-{}.png", core::net::sha256_bytes(icon));
                            ui.add(egui::Image::from_bytes(uri, icon.clone()).fit_to_exact_size(Vec2::splat(48.0)).corner_radius(4));
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(if s.motd.trim().is_empty() { "A Minecraft Server" } else { s.motd.trim() }).strong());
                            ui.label(weak(&t, format!("{} · 在线 {}/{} · 延迟 {} ms", s.version, s.online, s.max, s.ping_ms)));
                            if !s.sample.is_empty() {
                                ui.label(weak(&t, format!("在线玩家：{}", s.sample.join("、"))));
                            }
                        });
                    });
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(t.danger));
                }
                None => {}
            }
        });

        section(ui, &t, "皮肤头像生成器", |ui| {
            field(ui, &t, "皮肤文件", |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut st.avatar_path).hint_text("把皮肤 PNG 拖到窗口里，或粘贴路径").desired_width(f32::INFINITY));
                if r.changed() {
                    st.avatar = None;
                }
            });
            field(ui, &t, "头像大小", |ui| {
                for s in [64u32, 128, 256, 512] {
                    if ui.selectable_label(st.avatar_size == s, format!("{s}px")).clicked() {
                        st.avatar_size = s;
                        st.avatar = None;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(94.0);
                if ui.add_enabled(!st.avatar_path.trim().is_empty(), egui::Button::new("生成头像")).clicked() {
                    st.avatar = Some(std::fs::read(st.avatar_path.trim().trim_matches('"')).map_err(|e| format!("无法读取文件：{e}")).and_then(|b| skins::head_png(&b, st.avatar_size)));
                }
                if let Some(Ok(png)) = &st.avatar {
                    if ui.button("保存头像").clicked() {
                        let src = PathBuf::from(st.avatar_path.trim().trim_matches('"'));
                        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "skin".into());
                        let p = PathBuf::from(st.dl_dir.trim()).join(format!("{stem}-head-{}.png", st.avatar_size));
                        match std::fs::create_dir_all(st.dl_dir.trim()).and_then(|_| std::fs::write(&p, png)) {
                            Ok(()) => core::toast(format!("头像保存成功！\n{}", p.display()), ToastKind::Success),
                            Err(e) => core::toast(format!("保存失败：{e}"), ToastKind::Error),
                        }
                    }
                }
            });
            match &st.avatar {
                Some(Ok(png)) => {
                    let uri = format!("bytes://avatar-{}.png", core::net::sha256_bytes(png));
                    let shown = (st.avatar_size as f32).min(128.0);
                    ui.add(egui::Image::from_bytes(uri, png.clone()).fit_to_exact_size(Vec2::splat(shown)).texture_options(egui::TextureOptions::NEAREST));
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(t.danger));
                }
                None => {}
            }
        });

        section(ui, &t, "快捷文件夹", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, p) in [
                    ("游戏目录", paths::game()),
                    ("版本", paths::versions()),
                    ("资源", paths::assets()),
                    ("Java 运行时", paths::runtimes()),
                    ("插件", paths::plugins()),
                    ("启动器数据", paths::data()),
                    ("日志", paths::logs()),
                ] {
                    if ui.button(format!("{}  {label}", ph::FOLDER)).clicked() {
                        paths::open_path(&p);
                    }
                }
            });
        });
        let actions = crate::plugins::actions();
        if !actions.is_empty() {
            section(ui, &t, "插件工具", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (pid, title, idx) in actions {
                        if ui.button(format!("{}  {title}", ph::LIGHTNING)).on_hover_text(&pid).clicked() {
                            crate::plugins::run_action(&pid, idx);
                        }
                    }
                });
            });
        }
    });

    if luck {
        show_luck(app);
    }
    if dont {
        super::more::dont_click(app);
    }
    if clean {
        if core::tasks::running() > 0 {
            core::toast("请在所有下载任务完成后再来清理吧……", ToastKind::Info);
        } else if core::launch::processes().iter().any(|p| p.running()) {
            core::toast("请先关闭所有运行中的游戏……", ToastKind::Info);
        } else {
            app.ask("清理确认", "即将清理游戏日志、错误报告、缓存等文件。\n虽然应该没人往这些地方放重要文件，但还是问一下，是否确认继续？", |app| {
                app.toolbox.cleaning.start(|| Ok(clean_junk()));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_and_names() {
        assert_eq!(super::civil_from_days(0), (1970, 1, 1));
        assert_eq!(super::civil_from_days(20437), (2025, 12, 15));
        assert_eq!(super::file_name_of("https://a.b/c/My%20File.zip?x=1"), "My File.zip");
        assert!(super::luck_today() <= 100);
    }
}
