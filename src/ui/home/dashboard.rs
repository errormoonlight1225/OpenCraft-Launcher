//! Shared home content. Keep each layout's account and launch controls intact.
use super::*;
use egui::{pos2, vec2, CursorIcon, StrokeKind};

pub(super) fn line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(1.));
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(rect.left_center() - vec2(0., galley.size().y * 0.5), galley, color);
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let selected = app.home.selected_instance();
    banner(app, ui, selected.as_ref());
    shortcuts(app, ui);
    running_card(app, ui);
    recent(app, ui, selected.as_ref());
    tip_card(app, ui);
}

pub(super) fn banner(app: &mut App, ui: &mut Ui, selected: Option<&Instance>) {
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(width, (width * 0.229).clamp(142., 204.)), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    // Keep the cabin and sun in frame as the window changes aspect ratio.
    let aspect = r.aspect_ratio() / (420. / 108.);
    let uv = if aspect <= 1. {
        Rect::from_min_max(pos2(1. - aspect, 0.), pos2(1., 1.))
    } else {
        Rect::from_center_size(pos2(0.5, 0.5), vec2(1., 1. / aspect))
    };
    ui.painter().rect_filled(r, 13., Color32::from_rgb(12, 29, 52));
    egui::Image::new(egui::include_image!("../../../assets/lake.png"))
        .texture_options(egui::TextureOptions::NEAREST)
        .uv(uv)
        .corner_radius(13.)
        .paint_at(ui, r);
    let p = ui.painter();
    let left = r.left() + 22.;
    let center = r.center().y;
    let cap = if selected.is_some() {
        "当前游戏"
    } else {
        "OPEN CRAFT"
    };
    p.text(
        pos2(left, center - 44.),
        Align2::LEFT_CENTER,
        cap,
        FontId::proportional(13.),
        Color32::from_rgb(152, 227, 238),
    );
    let name = selected.map_or("开始你的冒险", |i| i.id.as_str());
    let title = Rect::from_min_size(pos2(left, center - 34.), vec2(width * 0.46, 34.));
    line(ui, title, name, 23., Color32::WHITE);
    let detail = selected.map_or_else(|| "安装第一个 Minecraft 版本".into(), |i| i.display_loader());
    line(
        ui,
        title.translate(vec2(0., 27.)),
        &detail,
        13.,
        Color32::from_rgb(210, 225, 246),
    );
    let button = Rect::from_min_size(pos2(left, center + 31.), vec2(110., 30.));
    let resp = ui.interact(button, ui.scope_id().with("choose-game"), Sense::click());
    let (icon, label) = if selected.is_some() {
        (ph::CUBE, "切换版本")
    } else {
        (ph::DOWNLOAD_SIMPLE, "安装游戏")
    };
    ui.painter().rect_filled(
        button,
        7.,
        Color32::from_white_alpha(if resp.hovered() { 65 } else { 32 }),
    );
    ui.painter().rect_stroke(
        button,
        7.,
        Stroke::new(1., Color32::from_white_alpha(80)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        button.center(),
        Align2::CENTER_CENTER,
        format!("{icon}  {label}"),
        FontId::proportional(14.),
        Color32::WHITE,
    );
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        if selected.is_some() {
            app.go(Page::Instances)
        } else {
            app.download.tab = 0;
            app.go(Page::Download)
        }
    }
}

