//! 更多 → Beta: experimental features: OpenCraft Agent (AI control over MCP,
//! F9 world download in vanilla) and 服务器地图下载 with mods.

use super::widgets::*;
use super::App;
use crate::core::{agent, config, instances, platform, worlddl, ToastKind};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    inst: String,
    job: Async<String>,
    agreed: bool,
    agent_agreed: bool,
}

/// Bump when the notice below changes materially.
const AGENT_NOTICE: u32 = 1;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    if app.more.beta.job.poll() {
        match app.more.beta.job.value.take() {
            Some(Ok(what)) => crate::core::toast(format!("已安装 {what}，启动游戏后即可使用"), ToastKind::Success),
            Some(Err(e)) => crate::core::toast(e, ToastKind::Error),
            None => {}
        }
    }
    let list = super::cache::get("instances", instances::list);
    let st = &mut app.more.beta;
    if !list.iter().any(|i| i.id == st.inst) {
        st.inst = app.home.selected_instance().map(|i| i.id).or_else(|| list.first().map(|i| i.id.clone())).unwrap_or_default();
    }
    super::scroll_page(ui, "beta", |ui| {
        card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::FLASK).size(26.0).color(t.accent));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("测试版功能").size(17.0).strong());
                        ui.label(RichText::new(" BETA ").size(11.0).color(egui::Color32::WHITE).background_color(t.warn));
                    });
                    ui.label(weak(&t, "还在打磨中的功能。可能会有问题，欢迎反馈。"));
                });
            });
        });

        ingame_section(ui, &t);

        agent_section(ui, &t, st);

        section(ui, &t, "服务器地图下载：使用前请注意", |ui| {
            ui.label(RichText::new(format!("{}  很多服务器禁止下载地图，违反规则可能被封禁。只下载你有权保存的地图（例如自己的服务器，或服主明确允许）。", ph::WARNING)).color(t.warn));
            ui.label(weak(&t, "· 只能保存你的客户端已经加载过的区块：想要哪片区域，就要亲自走到那里。"));
            ui.label(weak(&t, "· 箱子等容器的内容需要打开过才会被保存；实体、地图画等取决于模组。"));
            ui.label(weak(&t, "· 服务器端的插件数据（领地、商店、权限等）不会也无法被下载。"));
            ui.checkbox(&mut st.agreed, "我明白，并且只会下载我有权保存的地图");
        });

        section(ui, &t, "服务器地图下载（模组版）", |ui| {
            ui.label(weak(&t, "原版 1.18 及以上的实例可以直接用上面 OpenCraft Agent 的 F9 下载，不需要模组。下面适用于 Fabric / Forge 等装了模组加载器的实例：由开源的地图下载模组完成，启动器负责挑选兼容的版本、安装并说明用法。"));
            ui.add_space(4.0);
            if list.is_empty() {
                ui.label(weak(&t, "还没有实例，先去「下载」安装一个带 Fabric / Forge 的版本。"));
                return;
            }
            ui.horizontal(|ui| {
                ui.label("实例");
                egui::ComboBox::from_id_salt("beta-inst").selected_text(&st.inst).width(260.0).show_ui(ui, |ui| {
                    for i in &list {
                        ui.selectable_value(&mut st.inst, i.id.clone(), format!("{}  ({} {})", i.id, i.mc_version, instances::loader_name(&i.loader)));
                    }
                });
            });
            let Some(inst) = list.iter().find(|i| i.id == st.inst) else { return };
            ui.add_space(4.0);
            match super::cache::get(&format!("wdl:{}", inst.id), || worlddl::installed(inst)) {
                Some((ci, file, enabled)) => {
                    let c = &worlddl::CANDIDATES[ci];
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ph::CHECK_CIRCLE).color(if enabled { t.success } else { t.weak }));
                        ui.label(RichText::new(format!("已安装 {}", c.name)).strong());
                        ui.label(weak(&t, if enabled { file.clone() } else { format!("{file}（已停用）") }));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if enabled { "停用" } else { "启用" };
                            if ui.button(label).on_hover_text("改名为 .disabled / 改回；下次启动生效").clicked() {
                                if let Some(m) = instances::list_mods(inst).into_iter().find(|m| m.file == file) {
                                    if let Err(e) = instances::toggle_mod(inst, &m) {
                                        crate::core::toast(e.0, ToastKind::Error);
                                    }
                                }
                                super::cache::invalidate();
                            }
                            ui.hyperlink_to("模组页面", worlddl::modrinth_url(c.slug));
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("怎么用").strong());
                    ui.add(egui::Label::new(c.usage).wrap());
                }
                None => {
                    ui.label(weak(&t, format!("将从 Modrinth 依次查找支持 Minecraft {} + {} 的：{}。会一并安装必需的前置（如 Fabric API）。", inst.mc_version, instances::loader_name(&inst.loader), worlddl::CANDIDATES.iter().map(|c| c.name).collect::<Vec<_>>().join("、"))));
                    ui.horizontal(|ui| {
                        let busy = st.job.busy;
                        ui.add_enabled_ui(st.agreed && !busy, |ui| {
                            if primary(ui, &t, format!("{}  查找并安装", ph::DOWNLOAD_SIMPLE)).clicked() {
                                let id = inst.id.clone();
                                st.job.start(move || worlddl::install(&id).map_err(|e| e.0));
                            }
                        });
                        if busy {
                            ui.spinner();
                            ui.label("正在查找兼容版本…");
                        } else if !st.agreed {
                            ui.label(weak(&t, "请先勾选上面的确认"));
                        }
                    });
                }
            }
        });

        let Some(inst) = list.iter().find(|i| i.id == st.inst) else { return };
        section(ui, &t, "已保存的存档", |ui| {
            let saves = super::cache::get(&format!("wdl-saves:{}", inst.id), || worlddl::saves(inst));
            if saves.is_empty() {
                ui.label(weak(&t, "这个实例还没有存档。"));
            }
            for (name, ms) in saves.iter().take(12) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::GLOBE_HEMISPHERE_EAST).color(t.accent));
                    ui.label(name);
                    ui.label(weak(&t, ago(*ms)));
                });
            }
            if ui.button(format!("{}  打开存档文件夹", ph::FOLDER_OPEN)).clicked() {
                let _ = open::that_detached(worlddl::saves_dir(inst));
            }
        });
    });
}

