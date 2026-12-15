//! More: toolbox (千万别点), tips (你知道吗), game logs & crash analysis, Beta.

use super::widgets::*;
use super::App;
use crate::core::{self, config, launch, paths, platform, ToastKind};
use egui::{Color32, RichText, Ui, Vec2};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    pub sub: Sub,
    pub log_proc: Option<u64>,
    log_filter: String,
    log_levels: [bool; 4],
    levels_init: bool,
    pub beta: super::beta::State,
    luck: Option<(u32, &'static str)>,
}

pub const TIPS: &[&str] = &[
    "按住 F3 + T 可以重新加载资源包，F3 + G 显示区块边界。",
    "同时按 F3 + H 可以在物品提示中显示高级信息（耐久、ID）。",
    "下载卡住时可以在「设置 → 下载」切换到 BMCLAPI 镜像。",
    "实例开启「版本隔离」后，存档和模组互不影响。",
    "在「实例 → 服务器同步」里填入服主提供的清单地址，进服前会自动同步模组。",
    "Lua 插件可以修改启动参数、添加页面、注册主题，甚至改写整个启动流程。",
    "插件源只是一个 index.json，你可以在 GitHub 上托管自己的插件源。",
    "游戏崩溃后，「设置 → 查看日志」会自动分析常见的崩溃原因。",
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

/// Effects of 「千万别点」. They act on the page itself and always end by
/// returning it to normal (the transform is recomputed every frame).
const PRANK_EFFECTS: &[(&str, f64)] = &[
    ("缩小页面", 4.0),
    ("抖动", 2.5),
    ("漂移", 4.0),
    ("心跳", 3.0),
    ("彩虹", 3.5),
    ("飞走", 3.0),
];

/// The 「千万别点」 button: ask first (every answer is 「确定」).
pub fn dont_click(app: &mut App) {
    if app.prank.until <= app.frame_time {
        app.prank_dialog.open = true;
    }
}

/// Called when one of the three 「确定」 is pressed.
pub fn dont_click_confirmed(app: &mut App) {
    let n = config::get().dont_click_count + 1;
    config::update(|c| c.dont_click_count = n);
    // Never the same effect twice in a row.
    let mut kind = ((platform::now_ms() / 7) % PRANK_EFFECTS.len() as u64) as u32;
    if kind == app.prank.kind && n > 1 {
        kind = (kind + 1) % PRANK_EFFECTS.len() as u32;
    }
    let dur = PRANK_EFFECTS[kind as usize].1;
    app.prank = super::Prank { kind, until: app.frame_time + dur, started: app.frame_time };
    if n == 10 {
        core::toast("成就解锁：手贱的冒险家（点了 10 次「千万别点」）", ToastKind::Success);
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Page transform for the running effect; identity when none is running.
pub fn prank_transform(p: &super::Prank, now: f64, full: egui::Rect) -> egui::emath::TSTransform {
    use egui::emath::TSTransform;
    if p.until <= now {
        return TSTransform::IDENTITY;
    }
    let el = (now - p.started) as f32;
    let dur = (p.until - p.started) as f32;
    let t = (el / dur).clamp(0.0, 1.0);
    let c = full.center().to_vec2();
    // scale `s` around the page centre, then move by `o`
    let make = |s: f32, o: Vec2| TSTransform::new(c * (1.0 - s) + o, s);
    match p.kind {
        0 => {
            // shrink to a third, hold, grow back
            let k = if t < 0.3 { smooth(t / 0.3) } else if t > 0.7 { 1.0 - smooth((t - 0.7) / 0.3) } else { 1.0 };
            make(1.0 - 0.68 * k, Vec2::ZERO)
        }
        1 => {
            let a = 14.0 * (1.0 - t);
            let k = el * 55.0;
            make(1.0, Vec2::new(k.sin() * a, (k * 1.37).cos() * a * 0.6))
        }
        2 => {
            let env = (t * std::f32::consts::PI).sin();
            let ang = t * std::f32::consts::TAU * 1.5;
            make(1.0 - 0.15 * env, Vec2::new(ang.cos() - 1.0, ang.sin()) * 110.0 * env)
        }
        3 => {
            let beat = (el * 7.0).sin().max(0.0).powi(6);
            make(1.0 + 0.07 * beat * (1.0 - t), Vec2::ZERO)
        }
        5 => {
            // fly out to the right, come back in from the left
            let w = full.width() + 40.0;
            let x = if t < 0.5 { smooth(t / 0.5) * w } else { -w * (1.0 - smooth((t - 0.5) / 0.5)) };
            make(1.0, Vec2::new(x, 0.0))
        }
        _ => TSTransform::IDENTITY,
    }
}

/// Effects that paint over the page (only the rainbow wash).
pub fn draw_prank_overlay(app: &mut App, ctx: &egui::Context) {
    let p = &app.prank;
    if p.until <= app.frame_time || p.kind != 4 {
        return;
    }
    let el = (app.frame_time - p.started) as f32;
    let t = el / (p.until - p.started) as f32;
    let fade = (t * std::f32::consts::PI).sin();
    let hue = (el * 0.5) % 1.0;
    let c: Color32 = egui::ecolor::Hsva::new(hue, 0.9, 1.0, 0.22 * fade).into();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("prank-wash")));
    painter.rect_filled(ctx.content_rect(), 0.0, c);
}

/// Sub-pages of the 更多 / 工具 page. Named instead of indexed so links
/// from other pages stay right when the list differs per layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sub {
    /// 联机大厅 — only listed here in the PCL layout (PCL CE puts 联机 under 工具).
    Lobby,
    #[default]
    Toolbox,
    Tips,
    Beta,
    Store,
    Installed,
    Sources,
}