fn shortcuts(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let items = [
        (ph::DOWNLOAD_SIMPLE, "安装版本", 0x3578db),
        (ph::PUZZLE_PIECE, "下载 Mod", 0x8058cd),
        (ph::PACKAGE, "整合包", 0xc57523),
        (ph::STOREFRONT, "插件商店", 0x138767),
        (ph::GLOBE_HEMISPHERE_WEST, "多人联机", 0x157f9c),
        (ph::GAME_CONTROLLER, "游戏 HUD", 0xd05b76),
    ];
    let gap = 8.;
    let cols = if ui.available_width() < 470. { 3 } else { 6 };
    let w = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
    for (row, chunk) in items.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (col, &(icon, name, rgb)) in chunk.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 70.), Sense::click());
                let color = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                let color = if t.dark {
                    mix(color, Color32::WHITE, 0.32)
                } else {
                    color
                };
                let p = ui.painter();
                p.rect_filled(
                    r,
                    10.,
                    if resp.hovered() {
                        mix(t.panel, color, 0.1)
                    } else {
                        t.panel
                    },
                );
                p.rect_stroke(
                    r,
                    10.,
                    Stroke::new(1., if resp.hovered() { color } else { t.border }),
                    StrokeKind::Inside,
                );
                p.text(
                    r.center() - vec2(0., 11.),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(24.),
                    color,
                );
                p.text(
                    r.center() + vec2(0., 15.),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(13.),
                    t.text,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    match row * cols + col {
                        n @ 0..=2 => {
                            app.download.tab = n;
                            app.go(Page::Download);
                        }
                        3 => {
                            app.more.sub = super::super::more::Sub::Store;
                            app.go(Page::Plugins);
                        }
                        4 => app.go(Page::Network),
                        _ => {
                            app.more.beta.show_agent = false;
                            app.open_more(super::super::more::Sub::Beta);
                        }
                    }
                }
            }
        });
    }
}

fn recent(app: &mut App, ui: &mut Ui, selected: Option<&Instance>) {
    let t = app.theme.clone();
    let rows: Vec<_> = app.home.list.iter().take(5).cloned().collect();
    if rows.is_empty() {
        return;
    }
    card(ui, &t, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("最近游玩").strong().size(16.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(format!("所有版本  {}  {}", app.home.list.len(), ph::CARET_RIGHT))
                    .clicked()
                {
                    app.go(Page::Instances);
                }
            });
        });
        ui.spacing_mut().item_spacing.y = 4.;
        for i in &rows {
            let active = selected.is_some_and(|s| s.id == i.id);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
            let play = Rect::from_center_size(r.right_center() - vec2(24., 0.), vec2(36., 32.));
            let hit = Rect::from_min_max(r.min, pos2(play.left() - 4., r.bottom()));
            let row = ui.interact(hit, ui.scope_id().with(("select", &i.id)), Sense::click());
            let run = ui.interact(play, ui.scope_id().with(("launch", &i.id)), Sense::click());
            let p = ui.painter();
            if active || row.hovered() {
                p.rect_filled(r, 8., if active { t.accent.gamma_multiply(0.10) } else { t.hover });
            }
            let (icon, color) = loader_icon(&i.loader);
            let tile = Rect::from_center_size(r.left_center() + vec2(26., 0.), Vec2::splat(34.));
            p.rect_filled(tile, 8., color);
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(21.),
                Color32::WHITE,
            );
            let at = r.min + vec2(55., 5.);
            let w = r.width() - 200.;
            let name = Rect::from_min_size(at, vec2(w, 21.));
            let time = if i.settings.last_played == 0 {
                "尚未启动".to_string()
            } else {
                human_ago(i.settings.last_played)
            };
            p.text(
                play.left_center() - vec2(16., 0.),
                Align2::RIGHT_CENTER,
                time,
                FontId::proportional(12.),
                t.weak,
            );
            let running = running_of(&i.id).is_some();
            let ink = if running { t.danger } else { t.accent };
            p.rect_filled(play, 7., ink.gamma_multiply(if run.hovered() { 0.23 } else { 0.09 }));
            p.text(
                play.center(),
                Align2::CENTER_CENTER,
                if running { ph::STOP } else { ph::PLAY },
                FontId::proportional(17.),
                ink,
            );
            line(ui, name, &i.id, 14., t.text);
            line(ui, name.translate(vec2(0., 20.)), &i.display_loader(), 12., t.weak);
            if row
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&i.id)
                .clicked()
            {
                select_instance(&i.id);
            }
            if run
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if running { "结束游戏" } else { "启动游戏" })
                .clicked()
            {
                select_instance(&i.id);
                launch_or_kill(app, Some(i));
            }
        }
    });
}