fn mcp_command() -> String {
    // inside an AppImage current_exe() is a temporary mount; use the image itself
    std::env::var("APPIMAGE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "opencraft-launcher".into()))
}

fn code_block(ui: &mut Ui, t: &super::theme::Theme, title: &str, code: &str) {
    ui.horizontal(|ui| {
        ui.label(weak(t, title));
        if ui.small_button(format!("{}  复制", ph::COPY)).clicked() {
            ui.ctx().copy_text(code.to_string());
            crate::core::toast("已复制", ToastKind::Success);
        }
    });
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(code).monospace().size(12.0)).wrap());
    });
    ui.add_space(4.0);
}

fn agent_section(ui: &mut Ui, t: &super::theme::Theme, st: &mut State) {
    let cfg = config::get().agent;
    let accepted = cfg.accepted >= AGENT_NOTICE;
    section(ui, t, "OpenCraft Agent（AI 控制 · 地图下载）", |ui| {
        ui.label(weak(t, "启动原版实例时由启动器自动注入，像 Lunar 一样不需要 Fabric / Forge。支持 Minecraft 1.14.4 到最新版（地图下载需要 1.18 及以上）；装了模组加载器的实例不会注入。"));
        ui.add_space(6.0);
        if !accepted {
            ui.label(RichText::new(format!("{}  使用前请注意", ph::WARNING)).strong().color(t.warn));
            ui.label("· AI 控制能做玩家能做的一切：走动、挖放方块、打开箱子、点菜单、发聊天和命令。它可能做出你不想要的操作，请在能承担后果的存档或服务器里使用，并留意它在做什么。");
            ui.label("· 很多服务器把自动操作（机器人）和下载地图视为作弊，可能导致封禁。只在允许的服务器上使用，例如你自己的服务器。");
            ui.label("· 只有你自己电脑上的 MCP 客户端（如 Claude Desktop、Claude Code）能连上游戏，连接需要每次启动随机生成的密钥。");
            ui.checkbox(&mut st.agent_agreed, "我已了解，并对使用后果负责");
            ui.add_enabled_ui(st.agent_agreed, |ui| {
                if primary(ui, t, "同意并继续").clicked() {
                    config::update(|c| c.agent.accepted = AGENT_NOTICE);
                }
            });
            return;
        }
        let mut mcp = cfg.mcp;
        if ui.checkbox(&mut mcp, RichText::new("AI 控制（MCP）").strong()).changed() {
            config::update(|c| c.agent.mcp = mcp);
        }
        ui.label(weak(t, "      让 AI 通过 MCP 看到游戏画面、读取状态，并像玩家一样操作。"));
        let mut wdl = cfg.worlddl;
        if ui.checkbox(&mut wdl, RichText::new("F9 地图下载").strong()).changed() {
            config::update(|c| c.agent.worlddl = wdl);
        }
        ui.label(weak(t, "      游戏里按 F9 开始，再按一次停止并保存为单人存档；打开过的箱子会连同物品一起保存。退出服务器时也会自动保存。"));
        if mcp || wdl {
            ui.label(weak(t, "改动在下次启动游戏时生效。"));
        }

        if mcp {
            ui.add_space(8.0);
            ui.label(RichText::new("连接 AI").strong());
            let exe = mcp_command();
            let claude_code = format!("claude mcp add opencraft -- \"{exe}\" --mcp");
            let desktop = serde_json::to_string_pretty(&serde_json::json!({"mcpServers": {"opencraft": {"command": exe, "args": ["--mcp"]}}})).unwrap_or_default();
            code_block(ui, t, "Claude Code：在终端运行", &claude_code);
            code_block(ui, t, "Claude Desktop 等其他 MCP 客户端：加入配置文件（如 claude_desktop_config.json）", &desktop);
            ui.label(weak(t, "然后让 AI 启动一个原版实例（launch_game），或者你先在启动器里启动游戏，AI 会自动连上。"));
            ui.add_space(6.0);
            let running = super::cache::get("agent-sessions", agent::sessions);
            if running.is_empty() {
                ui.label(weak(t, format!("{}  现在没有已连接的游戏", ph::PLUGS)));
            }
            for s in &running {
                ui.label(RichText::new(format!("{}  {}（Minecraft {}）已就绪", ph::PLUGS_CONNECTED, s.instance, s.version)).color(t.success));
            }
        }
        ui.add_space(4.0);
        if ui.small_button("重新查看使用须知").clicked() {
            config::update(|c| c.agent.accepted = 0);
            st.agent_agreed = false;
        }
    });
}

