//! More: toolbox (千万别点), tips (你知道吗), game logs & crash analysis, Beta.

use super::widgets::*;
use super::{tabbed, App};
use crate::core::{self, config, launch, paths, platform, ToastKind};
use egui::{Align2, Color32, FontId, RichText, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    pub tab: usize,
    pub log_proc: Option<u64>,
    log_filter: String,
    log_levels: [bool; 4],
    levels_init: bool,
    pub beta: super::beta::State,
}

pub const TIPS: &[&str] = &[
    "按住 F3 + T 可以重新加载资源包，F3 + G 显示区块边界。",
    "同时按 F3 + H 可以在物品提示中显示高级信息（耐久、ID）。",
    "下载卡住时可以在「设置 → 下载」切换到 BMCLAPI 镜像。",
    "实例开启「版本隔离」后，存档和模组互不影响。",
    "在「实例 → 服务器同步」里填入服主提供的清单地址，进服前会自动同步模组。",
    "Lua 插件可以修改启动参数、添加页面、注册主题，甚至改写整个启动流程。",
    "插件源只是一个 index.json，你可以在 GitHub 上托管自己的插件源。",
    "游戏崩溃后，「更多 → 日志」会自动分析常见的崩溃原因。",
    "铁傀儡的血量是 100 点，也就是 50 颗心。",
    "末影人怕水，雨天里它们会不停地传送。",
    "在下界里移动 1 格，相当于主世界的 8 格。",
    "把南瓜戴在头上，看末影人时就不会激怒它们。",
    "猫会吓跑苦力怕，鹦鹉在附近有怪物时会模仿它们的声音。",
    "按 F1 可以隐藏界面，适合截图。",
    "不要挖正下方的方块！",
    "钻石最常出现在 Y = -58 附近（1.18 之后）。",
    "外置登录支持 LittleSkin 等皮肤站，账户里选「外置登录」即可。",
    "OpenCraft 联机不使用时完全不联网；使用时需要登录 OC 账号或正版 / 外置账户。",
    "「更多 → Beta」里可以试用服务器地图下载。",
    "启动器内存设为「自动」时，会根据当前空闲内存动态分配。",
    "在启动器目录放一个名为 portable 的文件，即可开启便携模式。",
    "「千万别点」……真的别点。",
    "Prism 布局下双击实例即可直接启动。",
    "可以把 .mrpack 整合包直接拖进「实例」页面导入。",
];

const PRANK_TEXT: &[&str] = &["都说了千万别点！", "你还点？", "检测到好奇心溢出", "正在格式化 C 盘…开玩笑的", "苦力怕正在你身后", "恭喜你发现了彩蛋", "再点一次试试？", "启动器已经记住你了"];

pub fn dont_click(app: &mut App) {
    let n = config::get().dont_click_count + 1;
    config::update(|c| c.dont_click_count = n);
    let kind = (n + (platform::now_ms() % 3) as u32) % 6;
    app.prank = super::Prank { kind, until: app.frame_time + if kind == 4 { 6.0 } else { 3.5 }, started: app.frame_time };
    core::toast(format!("{}（第 {n} 次）", PRANK_TEXT[(n as usize) % PRANK_TEXT.len()]), ToastKind::Warn);
    if n == 10 {
        core::toast("成就解锁：手贱的冒险家", ToastKind::Success);
    }
}

