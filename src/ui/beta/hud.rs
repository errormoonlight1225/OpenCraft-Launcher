use crate::core::config::{HudConfig, HudModule};
use crate::core::{agent, config, ToastKind};
use crate::ui::theme::Theme;
use crate::ui::widgets::{card, weak};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Stroke};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub(super) struct Editor {
    query: String,
    active_only: bool,
    tab: usize,
    original: Option<Vec<HudModule>>,
}

/// (id, 中文, English) for the HUD modules.
const MODULE_NAMES: &[(&str, &str, &str)] = &[
    ("death", "死亡信息", "Last death"),
    ("health", "生命与受伤", "Health & damage"),
    ("durability", "低耐久提醒", "Durability alert"),
    ("session", "本次游戏", "Session"),
    ("block", "目标方块", "Block info"),
    ("crosshair", "准星高亮", "Crosshair"),
    ("fps", "帧率", "FPS"),
    ("cps", "每秒点击", "CPS"),
    ("ping", "延迟", "Ping"),
    ("keystrokes", "按键显示", "Keystrokes"),
    ("coords", "坐标与朝向", "Coordinates"),
    ("toggles", "状态提示", "Toggle status"),
    ("clock", "时钟", "Clock"),
    ("server", "服务器地址", "Server address"),
    ("speed", "移动速度", "Speed"),
    ("day", "游戏天数", "Day counter"),
    ("memory", "内存", "Memory"),
    ("reach", "攻击距离", "Reach"),
    ("combo", "连击数", "Combo"),
    ("saturation", "饱和度", "Saturation"),
    ("items", "物品计数", "Item counter"),
    ("packs", "当前资源包", "Pack display"),
    ("waypoints", "路径点", "Waypoints"),
    ("effects", "药水效果", "Potion effects"),
    ("armor", "装备耐久", "Armor status"),
    ("target", "目标血量", "Target HUD"),
    ("compass", "指南针条", "Compass"),
];

/// GLFW key codes offered for the hotkeys.
fn key_choices() -> Vec<(i32, String)> {
    let mut v: Vec<(i32, String)> = (b'A'..=b'Z').map(|c| (c as i32, (c as char).to_string())).collect();
    v.extend((0..10).map(|n| (48 + n, n.to_string())));
    v.extend((1..=12).map(|n| (289 + n, format!("F{n}"))));
    v.extend([
        (344, "R Shift".to_string()),
        (340, "L Shift".into()),
        (345, "R Ctrl".into()),
        (342, "L Alt".into()),
        (346, "R Alt".into()),
        (258, "Tab".into()),
        (280, "Caps Lock".into()),
        (96, "`".into()),
        (-1, "—".into()),
    ]);
    v
}

fn key_name(code: i32) -> String {
    key_choices()
        .into_iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| n)
        .unwrap_or_else(|| format!("#{code}"))
}

fn key_combo(ui: &mut Ui, id: &str, code: &mut i32) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(key_name(*code))
        .width(90.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            for (c, n) in key_choices() {
                changed |= ui.selectable_value(code, c, n).changed();
            }
        });
    changed
}

fn save_hud(h: config::HudConfig) {
    config::update(|c| c.agent.hud = h);
    if let Err(e) = agent::write_hud() {
        crate::core::toast(format!("HUD · {e}"), ToastKind::Error);
    }
}

fn waypoint_list(ui: &mut Ui, t: &Theme, en: bool) {
    let mut list = crate::ui::cache::get("waypoints", agent::waypoints);
    if list.is_empty() {
        return;
    }
    let before = list.clone();
    egui::CollapsingHeader::new(format!("{} ({})", tr(en, "路径点", "Waypoints"), list.len()))
        .id_salt("hud-wps")
        .show(ui, |ui| {
            let mut remove = None;
            egui::Grid::new("hud-wp-grid")
                .num_columns(4)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (i, w) in list.iter_mut().enumerate() {
                        ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(140.0));
                        let world = w
                            .world
                            .strip_prefix("server:")
                            .map(|s| format!("{} {s}", tr(en, "服务器", "Server")))
                            .or_else(|| {
                                w.world
                                    .strip_prefix("world:")
                                    .map(|s| format!("{} {s}", tr(en, "存档", "World")))
                            })
                            .unwrap_or_else(|| w.world.clone());
                        ui.label(weak(t, format!("{world} · {}", w.dim.trim_start_matches("minecraft:"))));
                        ui.label(format!("{}, {}, {}", w.x, w.y, w.z));
                        if ui
                            .small_button(ph::TRASH)
                            .on_hover_text(tr(en, "删除", "Delete"))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
            if let Some(i) = remove {
                list.remove(i);
            }
        });
    if list != before {
        if let Err(e) = agent::save_waypoints(&list) {
            crate::core::toast(
                format!("{} {e}", tr(en, "保存路径点失败", "Could not save waypoint")),
                ToastKind::Error,
            );
        }
        crate::ui::cache::invalidate();
    }
}