/// (id, 中文, English) for the HUD modules.
const MODULE_NAMES: &[(&str, &str, &str)] = &[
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
    ("items", "物品计数（弓箭）", "Item counter"),
    ("packs", "当前资源包", "Pack display"),
    ("waypoints", "路径点", "Waypoints"),
    ("effects", "药水效果", "Potion effects"),
    ("armor", "装备耐久", "Armor status"),
    ("target", "目标血量", "Target HUD"),
    ("compass", "指南针条", "Compass"),
];

const POSITIONS: &[(&str, &str)] = &[("tl", "左上"), ("tr", "右上"), ("ml", "左中"), ("mr", "右中"), ("bl", "左下"), ("br", "右下"), ("tc", "顶部居中")];

/// GLFW key codes offered for the hotkeys.
fn key_choices() -> Vec<(i32, String)> {
    let mut v: Vec<(i32, String)> = (b'A'..=b'Z').map(|c| (c as i32, (c as char).to_string())).collect();
    v.extend((0..10).map(|n| (48 + n, n.to_string())));
    v.extend((1..=12).map(|n| (289 + n, format!("F{n}"))));
    v.extend([(344, "右 Shift".to_string()), (340, "左 Shift".into()), (345, "右 Ctrl".into()), (342, "左 Alt".into()), (346, "右 Alt".into()), (258, "Tab".into()), (280, "Caps Lock".into()), (96, "`".into()), (-1, "不使用".into())]);
    v
}

fn key_name(code: i32) -> String {
    key_choices().into_iter().find(|(c, _)| *c == code).map(|(_, n)| n).unwrap_or_else(|| format!("#{code}"))
}

fn key_combo(ui: &mut Ui, id: &str, code: &mut i32) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(key_name(*code)).width(90.0).height(320.0).show_ui(ui, |ui| {
        for (c, n) in key_choices() {
            changed |= ui.selectable_value(code, c, n).changed();
        }
    });
    changed
}

