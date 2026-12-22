//! OpenCraft's own desktop shell. Keep the existing pages, launch and account state shared.
use super::*;
use egui::{pos2, vec2, CursorIcon, Response, StrokeKind, UiBuilder};

// Keep animation state separate from widget IDs. Returning to a page (or
// quickly backtracking) must restart its transition without losing focus.
fn enter(ui: &Ui, lane: egui::Id, key: egui::Id, reduced: bool) -> f32 {
    let now = ui.input(|i| i.time);
    let start = ui.ctx().data_mut(|d| {
        let old = d.get_temp_mut_or(lane, (key, now - 1.0));
        if old.0 != key {
            *old = (key, now);
        }
        old.1
    });
    if reduced {
        return 1.;
    }
    let t = ((now - start) / 0.21).clamp(0., 1.) as f32;
    if t < 1. {
        ui.ctx().request_repaint();
    }
    1. - (1. - t).powi(3)
}

fn hover(ui: &Ui, r: &Response, reduced: bool) -> f32 {
    if reduced {
        f32::from(r.hovered())
    } else {
        ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.14)
    }
}

fn text(ui: &Ui, rect: Rect, s: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(1.));
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(rect.left_center() - vec2(0., galley.size().y / 2.), galley, color);
}

fn hit(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn glyph(ui: &Ui, at: egui::Pos2, icon: &str, size: f32, color: Color32) {
    ui.painter()
        .text(at, Align2::CENTER_CENTER, icon, FontId::proportional(size), color);
}

fn navigation(app: &mut App, ui: &mut Ui, side: Rect, narrow: bool) {
    let t = app.theme.clone();
    let p = ui.painter().clone();
    let reduced = config::get().reduce_motion;
    p.rect_filled(side, 0., t.side);
    p.vline(side.right(), side.y_range(), Stroke::new(1., t.border));
    let brand = Rect::from_min_size(side.min, vec2(side.width(), 68.));
    app.title_bar_interact(ui, brand);
    let x = if narrow { side.center().x } else { side.left() + 35. };
    let logo = Rect::from_center_size(pos2(x, brand.center().y), Vec2::splat(35.));
    p.rect_filled(logo, 11., t.accent);
    glyph(ui, logo.center(), ph::CUBE, 25., t.accent_text);
    if !narrow {
        text(
            ui,
            Rect::from_min_size(logo.right_top() + vec2(10., -2.), vec2(110., 22.)),
            "OpenCraft",
            18.,
            t.text,
        );
        text(
            ui,
            Rect::from_min_size(logo.right_top() + vec2(10., 20.), vec2(110., 16.)),
            &format!("v{}", core::VERSION),
            11.5,
            t.weak,
        );
    }
    let profile = Rect::from_min_size(side.left_bottom() + vec2(10., -67.), vec2(side.width() - 20., 55.));
    let list = Rect::from_min_max(brand.left_bottom() + vec2(10., 5.), profile.right_top() - vec2(0., 8.));
    let mut nav = ui.new_child(UiBuilder::new().max_rect(list).id_salt("oc-nav"));
    nav.set_clip_rect(list);
    nav.spacing_mut().item_spacing.y = 3.;
    let pages = [
        (Page::Home, ph::HOUSE, "主页"),
        (Page::Instances, ph::STACK, "游戏库"),
        (Page::Download, ph::DOWNLOAD_SIMPLE, "下载中心"),
        (Page::Network, ph::USERS, "多人联机"),
        (Page::Plugins, ph::PUZZLE_PIECE, "插件"),
        (Page::More, ph::TOOLBOX, "工具箱"),
        (Page::Settings, ph::GEAR_SIX, "设置"),
    ];
    egui::ScrollArea::vertical()
        .id_salt("navigation")
        .auto_shrink([false, false])
        .show(&mut nav, |ui| {
            let mut row = |ui: &mut Ui, page: Page, icon: &str, label: &str| {
                let on = app.page == page || (page == Page::Instances && matches!(app.page, Page::Instance(_)));
                let (r, resp) = ui.allocate_exact_size(
                    vec2(ui.available_width(), if side.height() < 565. { 37. } else { 42. }),
                    Sense::click(),
                );
                let c = if on { t.accent } else { t.weak };
                let f = hover(ui, &resp, reduced);
                ui.painter()
                    .rect_filled(r, 11., if on { mix(t.side, t.accent, 0.13) } else { mix(t.side, t.hover, f) });
                if on {
                    let y = if reduced {
                        r.center().y
                    } else {
                        ui.ctx()
                            .animate_value_with_time(ui.scope_id().with("selection"), r.center().y, 0.19)
                    };
                    ui.painter()
                        .rect_filled(Rect::from_center_size(pos2(r.left() + 2., y), vec2(4., 21.)), 2., t.accent);
                }
                glyph(
                    ui,
                    pos2(if narrow { r.center().x } else { r.left() + 25. }, r.center().y),
                    icon,
                    20.,
                    c,
                );
                if !narrow {
                    text(ui, r.with_min_x(r.left() + 48.), label, 14.5, if on { c } else { t.text });
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked() {
                    if page == Page::More {
                        app.more.sub = more::Sub::Toolbox;
                    }
                    app.go(page);
                }
            };
            for (n, (page, icon, label)) in pages.into_iter().enumerate() {
                if n == 4 {
                    ui.add_space(9.);
                    ui.separator();
                    ui.add_space(9.);
                }
                row(ui, page, icon, label);
            }
            for (plugin, id, name, _) in crate::plugins::pages() {
                row(ui, Page::Plugin(plugin, id), ph::PLUG, &name);
            }
        });
    p.hline(profile.x_range(), profile.top() - 5., Stroke::new(1., t.border));
    let account = core::accounts::selected();
    let mut resp = hit(ui, profile, "profile");
    if resp.hovered() || app.page == Page::Accounts {
        p.rect_filled(profile, 10., t.hover);
    }
    let face = Rect::from_center_size(
        pos2(if narrow { profile.center().x } else { profile.left() + 24. }, profile.center().y),
        Vec2::splat(32.),
    );
    if account.is_some() {
        let mut av = ui.new_child(UiBuilder::new().max_rect(face));
        resp = resp.union(app.avatar(&mut av, account.as_ref(), 32.));
    } else {
        glyph(ui, face.center(), ph::USER_CIRCLE_PLUS, 29., t.accent);
    }
    if !narrow {
        let name = account.as_ref().map_or("添加账户", |a| a.name.as_str());
        let sub = account.as_ref().map_or("登录后启动游戏", |a| a.kind_name());
        let label = profile.with_min_x(face.right() + 10.).with_max_x(profile.right() - 21.);
        text(ui, label.translate(vec2(0., -9.)), name, 14., t.text);
        text(ui, label.translate(vec2(0., 10.)), sub, 12., t.weak);
        glyph(ui, profile.right_center() - vec2(11., 0.), ph::CARET_UP_DOWN, 13., t.weak);
    }
    if account.is_none() {
        if resp.on_hover_text("添加账户").clicked() {
            app.go(Page::Accounts);
        }
    } else {
        egui::Popup::menu(&resp).width(215.).show(|ui| {
            ui.spacing_mut().button_padding = vec2(9., 7.);
            egui::ScrollArea::vertical().max_height(190.).show(ui, |ui| {
                for a in core::accounts::list() {
                    let active = account.as_ref().is_some_and(|selected| a.id == selected.id);
                    if ui.selectable_label(active, format!("{}  ·  {}", a.name, a.kind_name())).clicked() {
                        core::accounts::select(&a.id);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button(format!("{}  添加或管理账户", ph::USERS)).clicked() {
                app.go(Page::Accounts);
                ui.close();
            }
        });
    }
}

pub(super) fn shell(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let t = app.theme.clone();
    let narrow = full.width() < 900.;
    let w = if narrow {
        68.
    } else if full.width() < 930. {
        164.
    } else {
        184.
    };
    navigation(app, ui, full.with_max_x(full.left() + w), narrow);
    let main = full.with_min_x(full.left() + w);
    let bar = main.with_max_y(main.top() + 62.);
    app.title_bar_interact(ui, bar);
    let mut x = bar.left() + 24.;
    if app.page != Page::Home {
        let r = Rect::from_center_size(pos2(x + 9., bar.center().y), Vec2::splat(30.));
        let back = hit(ui, r, "back");
        if back.hovered() {
            ui.painter().rect_filled(r, 9., t.hover);
        }
        glyph(ui, r.center(), ph::ARROW_LEFT, 20., t.text);
        if back.clicked() {
            app.back();
        }
        x += 38.;
    }
    let title = match app.page {
        Page::Home => core::accounts::selected().map_or_else(|| "欢迎来到 OpenCraft".to_string(), |a| format!("欢迎回来，{}", a.name)),
        Page::Download => "下载中心".into(),
        Page::Instances => "游戏库".into(),
        Page::Network => "多人联机".into(),
        Page::More => "工具箱".into(),
        _ => app.page.title(),
    };
    let btns = if config::get().native_titlebar { 0. } else { 132. };
    let right = bar.right() - btns - 18.;
    text(ui, bar.with_min_x(x).with_max_x(right - 175.), &title, 19., t.text);
    if narrow {
        text(
            ui,
            bar.with_min_x(right - 163.).with_max_x(right - 78.),
            &format!("v{}", core::VERSION),
            12.,
            t.weak,
        );
    }
    for (n, (icon, label)) in [
        (ph::CLOCK_COUNTER_CLOCKWISE, "软件更新"),
        (if t.dark { ph::SUN } else { ph::MOON }, "切换明暗模式"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_center_size(pos2(right - 17. - 39. * n as f32, bar.center().y), Vec2::splat(32.));
        let b = hit(ui, r, ("action", n));
        if b.hovered() {
            ui.painter().rect_filled(r, 10., t.hover);
        }
        glyph(ui, r.center(), icon, 19., t.weak);
        if b.on_hover_text(label).clicked() {
            if n == 0 {
                app.settings.tab = settings::TAB_UPDATE;
                app.go(Page::Settings);
            } else {
                config::update(|c| c.mode = if t.dark { "light" } else { "dark" }.into());
            }
        }
    }
    if btns > 0. {
        let r = Rect::from_center_size(pos2(bar.right() - btns * 0.5, bar.center().y), vec2(btns, 36.));
        let mut controls = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        app.window_buttons(&mut controls, t.weak, t.hover, 0);
    }
    let progress = enter(
        ui,
        egui::Id::unique("oc-page"),
        egui::Id::unique(&app.page),
        config::get().reduce_motion,
    );
    let mut content = ui.new_child(
        UiBuilder::new()
            .max_rect(main.with_min_y(bar.bottom() + 14. * (1. - progress)))
            .id_salt(("oc", app.page.title())),
    );
    content.set_clip_rect(content.max_rect());
    content.multiply_opacity(0.28 + progress * 0.72);
    app.page_body(&mut content);
}

pub(super) fn tabs(ui: &mut Ui, t: &Theme, id: &str, tabs: &[(&str, &str)], current: &mut usize, body: impl FnOnce(&mut Ui, usize)) {
    let full = ui.max_rect();
    let mut strip = ui.new_child(UiBuilder::new().max_rect(full.shrink2(vec2(18., 0.))).id_salt((id, "oc-tabs")));
    let top = strip
        .horizontal_wrapped(|ui| {
            for (i, (icon, name)) in tabs.iter().enumerate() {
                let active = *current == i;
                let fg = if active { t.accent } else { t.weak };
                let b = egui::Button::new(RichText::new(format!("{icon}  {name}")).color(fg))
                    .fill(if active {
                        mix(t.panel, t.accent, 0.13)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(68., 32.));
                let r = ui.add(b);
                if r.clicked() {
                    *current = i;
                }
            }
        })
        .response
        .rect;
    let progress = enter(
        ui,
        ui.scope_id().with((id, "transition")),
        ui.scope_id().with(*current),
        config::get().reduce_motion,
    );
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(full.with_min_y(top.bottom() + 12. + (1. - progress) * 9.))
            .id_salt((id, *current)),
    );
    inner.set_clip_rect(inner.max_rect());
    inner.multiply_opacity(0.35 + 0.65 * progress);
    body(&mut inner, *current);
}

fn version_picker(app: &mut App, button: &Response, current: &str) {
    if button.clicked() {
        app.home.version_search.clear();
    }
    egui::Popup::menu(button)
        .width(312.)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            ui.spacing_mut().button_padding = vec2(10., 7.);
            let search = ui.add(egui::TextEdit::singleline(&mut app.home.version_search).hint_text("搜索版本或加载器"));
            if button.clicked() {
                search.request_focus();
            }
            let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let query = app.home.version_search.trim().to_lowercase();
            let mut count = 0;
            egui::ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for game in &app.home.list {
                    if !query.is_empty() && !format!("{} {}", game.id, game.display_loader()).to_lowercase().contains(&query) {
                        continue;
                    }
                    count += 1;
                    let selected = game.id == current;
                    let button = egui::Button::selectable(selected, &game.id).truncate();
                    let pick = ui.add_sized([ui.available_width(), 32.], button).on_hover_text(format!(
                        "{} · {}",
                        game.id,
                        game.display_loader()
                    ));
                    if pick.clicked() || (enter && count == 1) {
                        home::select_instance(&game.id);
                        ui.close();
                    }
                }
                if count == 0 {
                    ui.label("没有匹配的版本");
                }
            });
            ui.separator();
            if ui.button(format!("{}  安装新版本", ph::PLUS)).clicked() {
                ui.close();
                app.download.tab = 0;
                app.go(Page::Download);
            }
            if ui.button(format!("{}  管理游戏库", ph::STACK)).clicked() {
                ui.close();
                app.go(Page::Instances);
            }
        });
}

pub(super) fn home_page(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let selected = app.home.selected_instance();
    let reduced = config::get().reduce_motion;
    egui::ScrollArea::vertical()
        .id_salt("oc-home")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 24,
                    right: 24,
                    top: 0,
                    bottom: 22,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let width = ui.available_width();
                    let height = (width / 3.).clamp(206., (ui.ctx().content_rect().height() - 411.).clamp(206., 346.));
                    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    ui.painter().rect_filled(r, 19., Color32::from_rgb(22, 25, 55));
                    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(1., (3. / r.aspect_ratio()).min(1.)));
                    egui::Image::new(egui::include_image!("../../assets/valley.jpg"))
                        .show_loading_spinner(false)
                        .uv(uv)
                        .corner_radius(19.)
                        .paint_at(ui, r);
                    let x = r.left() + 30.;
                    let mid = r.center().y;
                    let small = Color32::from_rgb(207, 217, 255);
                    let heading = selected.as_ref().map_or("开始新的冒险", |i| i.id.as_str());
                    let caption = selected
                        .as_ref()
                        .map_or_else(|| "安装游戏，或从已有的启动器迁移".into(), |i| i.display_loader());
                    let fade = enter(ui, ui.scope_id().with("version-slide"), ui.scope_id().with(heading), reduced);
                    let row =
                        |y: f32| Rect::from_center_size(pos2(x + width * 0.215 + (1. - fade) * 18., mid + y), vec2(width * 0.43, 32.));
                    text(
                        ui,
                        row(-68.),
                        if selected.is_some() {
                            "MINECRAFT    /    JAVA 版"
                        } else {
                            "OPENCRAFT    /    JAVA 版"
                        },
                        12.5,
                        small,
                    );
                    text(
                        ui,
                        row(-30.),
                        heading,
                        if width < 695. { 26. } else { 30. },
                        Color32::WHITE.gamma_multiply(0.35 + fade * 0.65),
                    );
                    text(ui, row(3.), &caption, 14., small);
                    let running = selected.as_ref().is_some_and(|i| home::running_of(&i.id).is_some());
                    let pending = selected.as_ref().is_some_and(|i| super::launch_pending(&i.id));
                    let main = Rect::from_min_size(pos2(x, mid + 36.), vec2(140., 44.));
                    let b = hit(ui, main, "launch");
                    let pulse = hover(ui, &b, reduced);
                    let p = ui.painter();
                    p.rect_filled(
                        main.expand(if b.is_pointer_button_down_on() && !reduced {
                            -2.
                        } else {
                            pulse * 1.5
                        }),
                        12.,
                        if running {
                            t.danger
                        } else {
                            mix(Color32::WHITE, small, pulse * 0.5)
                        },
                    );
                    let (icon, label) = if pending {
                        (ph::HOURGLASS, "启动中…")
                    } else if running {
                        (ph::STOP, "结束游戏")
                    } else if selected.is_some() {
                        (ph::PLAY, "启动游戏")
                    } else {
                        (ph::PLUS, "安装游戏")
                    };
                    glyph(
                        ui,
                        main.center(),
                        &format!("{icon}   {label}"),
                        16.,
                        if running { Color32::WHITE } else { Color32::from_rgb(28, 27, 65) },
                    );
                    let switch = main.translate(vec2(151., 0.)).with_max_x(main.right() + 125.);
                    let s = hit(ui, switch, "library");
                    p.rect_filled(switch, 12., Color32::from_white_alpha(if s.hovered() { 58 } else { 28 }));
                    p.rect_stroke(switch, 12., Stroke::new(1., Color32::from_white_alpha(78)), StrokeKind::Inside);
                    let switch_label = if selected.is_some() {
                        format!("切换版本  {}", ph::CARET_DOWN)
                    } else {
                        format!("导入游戏  {}", ph::CARET_RIGHT)
                    };
                    glyph(ui, switch.center(), &switch_label, 14., Color32::WHITE);
                    if let Some(game) = &selected {
                        let rect = Rect::from_min_size(switch.right_top() + vec2(10., 0.), vec2(78., 44.));
                        let manage = hit(ui, rect, "manage");
                        p.rect_filled(rect, 12., Color32::from_black_alpha(if manage.hovered() { 155 } else { 104 }));
                        p.rect_stroke(rect, 12., Stroke::new(1., Color32::from_white_alpha(95)), StrokeKind::Inside);
                        glyph(ui, rect.center(), &format!("{}  管理", ph::GEAR_SIX), 14., Color32::WHITE);
                        if manage.on_hover_text("模组、存档与版本设置").clicked() {
                            app.instances.tab = 0;
                            app.go(Page::Instance(game.id.clone()));
                        }
                    }
                    if b.clicked() && !pending {
                        if running {
                            let game = selected.clone();
                            app.confirm = Some((
                                "结束游戏".into(),
                                "强制结束可能丢失未保存的进度。确定继续？".into(),
                                Box::new(move |_| {
                                    if let Some(p) = game.and_then(|i| home::running_of(&i.id)) {
                                        p.kill();
                                    }
                                }),
                            ));
                        } else {
                            home::launch_or_kill(app, selected.as_ref());
                        }
                    }
                    if let Some(game) = selected.as_ref() {
                        version_picker(app, &s, &game.id);
                    } else if s.clicked() {
                        instances::open_library(app, instances::LibraryPage::Folders);
                    }
                    ui.add_space(17.);
                    let (quick, _) = ui.allocate_exact_size(vec2(width, 80.), Sense::hover());
                    let cards = [
                        (ph::PACKAGE, "整合包", "浏览与安装", 0x5866df),
                        (ph::GAME_CONTROLLER, "游戏 HUD", "调整布局", 0x168477),
                        (ph::SPARKLE, "AI 控制", "本地 MCP", 0xad52b4),
                        (ph::USERS, "陶瓦联机", "创建或加入", 0xbf6a20),
                    ];
                    let w = (width - 36.) / 4.;
                    for (i, (icon, name, detail, rgb)) in cards.into_iter().enumerate() {
                        let r = Rect::from_min_size(quick.min + vec2((w + 12.) * i as f32, 0.), vec2(w, 80.));
                        let b = hit(ui, r, ("quick", i));
                        let f = hover(ui, &b, reduced);
                        let lift = if reduced {
                            0.
                        } else if b.is_pointer_button_down_on() {
                            1.5
                        } else {
                            -4. * f
                        };
                        let r = r.translate(vec2(0., lift));
                        let color = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                        let color = if t.dark { mix(color, Color32::WHITE, 0.38) } else { color };
                        let p = ui.painter();
                        p.rect_filled(r, 14., mix(t.panel, color, f * 0.045));
                        p.rect_stroke(r, 14., Stroke::new(1., mix(t.border, color, f * 0.68)), StrokeKind::Inside);
                        let tile = Rect::from_center_size(r.left_center() + vec2(30., 0.), Vec2::splat(36.));
                        p.rect_filled(tile, 12., mix(t.panel, color, 0.12));
                        glyph(ui, tile.center(), icon, 23., color);
                        let labels = r.with_min_x(r.left() + 56.).with_max_x(r.right() - 12.);
                        text(ui, labels.translate(vec2(0., -11.)), name, 15.5, t.text);
                        text(ui, labels.translate(vec2(0., 11.)), detail, 12., t.weak);
                        if w > 176. {
                            glyph(ui, r.right_center() - vec2(16. - f * 2., 0.), ph::CARET_RIGHT, 14., t.weak);
                        }
                        if b.clicked() {
                            if i == 0 {
                                app.download.tab = 2;
                                app.go(Page::Download);
                            } else if i == 3 {
                                app.net.show_terra = true;
                                app.go(Page::Network);
                            } else {
                                app.more.beta.show_agent = i == 2;
                                app.open_more(more::Sub::Beta);
                            }
                        }
                    }
                    ui.add_space(10.);
                    home::running_card(app, ui);
                    let (head, _) = ui.allocate_exact_size(vec2(width, 47.), Sense::hover());
                    let empty = app.home.list.is_empty();
                    text(ui, head, if empty { "开始使用" } else { "我的游戏" }, 17., t.text);
                    let all = head.with_min_x(head.right() - 102.);
                    let b = hit(ui, all, "all");
                    ui.painter().text(
                        all.right_center(),
                        Align2::RIGHT_CENTER,
                        format!("全部版本   {}", ph::CARET_RIGHT),
                        FontId::proportional(13.),
                        if b.hovered() { t.text } else { t.accent },
                    );
                    if b.clicked() {
                        app.go(Page::Instances);
                    }
                    let mut list = app.home.list.iter().collect::<Vec<_>>();
                    list.sort_by_key(|i| std::cmp::Reverse(i.settings.last_played));
                    let shown = list.into_iter().take(4).cloned().collect::<Vec<_>>();
                    let (panel, _) =
                        ui.allocate_exact_size(vec2(width, if empty { 86. } else { shown.len() as f32 * 64. }), Sense::hover());
                    ui.painter().rect_filled(panel, 14., t.panel);
                    ui.painter().rect_stroke(panel, 14., Stroke::new(1., t.border), StrokeKind::Inside);
                    if empty {
                        let b = hit(ui, panel, "migrate");
                        glyph(ui, panel.left_center() + vec2(37., 0.), ph::FOLDER_OPEN, 25., t.accent);
                        let msg = panel.with_min_x(panel.left() + 70.).with_max_x(panel.right() - 95.);
                        text(ui, msg.translate(vec2(0., -11.)), "已经用过 HMCL 或 PCL CE？", 15., t.text);
                        text(
                            ui,
                            msg.translate(vec2(0., 12.)),
                            "可以预览并复制已有版本、存档和模组，保留原目录。",
                            13.,
                            t.weak,
                        );
                        glyph(ui, panel.right_center() - vec2(53., 0.), "去迁移  ›", 14., t.accent);
                        if b.clicked() {
                            instances::open_library(app, instances::LibraryPage::Folders);
                        }
                    }
                    for (n, i) in shown.iter().enumerate() {
                        let row = Rect::from_min_size(panel.min + vec2(0., 64. * n as f32), vec2(width, 64.));
                        let detail = row.with_min_x(row.right() - 53.).shrink2(vec2(6., 10.));
                        let select = hit(ui, row.with_max_x(detail.left()), ("pick", &i.id));
                        let more = hit(ui, detail, ("details", &i.id));
                        let on = selected.as_ref().is_some_and(|j| i.id == j.id);
                        let p = ui.painter();
                        if n > 0 {
                            p.hline(row.left() + 18.0..=row.right() - 18., row.top(), Stroke::new(1., t.border));
                        }
                        let over = hover(ui, &select, reduced);
                        p.rect_filled(row.shrink(4.), 10., mix(t.panel, t.hover, over));
                        let (icon, c) = loader_icon(&i.loader);
                        let tile = Rect::from_center_size(row.left_center() + vec2(36., 0.), Vec2::splat(36.));
                        p.rect_filled(tile, 10., mix(t.panel, c, 0.17));
                        glyph(
                            ui,
                            tile.center(),
                            icon,
                            22.,
                            if t.dark {
                                mix(c, Color32::WHITE, 0.4)
                            } else {
                                mix(c, Color32::BLACK, 0.20)
                            },
                        );
                        let labels = row.with_min_x(tile.right() + 15.).with_max_x(row.right() - 255.);
                        text(ui, labels.translate(vec2(0., -10.)), &i.id, 15., t.text);
                        text(ui, labels.translate(vec2(0., 11.)), &i.display_loader(), 12., t.weak);
                        let stamp = if i.settings.last_played == 0 {
                            "尚未启动".into()
                        } else {
                            human_ago(i.settings.last_played)
                        };
                        glyph(ui, row.right_center() - vec2(204., 0.), &stamp, 12.5, t.weak);
                        let state = Rect::from_center_size(row.right_center() - vec2(104., 0.), vec2(80., 26.));
                        if on || select.hovered() {
                            p.rect_filled(state, 8., mix(t.panel, t.accent, 0.1));
                        }
                        glyph(
                            ui,
                            state.center(),
                            if on { "当前版本" } else { "切换" },
                            13.,
                            if on || select.hovered() { t.accent } else { t.weak },
                        );
                        glyph(
                            ui,
                            detail.center(),
                            ph::SLIDERS_HORIZONTAL,
                            19.,
                            if more.hovered() { t.accent } else { t.weak },
                        );
                        if select.on_hover_text(&i.id).clicked() {
                            home::select_instance(&i.id);
                            ui.scroll_to_rect(r, Some(egui::Align::Min));
                        }
                        if more.on_hover_text("实例设置、模组和存档").clicked() {
                            app.instances.tab = 0;
                            app.go(Page::Instance(i.id.clone()));
                        }
                    }
                });
        });
}