const POSITIONS: &[(&str, &str, &str)] = &[
    ("tl", "左上", "Top left"),
    ("tc", "顶部居中", "Top center"),
    ("tr", "右上", "Top right"),
    ("ml", "左中", "Mid left"),
    ("mr", "右中", "Mid right"),
    ("bl", "左下", "Bottom left"),
    ("br", "右下", "Bottom right"),
];

fn tr<'a>(en: bool, zh: &'a str, english: &'a str) -> &'a str {
    if en {
        english
    } else {
        zh
    }
}

fn choice(ui: &mut Ui, id: &str, value: &mut String, options: &[(&str, &str, &str)], en: bool) {
    let (_, zh, eng) = options.iter().find(|o| o.0 == value).unwrap_or(&options[0]);
    egui::ComboBox::from_id_salt(id)
        .width(106.)
        .selected_text(tr(en, zh, eng))
        .show_ui(ui, |ui| {
            for &(key, zh, eng) in options {
                ui.selectable_value(value, key.to_owned(), tr(en, zh, eng));
            }
        });
}

pub(super) fn show(ui: &mut Ui, t: &Theme, editor: &mut Editor) {
    let cfg = config::get().agent;
    let mut h = cfg.hud;
    h.modules = h.modules();
    let before = h.clone();
    let mut on = cfg.ingame;
    card(ui, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("HUD").strong().size(21.).color(t.accent));
            ui.label(
                RichText::new(tr(h.lang == "en", "游戏内功能", "In-game features"))
                    .size(16.)
                    .strong(),
            );
            ui.label(weak(t, "BETA"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                choice(
                    ui,
                    "hud-lang",
                    &mut h.lang,
                    &[
                        ("auto", "跟随游戏 / Auto", "Auto"),
                        ("zh", "中文", "中文"),
                        ("en", "English", "English"),
                    ],
                    false,
                );
            });
        });
        let en = h.lang == "en";
        let l = |zh, eng| tr(en, zh, eng);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut on,
                RichText::new(l("启用游戏内功能", "Enable in-game features")).strong(),
            );
            ui.label(weak(
                t,
                l(
                    "原版 1.14.4+ · 下次启动游戏生效",
                    "Vanilla 1.14.4+ · Applies on next launch",
                ),
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(weak(t, l("布局预设", "Presets")));
            for &(zh, eng, layout) in PRESETS {
                if ui.button(l(zh, eng)).clicked() {
                    editor.original.get_or_insert_with(|| h.modules.clone());
                    apply_preset(&mut h.modules, layout);
                }
            }
            if editor.original.is_some() && ui.button(l("恢复原布局", "Restore original")).clicked() {
                h.modules = editor.original.take().unwrap();
            }
        });
        // Allow editing and previewing without injecting anything into the game.
        preview(ui, &h, en);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut h.enabled, l("HUD 与工具", "HUD & tools"));
            ui.checkbox(&mut h.background, l("半透明背景", "Background"));
            ui.label(l("文字与准星", "Text & crosshair"));
            let mut rgb = [(h.color >> 16) as u8, (h.color >> 8) as u8, h.color as u8];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                h.color = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
            }
        });
        ui.label(weak(
            t,
            if !on {
                l(
                    "仅预览 · 可以先调整布局，再启用游戏内功能。",
                    "Preview only · Set up your layout before enabling in-game features.",
                )
            } else if !h.enabled {
                l("HUD 与快捷工具已暂停。", "HUD and tools are paused.")
            } else {
                l(
                    "布局示意 · 已加载 HUD 的游戏约 1 秒后应用更改。",
                    "Layout preview · Running games with HUD apply changes in about a second.",
                )
            },
        ));
    });
    card(ui, t, |ui| {
        let en = h.lang == "en";
        let count = h.modules.iter().filter(|m| m.on).count();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut editor.tab,
                0,
                format!("{}   {count}/{}", tr(en, "模块", "Modules"), h.modules.len()),
            );
            ui.selectable_value(&mut editor.tab, 1, tr(en, "工具与快捷键", "Tools & keys"));
            ui.selectable_value(&mut editor.tab, 2, tr(en, "世界与路径点", "World & waypoints"));
        });
        ui.separator();
        match editor.tab {
            1 => tools(ui, t, &mut h, en),
            2 => world(ui, t, &mut h, en),
            _ => modules(ui, t, editor, &mut h, en),
        }
    });
    if on != cfg.ingame {
        config::update(|c| c.agent.ingame = on);
    }
    if h != before || (on && !cfg.ingame) {
        save_hud(h);
    }
}