fn save_hud(h: config::HudConfig) {
    config::update(|c| c.agent.hud = h);
    if let Err(e) = agent::write_hud() {
        log::warn!("hud.json: {e}");
    }
}

/// 游戏内功能: HUD modules and tools in the style of PvP clients, in English and Chinese.
fn ingame_section(ui: &mut Ui, t: &super::theme::Theme) {
    let cfg = config::get().agent;
    section(ui, t, "游戏内功能 · In-game features", |ui| {
        ui.label(weak(t, "类似 Lunar Client 的游戏内 HUD 和小工具，由启动器注入，不需要 Fabric / Forge。支持原版 1.14.4 到最新版。游戏内文字有中文和英文（默认跟随游戏语言）。"));
        ui.label(weak(t, "In-game HUD and tools like Lunar Client, injected by the launcher with no mod loader. Vanilla 1.14.4 and later; English and Chinese."));
        ui.add_space(6.0);
        let mut on = cfg.ingame;
        if ui.checkbox(&mut on, RichText::new("启用游戏内功能 / Enable").strong()).changed() {
            config::update(|c| c.agent.ingame = on);
            if on {
                let _ = agent::write_hud();
            }
        }
        ui.label(weak(t, "      开关在下次启动游戏时生效；下面的设置在游戏运行时约 1 秒内生效。"));
        if !on {
            return;
        }
        let mut h = cfg.hud.clone();
        h.modules = h.modules();
        let before = h.clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut h.enabled, "显示 HUD / Show HUD");
            ui.add_space(12.0);
            ui.label("语言 Language");
            let lang = match h.lang.as_str() {
                "en" => "English",
                "zh" => "中文",
                _ => "跟随游戏 / Auto",
            };
            egui::ComboBox::from_id_salt("hud-lang").selected_text(lang).show_ui(ui, |ui| {
                ui.selectable_value(&mut h.lang, "auto".to_string(), "跟随游戏 / Auto");
                ui.selectable_value(&mut h.lang, "en".to_string(), "English");
                ui.selectable_value(&mut h.lang, "zh".to_string(), "中文");
            });
        });
        ui.horizontal(|ui| {
            ui.label("文字颜色 Text colour");
            let mut rgb = [(h.color >> 16) as u8, (h.color >> 8) as u8, h.color as u8];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                h.color = (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32;
            }
            ui.add_space(12.0);
            ui.checkbox(&mut h.background, "半透明背景 / Background");
        });

        ui.add_space(8.0);
        ui.label(RichText::new("HUD 模块 / Modules").strong());
        egui::Grid::new("hud-mods").num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
            let n = h.modules.len();
            for i in 0..n {
                let id = h.modules[i].id.clone();
                let (cn, en) = MODULE_NAMES.iter().find(|(m, ..)| *m == id).map(|(_, c, e)| (*c, *e)).unwrap_or((id.as_str(), id.as_str()));
                ui.checkbox(&mut h.modules[i].on, format!("{cn} / {en}"));
                let pos = POSITIONS.iter().find(|(p, _)| *p == h.modules[i].pos).map(|(_, n)| *n).unwrap_or("左上");
                egui::ComboBox::from_id_salt(format!("hud-pos-{id}")).selected_text(pos).width(70.0).show_ui(ui, |ui| {
                    for (p, name) in POSITIONS {
                        ui.selectable_value(&mut h.modules[i].pos, p.to_string(), *name);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new(ph::ARROW_UP).small()).on_hover_text("上移（同一位置内的顺序）").clicked() {
                        h.modules.swap(i, i - 1);
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new(ph::ARROW_DOWN).small()).on_hover_text("下移").clicked() {
                        h.modules.swap(i, i + 1);
                    }
                });
                ui.end_row();
            }
        });

        ui.add_space(8.0);
        ui.label(RichText::new("小工具 / Tools").strong());
        ui.horizontal(|ui| {
            ui.label("缩放 Zoom：按住");
            key_combo(ui, "hud-key-zoom", &mut h.key_zoom);
            ui.label("倍数");
            ui.add(egui::Slider::new(&mut h.zoom_factor, 2..=10).suffix("×"));
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut h.fullbright, "夜视（高亮度）Fullbright");
            ui.label(weak(t, "游戏内切换"));
            key_combo(ui, "hud-key-fb", &mut h.key_fullbright);
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut h.toggle_sprint, "切换疾跑 Toggle sprint");
            ui.add_space(8.0);
            ui.checkbox(&mut h.toggle_sneak, "切换潜行 Toggle sneak");
            ui.label(weak(t, "（按一次疾跑/潜行键开启，再按一次关闭）"));
        });
        ui.horizontal(|ui| {
            ui.label("显示/隐藏 HUD Show/hide");
            key_combo(ui, "hud-key-hud", &mut h.key_hud);
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut h.freelook, "自由视角 Freelook：按住");
            key_combo(ui, "hud-key-fl", &mut h.key_freelook);
            ui.label(weak(t, "（环顾四周，移动方向不变）"));
        });
        ui.checkbox(&mut h.zoom_scroll, "缩放时用滚轮调倍数 / Scroll to zoom");
        ui.horizontal(|ui| {
            ui.label("时间 Time");
            let times = [("off", "不改 / Off"), ("day", "早晨 / Morning"), ("noon", "正午 / Noon"), ("sunset", "黄昏 / Sunset"), ("night", "夜晚 / Night"), ("midnight", "午夜 / Midnight")];
            let cur = times.iter().find(|(k, _)| *k == h.time).map(|(_, n)| *n).unwrap_or("不改 / Off");
            egui::ComboBox::from_id_salt("hud-time").selected_text(cur).show_ui(ui, |ui| {
                for (k, n) in times {
                    ui.selectable_value(&mut h.time, k.to_string(), n);
                }
            });
            ui.add_space(8.0);
            ui.label("天气 Weather");
            let ws = [("off", "不改 / Off"), ("clear", "晴天 / Clear"), ("rain", "下雨 / Rain"), ("thunder", "雷雨 / Thunder")];
            let cur = ws.iter().find(|(k, _)| *k == h.weather).map(|(_, n)| *n).unwrap_or("不改 / Off");
            egui::ComboBox::from_id_salt("hud-weather").selected_text(cur).show_ui(ui, |ui| {
                for (k, n) in ws {
                    ui.selectable_value(&mut h.weather, k.to_string(), n);
                }
            });
            ui.label(weak(t, "（只改你自己看到的）"));
        });
        ui.horizontal(|ui| {
            ui.label("添加路径点 Add waypoint");
            key_combo(ui, "hud-key-wp", &mut h.key_waypoint);
            ui.label(weak(t, "（在当前位置添加，HUD 会显示方向和距离）"));
        });
        waypoint_list(ui, t);
        ui.label(weak(t, "快捷键只在没有打开菜单或聊天框时生效。夜视在打开菜单时会暂时恢复原亮度，所以不会写进游戏设置。部分服务器不允许夜视、缩放等功能，请遵守服务器规则。"));
        if h != before {
            save_hud(h);
        }
    });
}