pub fn draw_prank_overlay(app: &mut App, ctx: &egui::Context) {
    let p = &app.prank;
    if p.until <= app.frame_time {
        return;
    }
    let el = (app.frame_time - p.started) as f32;
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("prank")));
    match p.kind {
        1 => {
            // rainbow wash
            let hue = (el * 0.6) % 1.0;
            let c: Color32 = egui::ecolor::Hsva::new(hue, 0.9, 1.0, 0.18).into();
            painter.rect_filled(screen, 0.0, c);
        }
        2 => {
            // confetti
            for i in 0..140 {
                let fi = i as f32;
                let x = screen.left() + ((fi * 97.3) % screen.width());
                let y = screen.top() + ((fi * 13.7 + el * (120.0 + (i % 7) as f32 * 40.0)) % (screen.height() + 40.0)) - 20.0;
                let c: Color32 = egui::ecolor::Hsva::new((fi * 0.137) % 1.0, 0.8, 1.0, 1.0).into();
                let w = 4.0 + (i % 4) as f32 * 2.0;
                painter.rect_filled(egui::Rect::from_center_size(egui::pos2(x + (el * 3.0 + fi).sin() * 12.0, y), Vec2::new(w, w * 0.6)), 1.0, c);
            }
        }
        3 => {
            // bouncing block
            let w = screen.width() - 120.0;
            let h = screen.height() - 120.0;
            let x = (el * 260.0) % (2.0 * w);
            let y = (el * 190.0) % (2.0 * h);
            let x = if x > w { 2.0 * w - x } else { x };
            let y = if y > h { 2.0 * h - y } else { y };
            let r = egui::Rect::from_min_size(screen.min + Vec2::new(x, y), Vec2::splat(120.0));
            let c: Color32 = egui::ecolor::Hsva::new((el * 0.3) % 1.0, 0.7, 0.9, 1.0).into();
            painter.rect_filled(r, 14.0, c);
            painter.text(r.center(), Align2::CENTER_CENTER, ph::CUBE, FontId::proportional(64.0), Color32::WHITE);
        }
        4 => {
            // fake "deleting" progress
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(160));
            let box_r = egui::Rect::from_center_size(screen.center(), Vec2::new(420.0, 120.0));
            painter.rect_filled(box_r, 8.0, Color32::from_rgb(30, 30, 34));
            let prog = (el / 4.5).min(1.0);
            let text = if prog < 1.0 { format!("正在删除 .minecraft …… {:.0}%", prog * 100.0) } else { "开玩笑的，什么都没删 :)".into() };
            painter.text(box_r.center() - Vec2::new(0.0, 22.0), Align2::CENTER_CENTER, text, FontId::proportional(16.0), Color32::WHITE);
            let bar = egui::Rect::from_min_size(box_r.left_center() + Vec2::new(30.0, 10.0), Vec2::new(360.0, 10.0));
            painter.rect_filled(bar, 5.0, Color32::from_gray(70));
            painter.rect_filled(egui::Rect::from_min_size(bar.min, Vec2::new(360.0 * prog, 10.0)), 5.0, Color32::from_rgb(0xe5, 0x39, 0x35));
        }
        5 => {
            // creeper face
            let s = 22.0 + (el * 8.0).sin().abs() * 4.0;
            let o = screen.center() - Vec2::splat(s * 4.0);
            painter.rect_filled(egui::Rect::from_min_size(o, Vec2::splat(s * 8.0)), 0.0, Color32::from_rgb(0x4c, 0xaf, 0x50));
            for (x, y, w, h) in [(1.0, 1.0, 2.0, 2.0), (5.0, 1.0, 2.0, 2.0), (3.0, 3.0, 2.0, 3.0), (2.0, 4.0, 1.0, 3.0), (5.0, 4.0, 1.0, 3.0)] {
                painter.rect_filled(egui::Rect::from_min_size(o + Vec2::new(x * s, (y + 1.0) * s), Vec2::new(w * s, h * s)), 0.0, Color32::from_rgb(0x10, 0x10, 0x10));
            }
            painter.text(egui::pos2(screen.center().x, o.y + s * 8.0 + 30.0), Align2::CENTER_CENTER, "嘶嘶嘶……", FontId::proportional(22.0), Color32::WHITE);
        }
        _ => {}
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let tabs = [(ph::TOOLBOX, "百宝箱"), (ph::LIGHTBULB, "你知道吗"), (ph::TERMINAL_WINDOW, "日志"), (ph::INFO, "系统信息"), (ph::FLASK, "Beta")];
    let mut tab = app.more.tab;
    let th = app.theme.clone();
    tabbed(&th, ui, "more", &tabs, &mut tab, |ui, i| match i {
        0 => toolbox(app, ui),
        1 => tips(app, ui),
        2 => logs(app, ui),
        3 => sysinfo(app, ui),
        _ => super::beta::show(app, ui),
    });
    app.more.tab = tab;
}

fn toolbox(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    super::scroll_page(ui, "toolbox", |ui| {
        card(ui, &t, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("千万别点").size(20.0).strong());
                ui.label(weak(&t, format!("已经有人点了 {} 次", config::get().dont_click_count)));
                ui.add_space(6.0);
                let b = egui::Button::new(RichText::new(format!("{}  千万别点", ph::WARNING_OCTAGON)).size(18.0).color(Color32::WHITE)).fill(t.danger).min_size(Vec2::new(200.0, 52.0)).corner_radius(26);
                if ui.add(b).clicked() {
                    dont_click(app);
                }
                ui.add_space(6.0);
            });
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
        section(ui, &t, "清理", |ui| {
            ui.horizontal(|ui| {
                if ui.button("清理临时文件").clicked() {
                    let _ = std::fs::remove_dir_all(paths::tmp());
                    core::toast("已清理临时文件", ToastKind::Success);
                }
                if ui.button("清理所有 natives").clicked() {
                    for id in core::versions::installed() {
                        let _ = std::fs::remove_dir_all(paths::natives(&id));
                    }
                    core::toast("已清理", ToastKind::Success);
                }
            });
        });
    });
}