type Preset = (&'static str, &'static str, &'static [(&'static str, &'static str)]);
const PRESETS: &[Preset] = &[
    (
        "生存",
        "Survival",
        &[
            ("coords", "tl"),
            ("health", "tl"),
            ("durability", "tl"),
            ("death", "tr"),
            ("waypoints", "tr"),
            ("compass", "tc"),
            ("effects", "ml"),
            ("armor", "mr"),
            ("session", "br"),
        ],
    ),
    (
        "对战",
        "Combat",
        &[
            ("fps", "tl"),
            ("cps", "tl"),
            ("keystrokes", "tl"),
            ("ping", "tr"),
            ("combo", "tr"),
            ("reach", "tr"),
            ("health", "tr"),
            ("target", "tc"),
            ("crosshair", "tc"),
            ("effects", "ml"),
            ("armor", "mr"),
            ("toggles", "br"),
        ],
    ),
    (
        "极简",
        "Minimal",
        &[("fps", "tl"), ("coords", "tr"), ("durability", "br")],
    ),
];

fn apply_preset(modules: &mut [HudModule], layout: &[(&str, &str)]) {
    for m in modules.iter_mut() {
        let entry = layout.iter().find(|(id, _)| *id == m.id);
        m.on = entry.is_some();
        if let Some((_, pos)) = entry {
            m.pos = (*pos).into();
        }
    }
    modules.sort_by_key(|m| layout.iter().position(|(id, _)| *id == m.id).unwrap_or(layout.len()));
}

fn preview(ui: &mut Ui, h: &HudConfig, en: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 158.), egui::Sense::hover());
    let p = ui.painter_at(r);
    let rgb = Color32::from_rgb;
    p.rect_filled(r, 8., rgb(25, 36, 66));
    // A stepped skyline with a square moon, drawn locally at every window width.
    for i in 0..36 {
        let x = ((i * 71 + 37) % 101) as f32 / 101.;
        let y = ((i * 43 + 11) % 61) as f32;
        p.rect_filled(
            Rect::from_min_size(r.min + vec2(x * r.width(), y + 6.), vec2(2., 2.)),
            0.,
            rgb(139, 165, 197),
        );
    }
    let moon = r.min + vec2(r.width() * 0.68, 44.);
    p.rect_filled(
        Rect::from_center_size(moon, vec2(32., 32.)),
        3.,
        Color32::from_white_alpha(15),
    );
    p.rect_filled(Rect::from_center_size(moon, vec2(22., 22.)), 1., rgb(255, 228, 174));
    for (layer, fill) in [rgb(52, 79, 111), rgb(34, 77, 91), rgb(17, 49, 62)].iter().enumerate() {
        let n = (r.width() / 14.).ceil() as usize;
        for i in 0..n {
            let x = i as f32;
            let wave = (x * 0.31 + layer as f32 * 3.).sin() * 16. + (x * 0.79).cos() * 6.;
            let y = r.top() + 78. + layer as f32 * 27. + (wave / 7.).round() * 7.;
            p.rect_filled(
                Rect::from_min_max(
                    pos2(r.left() + 14. * x, y),
                    pos2(r.left() + 14. * (x + 1.), r.bottom() - 1.),
                ),
                0.,
                *fill,
            );
        }
    }
    let c = r.center();
    let ink = rgb((h.color >> 16) as u8, (h.color >> 8) as u8, h.color as u8);
    for dir in [vec2(5., 0.), vec2(0., 5.)] {
        p.line_segment([c - dir, c + dir], Stroke::new(1.5, Color32::WHITE));
    }
    if h.modules.iter().any(|m| m.id == "crosshair" && m.on) {
        for x in [-10., 10.] {
            p.line_segment([c + vec2(x, -4.), c + vec2(x, 4.)], Stroke::new(2., ink));
        }
    }
    for &(pos, _, _) in POSITIONS {
        let labels: Vec<_> = h
            .modules
            .iter()
            .filter(|m| m.on && m.pos == pos && m.id != "crosshair")
            .filter_map(|m| MODULE_NAMES.iter().find(|o| o.0 == m.id))
            .map(|&(_, zh, eng)| tr(en, zh, eng))
            .collect();
        let Some(first) = labels.first() else { continue };
        let label = if labels.len() > 1 {
            format!("{first}  +{}", labels.len() - 1)
        } else {
            first.to_string()
        };
        let x = match &pos[1..] {
            "l" => r.left() + 10.,
            "r" => r.right() - 10.,
            _ => c.x,
        };
        let y = match &pos[..1] {
            "t" => r.top() + 20.,
            "b" => r.bottom() - 20.,
            _ => c.y,
        };
        let align = match &pos[1..] {
            "l" => Align2::LEFT_CENTER,
            "r" => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        let galley = p.layout_no_wrap(label, FontId::proportional(12.), ink);
        let rect = align.anchor_size(pos2(x, y), galley.size());
        if h.background {
            p.rect_filled(rect.expand2(vec2(6., 4.)), 4., Color32::from_black_alpha(160));
        }
        p.galley(rect.min, galley, ink);
        ui.interact(rect.expand(4.), ui.scope_id().with(pos), egui::Sense::hover())
            .on_hover_text(labels.join("\n"));
    }
}

