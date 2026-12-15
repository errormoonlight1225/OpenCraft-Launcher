//! 更多 → Beta: experimental features. For now: 服务器地图下载.

use super::widgets::*;
use super::App;
use crate::core::{instances, platform, worlddl, ToastKind};
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;

#[derive(Default)]
pub struct State {
    inst: String,
    job: Async<String>,
    agreed: bool,
}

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
                        ui.label(RichText::new("服务器地图下载").size(17.0).strong());
                        ui.label(RichText::new(" BETA ").size(11.0).color(egui::Color32::WHITE).background_color(t.warn));
                    });
                    ui.label(weak(&t, "把你在服务器里加载过的区块保存成单人存档。由开源的地图下载模组完成，启动器负责挑选兼容的版本、安装并说明用法。"));
                });
            });
        });

        section(ui, &t, "使用前请注意", |ui| {
            ui.label(RichText::new(format!("{}  很多服务器禁止下载地图，违反规则可能被封禁。只下载你有权保存的地图（例如自己的服务器，或服主明确允许）。", ph::WARNING)).color(t.warn));
            ui.label(weak(&t, "· 只能保存你的客户端已经加载过的区块：想要哪片区域，就要亲自走到那里。"));
            ui.label(weak(&t, "· 箱子等容器的内容需要打开过才会被保存；实体、地图画等取决于模组。"));
            ui.label(weak(&t, "· 服务器端的插件数据（领地、商店、权限等）不会也无法被下载。"));
            ui.checkbox(&mut st.agreed, "我明白，并且只会下载我有权保存的地图");
        });

        section(ui, &t, "为实例安装地图下载模组", |ui| {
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

fn ago(ms: u64) -> String {
    let s = platform::now_ms().saturating_sub(ms) / 1000;
    match s {
        0..=59 => "刚刚".into(),
        60..=3599 => format!("{} 分钟前", s / 60),
        3600..=86399 => format!("{} 小时前", s / 3600),
        _ => format!("{} 天前", s / 86400),
    }
}