fn tips(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let all = {
        let mut v: Vec<String> = TIPS.iter().map(|s| s.to_string()).collect();
        v.extend(crate::plugins::tips());
        v
    };
    super::scroll_page(ui, "tips", |ui| {
        card(ui, &t, |ui| {
            ui.label(RichText::new(format!("{}  你知道吗", ph::LIGHTBULB)).size(18.0).strong().color(t.warn));
            ui.add_space(4.0);
            ui.label(RichText::new(app.current_tip()).size(16.0));
            if ui.button("换一条").clicked() {
                app.next_tip();
            }
        });
        section(ui, &t, &format!("全部 {} 条", all.len()), |ui| {
            for s in &all {
                ui.label(format!("• {s}"));
            }
        });
    });
}

fn logs(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let st = &mut app.more;
    if !st.levels_init {
        st.log_levels = [true, true, true, false];
        st.levels_init = true;
    }
    let procs = launch::processes();
    if procs.is_empty() {
        super::scroll_page(ui, "logs-empty", |ui| empty_state(ui, &t, ph::TERMINAL_WINDOW, "还没有启动过游戏"));
        return;
    }
    let cur = st.log_proc.and_then(|id| procs.iter().find(|p| p.id == id).cloned()).unwrap_or_else(|| procs.last().unwrap().clone());
    let full = ui.max_rect();
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink(14.0)));
    top.horizontal(|ui| {
        egui::ComboBox::from_id_salt("log-proc").selected_text(format!("{} (PID {})", cur.instance, cur.pid)).show_ui(ui, |ui| {
            for p in &procs {
                if ui.selectable_label(p.id == cur.id, format!("{} (PID {}){}", p.instance, p.pid, if p.running() { " · 运行中" } else { "" })).clicked() {
                    st.log_proc = Some(p.id);
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut st.log_filter).hint_text("过滤").desired_width(160.0));
        for (i, l) in ["信息", "警告", "错误", "调试"].iter().enumerate() {
            ui.checkbox(&mut st.log_levels[i], *l);
        }
        if ui.button(ph::COPY).on_hover_text("复制全部").clicked() {
            let s: Vec<String> = cur.log.lock().unwrap().iter().map(|(_, l)| l.clone()).collect();
            ui.ctx().copy_text(s.join("\n"));
        }
        if cur.running() && danger(ui, &t, "结束进程").clicked() {
            cur.kill();
        }
    });
    if let Some(c) = cur.crash.lock().unwrap().clone() {
        egui::Frame::NONE.fill(t.danger.gamma_multiply(0.12)).corner_radius(t.radius).inner_margin(10).show(&mut top, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("{}  游戏崩溃了 · 可能的原因", ph::WARNING)).strong().color(t.danger));
            for r in &c.reasons {
                ui.label(format!("• {r}"));
            }
            if let Some(f) = &c.report_file {
                if ui.link(format!("打开崩溃报告 {}", f.display())).clicked() {
                    let _ = open::that_detached(f);
                }
            }
        });
    }
    let lines = cur.log.lock().unwrap().clone();
    let q = st.log_filter.to_lowercase();
    let levels = st.log_levels;
    let filtered: Vec<&(launch::Level, String)> = lines
        .iter()
        .filter(|(lv, l)| {
            let ok = match lv {
                launch::Level::Info => levels[0],
                launch::Level::Warn => levels[1],
                launch::Level::Error => levels[2],
                launch::Level::Debug => levels[3],
            };
            ok && (q.is_empty() || l.to_lowercase().contains(&q))
        })
        .collect();
    egui::Frame::NONE.fill(if t.dark { Color32::from_rgb(18, 20, 24) } else { Color32::from_rgb(250, 251, 253) }).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(t.radius).inner_margin(8).show(&mut top, |ui| {
        let row_h = 16.0;
        egui::ScrollArea::both().stick_to_bottom(true).auto_shrink([false, false]).show_rows(ui, row_h, filtered.len(), |ui, range| {
            for (lv, l) in &filtered[range] {
                let c = match lv {
                    launch::Level::Error => t.danger,
                    launch::Level::Warn => t.warn,
                    launch::Level::Debug => t.weak,
                    _ => t.text,
                };
                ui.label(RichText::new(l.as_str()).monospace().color(c));
            }
        });
    });
}

fn sysinfo(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    super::scroll_page(ui, "sysinfo", |ui| {
        section(ui, &t, "系统", |ui| {
            for (k, v) in [
                ("启动器版本", core::VERSION.to_string()),
                ("系统", format!("{} {}", platform::os_display(), platform::os_version())),
                ("CPU 线程", platform::cpu_count().to_string()),
                ("内存", format!("{} MB（可用 {} MB）", platform::total_memory_mb(), platform::free_memory_mb())),
                ("游戏目录", paths::game().display().to_string()),
                ("数据目录", paths::data().display().to_string()),
                ("插件", crate::plugins::list().len().to_string()),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([100.0, 18.0], egui::Label::new(weak(&t, k)));
                    ui.label(v);
                });
            }
        });
    });
}