fn waypoint_list(ui: &mut Ui, t: &super::theme::Theme) {
    let mut list = super::cache::get("waypoints", agent::waypoints);
    if list.is_empty() {
        return;
    }
    let before = list.clone();
    egui::CollapsingHeader::new(format!("路径点 / Waypoints（{}）", list.len())).id_salt("hud-wps").show(ui, |ui| {
        let mut remove = None;
        egui::Grid::new("hud-wp-grid").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
            for (i, w) in list.iter_mut().enumerate() {
                ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(140.0));
                let world = w.world.strip_prefix("server:").map(|s| format!("服务器 {s}")).or_else(|| w.world.strip_prefix("world:").map(|s| format!("存档 {s}"))).unwrap_or_else(|| w.world.clone());
                ui.label(weak(t, format!("{world} · {}", w.dim.trim_start_matches("minecraft:"))));
                ui.label(format!("{}, {}, {}", w.x, w.y, w.z));
                if ui.small_button(ph::TRASH).on_hover_text("删除").clicked() {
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
            crate::core::toast(format!("保存路径点失败：{e}"), ToastKind::Error);
        }
        super::cache::invalidate();
    }
}

fn ago(ms: u64) -> String {
    let s = platform::now_ms().saturating_sub(ms) / 1000;
    match s {
        0..=59 => "刚刚".into(),
        60..=3599 => format!("{} 分钟前", s / 60),
        3600..=86399 => format!("{} 小时前", s / 3600),
        _ => format!("{} 天前", s / 86400),
    }
}