// Only swap entries that share an anchor. A hidden or unrelated module
// elsewhere in the global list must not consume a click.
fn neighbor(modules: &[HudModule], i: usize, up: bool) -> Option<usize> {
    let m = &modules[i];
    let same = |&j: &usize| {
        let other = &modules[j];
        other.pos == m.pos && other.id != "crosshair" && (!m.on || other.on)
    };
    if up {
        (0..i).rev().find(same)
    } else {
        ((i + 1)..modules.len()).find(same)
    }
}

fn modules(ui: &mut Ui, t: &Theme, editor: &mut Editor, h: &mut HudConfig, en: bool) {
    let l = |zh, eng| tr(en, zh, eng);
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut editor.query)
                .desired_width(190.)
                .hint_text(l("搜索模块 / Search", "Search / 搜索模块")),
        );
        if !editor.query.is_empty() && ui.small_button(ph::X).clicked() {
            editor.query.clear();
        }
        ui.checkbox(&mut editor.active_only, l("仅已启用", "Enabled only"));
    });
    let query = editor.query.trim().to_lowercase();
    let mut swap = None;
    let mut found = false;
    ui.spacing_mut().item_spacing.y = 5.;
    for i in 0..h.modules.len() {
        let m = &h.modules[i];
        if editor.active_only && !m.on {
            continue;
        }
        let Some(&(_, zh, eng)) = MODULE_NAMES.iter().find(|o| o.0 == m.id) else {
            continue;
        };
        if !zh.contains(&query) && !eng.to_lowercase().contains(&query) && !m.id.contains(&query) {
            continue;
        }
        found = true;
        let up = neighbor(&h.modules, i, true);
        let down = neighbor(&h.modules, i, false);
        let m = &mut h.modules[i];
        ui.push_id(&m.id, |ui| {
            let fill = if m.on { t.accent.gamma_multiply(0.09) } else { t.side };
            let frame = egui::Frame::new().fill(fill).corner_radius(6.).inner_margin(8);
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.checkbox(&mut m.on, RichText::new(l(zh, eng)).strong());
                    if !en && ui.available_width() > 380. {
                        ui.label(weak(t, eng).size(12.));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m.id == "crosshair" {
                            ui.label(weak(t, l("屏幕中心", "Center")));
                            return;
                        }
                        ui.spacing_mut().button_padding.x = 7.;
                        let buttons = [
                            (down, ph::ARROW_DOWN, l("同一位置下移", "Move down here")),
                            (up, ph::ARROW_UP, l("同一位置上移", "Move up here")),
                        ];
                        for (idx, icon, tip) in buttons {
                            let button = ui.add_enabled(idx.is_some(), egui::Button::new(icon));
                            if button.on_hover_text(tip).clicked() {
                                swap = idx.map(|j| (i, j));
                            }
                        }
                        choice(ui, "pos", &mut m.pos, POSITIONS, en);
                    });
                });
                let hint = module_hint(&m.id, en);
                if !hint.is_empty() {
                    ui.label(weak(t, hint).size(12.));
                }
            });
        });
    }
    if let Some((i, j)) = swap {
        h.modules.swap(i, j);
    }
    if !found {
        ui.label(weak(t, l("没有匹配的模块", "No matching modules")));
    }
}