impl Sub {
    pub fn is_plugin(self) -> bool {
        matches!(self, Sub::Store | Sub::Installed | Sub::Sources)
    }
}

/// (sub, icon, label) in display order, plus group headings (first index, title).
/// PCL mirrors PCL CE's 工具 page: 【联机】大厅 /【奇妙小工具】百宝箱.
fn layout(pcl: bool) -> (Vec<(Sub, &'static str, &'static str)>, Vec<(usize, &'static str)>) {
    let mut v = Vec::new();
    let mut groups = Vec::new();
    if pcl {
        groups.push((0, "联机"));
        v.push((Sub::Lobby, ph::LINK, "大厅"));
    }
    groups.push((v.len(), if pcl { "奇妙小工具" } else { "工具" }));
    v.push((Sub::Toolbox, ph::TOOLBOX, "百宝箱"));
    v.push((Sub::Tips, ph::LIGHTBULB, "你知道吗"));
    v.push((Sub::Beta, ph::FLASK, "Beta"));
    groups.push((v.len(), "插件"));
    v.push((Sub::Store, ph::STOREFRONT, "插件商店"));
    v.push((Sub::Installed, ph::PUZZLE_PIECE, "已安装插件"));
    v.push((Sub::Sources, ph::BROADCAST, "插件源"));
    (v, groups)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pcl = app.theme.layout == super::theme::Layout::Pcl;
    let (subs, groups) = layout(pcl);
    let tabs: Vec<(&str, &str)> = subs.iter().map(|(_, i, l)| (*i, *l)).collect();
    let mut tab = subs.iter().position(|(s, _, _)| *s == app.more.sub).unwrap_or_else(|| subs.iter().position(|(s, _, _)| *s == Sub::Toolbox).unwrap());
    let th = app.theme.clone();
    super::tabbed_groups(&th, ui, "more", &tabs, &groups, &mut tab, |ui, i| match subs[i].0 {
        Sub::Lobby => super::netpage::show(app, ui),
        Sub::Toolbox => toolbox(app, ui),
        Sub::Tips => tips(app, ui),
        Sub::Beta => super::beta::show(app, ui),
        Sub::Store => super::plugins::store(app, ui),
        Sub::Installed => super::plugins::installed(app, ui),
        Sub::Sources => super::plugins::source_list(app, ui),
    });
    app.more.sub = subs[tab].0;
}

/// 今日人品: a stable 0–100 value per player per day (Beijing time).
fn luck_today() -> (u32, &'static str) {
    let day = (platform::now_ms() / 1000 + 8 * 3600) / 86400;
    let who = core::accounts::selected().map(|a| a.name).unwrap_or_default();
    let h = core::net::sha256_bytes(format!("{day}:{who}").as_bytes());
    let v = (u64::from_str_radix(&h[..8], 16).unwrap_or(0) % 101) as u32;
    let word = match v {
        100 => "满分！今天做什么都能成",
        90..=99 => "大吉，适合开新存档",
        70..=89 => "吉，挖矿多半出钻石",
        50..=69 => "平平无奇的一天",
        30..=49 => "小凶，记得多存几次档",
        10..=29 => "凶，下矿前先插好火把",
        _ => "大凶，今天还是建房子吧",
    };
    (v, word)
}

fn toolbox(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    super::scroll_page(ui, "toolbox", |ui| {
        section(ui, &t, "百宝箱", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  今日人品", ph::DICE_FIVE)).clicked() {
                    app.more.luck = Some(luck_today());
                }
                if ui.button(format!("{}  清理游戏垃圾", ph::BROOM)).on_hover_text("删除临时文件和已解压的 natives，下次启动会自动重新解压").clicked() {
                    let _ = std::fs::remove_dir_all(paths::tmp());
                    for id in core::versions::installed() {
                        let _ = std::fs::remove_dir_all(paths::natives(&id));
                    }
                    core::toast("已清理临时文件和 natives", ToastKind::Success);
                }
                let dont = egui::Button::new(RichText::new(format!("{}  千万别点", ph::WARNING)).color(t.danger));
                if ui.add(dont).clicked() {
                    dont_click(app);
                }
            });
            if let Some((v, word)) = app.more.luck {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("今日人品：{v}")).strong().color(if v >= 70 { t.success } else if v >= 30 { t.text } else { t.danger }));
                    ui.label(weak(&t, word));
                });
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

pub(super) fn logs(app: &mut App, ui: &mut Ui) {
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

pub(super) fn sysinfo(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    super::scroll_page(ui, "sysinfo", |ui| {
        section(ui, &t, "系统", |ui| {
            let rows = [
                ("启动器版本", core::VERSION.to_string()),
                ("系统", format!("{} {}", platform::os_display(), platform::os_version())),
                ("CPU 线程", platform::cpu_count().to_string()),
                ("内存", format!("{} MB（可用 {} MB）", platform::total_memory_mb(), platform::free_memory_mb())),
                ("插件", crate::plugins::list().len().to_string()),
            ];
            for (k, v) in rows {
                row(ui, &t, k, |ui| {
                    ui.add(egui::Label::new(v).truncate());
                });
            }
            // Paths can be very long: keep them on one line, cut with "…",
            // full path on hover, click to open the folder.
            for (k, p) in [("游戏目录", paths::game()), ("数据目录", paths::data())] {
                row(ui, &t, k, |ui| {
                    let r = ui.add(egui::Label::new(p.display().to_string()).truncate().sense(egui::Sense::click()));
                    if r.on_hover_text(format!("{}\n点击打开", p.display())).clicked() {
                        paths::open_path(&p);
                    }
                });
            }
        });
    });
}

fn row(ui: &mut Ui, t: &super::theme::Theme, k: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized([100.0, 18.0], egui::Label::new(weak(t, k)));
        // Give the value exactly the space that is left so it never pushes
        // the card wider than the page.
        let w = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(w, 18.0), egui::Layout::left_to_right(egui::Align::Center), value);
    });
}