fn module_hint(id: &str, en: bool) -> &'static str {
    let l = |zh, eng| tr(en, zh, eng);
    match id {
        "death" => l(
            "显示上次死亡坐标和经过时间。同维度指引回程，断线后清空。",
            "Last death location and elapsed time. Find your way back in the same dimension. Clears on disconnect.",
        ),
        "health" => l(
            "生命值低至 25% 时标红，受伤后显示两秒损失值。",
            "Turns red at 25% HP. Shows health lost for two seconds.",
        ),
        "durability" => l(
            "主手物品剩余耐久不超过 10% 或仅剩 1 点时提醒。",
            "Warns at 10% durability or one use left on the main-hand item.",
        ),
        "session" => l("显示本次追踪时长与死亡次数。", "Time and deaths since tracking began."),
        "block" => l(
            "显示准星所指方块的名称与坐标。",
            "Name and coordinates of the block under the crosshair.",
        ),
        "crosshair" => l(
            "在原版准星两侧加上高亮标记。",
            "Add colored marks beside the vanilla crosshair.",
        ),
        _ => "",
    }
}

fn tools(ui: &mut Ui, t: &Theme, h: &mut HudConfig, en: bool) {
    let l = |zh, eng| tr(en, zh, eng);
    ui.horizontal_wrapped(|ui| {
        ui.label(l("显示或隐藏 HUD", "Show or hide HUD"));
        key_combo(ui, "hud", &mut h.key_hud);
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut h.fullbright, l("默认开启夜视", "Fullbright on start"));
        ui.label(l("切换", "Toggle"));
        key_combo(ui, "fb", &mut h.key_fullbright);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(l("按住缩放", "Hold to zoom"));
        key_combo(ui, "zoom", &mut h.key_zoom);
        ui.add(egui::Slider::new(&mut h.zoom_factor, 2..=10).suffix("×"));
        ui.checkbox(&mut h.zoom_scroll, l("滚轮调节", "Scroll to zoom"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut h.freelook, l("按住自由视角", "Hold for freelook"));
        key_combo(ui, "fl", &mut h.key_freelook);
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut h.toggle_sprint, l("切换疾跑", "Toggle sprint"));
        ui.checkbox(&mut h.toggle_sneak, l("切换潜行", "Toggle sneak"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(l("添加路径点", "Add waypoint"));
        key_combo(ui, "wp", &mut h.key_waypoint);
    });
    let keys = [
        h.key_hud,
        h.key_zoom,
        h.key_fullbright,
        h.key_waypoint,
        if h.freelook { h.key_freelook } else { -1 },
    ];
    for (i, k) in keys.iter().enumerate() {
        if *k >= 0 && keys[..i].contains(k) && !keys[i + 1..].contains(k) {
            ui.colored_label(
                t.warn,
                format!(
                    "{}  ·  {}",
                    key_name(*k),
                    l("快捷键重复，请重新分配", "Key conflict. Choose a different key.")
                ),
            );
        }
    }
    ui.label(weak(
        t,
        l(
            "快捷键仅在菜单和聊天框关闭时生效。请遵守服务器对夜视、缩放等功能的规定。",
            "Keys work outside menus and chat. Check server rules before using fullbright or zoom.",
        ),
    ));
}

fn world(ui: &mut Ui, t: &Theme, h: &mut HudConfig, en: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(en, "时间", "Time"));
        choice(
            ui,
            "time",
            &mut h.time,
            &[
                ("off", "不改", "Off"),
                ("day", "早晨", "Morning"),
                ("noon", "正午", "Noon"),
                ("sunset", "黄昏", "Sunset"),
                ("night", "夜晚", "Night"),
                ("midnight", "午夜", "Midnight"),
            ],
            en,
        );
        ui.label(tr(en, "天气", "Weather"));
        choice(
            ui,
            "weather",
            &mut h.weather,
            &[
                ("off", "不改", "Off"),
                ("clear", "晴天", "Clear"),
                ("rain", "下雨", "Rain"),
                ("thunder", "雷雨", "Thunder"),
            ],
            en,
        );
    });
    ui.label(weak(
        t,
        tr(
            en,
            "仅改变本地画面，不影响服务器。",
            "These changes are only visible to you.",
        ),
    ));
    ui.separator();
    ui.label(format!(
        "{}  ·  {}",
        tr(en, "添加路径点", "Add waypoint"),
        key_name(h.key_waypoint)
    ));
    waypoint_list(ui, t, en);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_keep_every_module_and_use_valid_positions() {
        let mut modules = HudConfig::default().modules();
        for &(_, _, layout) in PRESETS {
            apply_preset(&mut modules, layout);
            let enabled: Vec<_> = modules
                .iter()
                .filter(|m| m.on)
                .map(|m| (m.id.as_str(), m.pos.as_str()))
                .collect();
            assert_eq!(enabled, layout);
            assert_eq!(modules.len(), MODULE_NAMES.len());
            assert!(modules.iter().all(|m| POSITIONS.iter().any(|p| p.0 == m.pos)));
        }
    }

    #[test]
    fn old_settings_preserve_custom_order_and_disable_new_features() {
        let mut h = HudConfig::default();
        h.modules.retain(|m| m.id == "fps" || m.id == "armor");
        h.modules.reverse();
        h.modules[0].pos = "bl".into();
        let updated = h.modules();
        assert_eq!(&updated[..2], &h.modules);
        for id in ["death", "health", "durability", "session", "crosshair", "block"] {
            assert!(!updated.iter().find(|m| m.id == id).unwrap().on);
        }
    }

    #[test]
    fn preview_and_controls_fit_narrow_panels() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let mut h = HudConfig::default();
        for en in [false, true] {
            let theme = Theme::preset(crate::ui::theme::Layout::Pcl, en);
            theme.apply(&ctx);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(430.);
                preview(ui, &h, en);
                modules(ui, &theme, &mut editor, &mut h, en);
                tools(ui, &theme, &mut h, en);
                assert!(
                    ui.min_rect().width() <= 431.,
                    "panel expanded to {}",
                    ui.min_rect().width()
                );
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn module_catalog_matches_config() {
        let modules = HudConfig::default().modules();
        assert_eq!(modules.len(), MODULE_NAMES.len());
        for m in modules {
            assert_eq!(MODULE_NAMES.iter().filter(|n| n.0 == m.id).count(), 1);
            assert!(POSITIONS.iter().any(|p| p.0 == m.pos));
        }
    }
    #[test]
    fn reorder_skips_other_anchors_inactive_and_reticle() {
        let mut modules = HudConfig::default().modules();
        for (i, m) in modules.iter_mut().take(5).enumerate() {
            m.on = i != 2;
            m.pos = if i == 1 { "tr" } else { "tl" }.into();
        }
        modules[3].id = "crosshair".into();
        assert_eq!(neighbor(&modules, 0, false), Some(4));
        assert_eq!(neighbor(&modules, 4, true), Some(0));
        assert_eq!(neighbor(&modules, 0, true), None);
    }
}
