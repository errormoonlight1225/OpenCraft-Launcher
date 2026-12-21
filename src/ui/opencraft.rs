//! OpenCraft's own desktop shell. Keep the existing pages, launch and account state shared.
use super::*;
use egui::{pos2, vec2, CursorIcon, Response, StrokeKind, UiBuilder};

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
                let f = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.13);
                ui.painter()
                    .rect_filled(r, 11., if on { mix(t.side, t.accent, 0.13) } else { mix(t.side, t.hover, f) });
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
    if resp.on_hover_text("账户管理").clicked() {
        app.go(Page::Accounts);
    }
}

pub(super) fn shell(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let t = app.theme.clone();
    let narrow = full.width() < 970. && app.page != Page::Home;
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
    let mut content = ui.new_child(
        UiBuilder::new()
            .max_rect(main.with_min_y(bar.bottom()))
            .id_salt(("oc", app.page.title())),
    );
    content.set_clip_rect(content.max_rect());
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
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(full.with_min_y(top.bottom() + 12.))
            .id_salt((id, *current)),
    );
    inner.set_clip_rect(inner.max_rect());
    body(&mut inner, *current);
}

pub(super) fn home_page(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let selected = app.home.selected_instance();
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
                    let row = |y: f32| Rect::from_center_size(pos2(x + width * 0.215, mid + y), vec2(width * 0.43, 32.));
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
                    text(ui, row(-30.), heading, if width < 695. { 26. } else { 30. }, Color32::WHITE);
                    text(ui, row(3.), &caption, 14., small);
                    let running = selected.as_ref().is_some_and(|i| home::running_of(&i.id).is_some());
                    let main = Rect::from_min_size(pos2(x, mid + 36.), vec2(140., 44.));
                    let b = hit(ui, main, "launch");
                    let pulse = ui.ctx().animate_bool_with_time(b.id, b.hovered(), 0.15);
                    let p = ui.painter();
                    p.rect_filled(
                        main.expand(pulse * 1.2),
                        12.,
                        if running {
                            t.danger
                        } else {
                            mix(Color32::WHITE, small, pulse * 0.5)
                        },
                    );
                    let (icon, label) = if running {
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
                    glyph(
                        ui,
                        switch.center(),
                        if selected.is_some() {
                            "切换版本  ›"
                        } else {
                            "导入游戏  ›"
                        },
                        14.,
                        Color32::WHITE,
                    );
                    if b.clicked() {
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
                    if s.clicked() {
                        app.go(Page::Instances);
                    }
                    ui.add_space(17.);
                    let (quick, _) = ui.allocate_exact_size(vec2(width, 80.), Sense::hover());
                    let cards = [
                        (ph::PACKAGE, "整合包", "浏览与安装", 0x5866df),
                        (ph::GAME_CONTROLLER, "游戏内 HUD", "布局与生存工具", 0x168477),
                        (ph::SPARKLE, "AI 控制", "配置本地 MCP", 0xad52b4),
                    ];
                    let w = (width - 28.) / 3.;
                    for (i, (icon, name, detail, rgb)) in cards.into_iter().enumerate() {
                        let r = Rect::from_min_size(quick.min + vec2((w + 14.) * i as f32, 0.), vec2(w, 80.));
                        let b = hit(ui, r, ("quick", i));
                        let f = ui.ctx().animate_bool_with_time(b.id, b.hovered(), 0.12);
                        let color = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                        let color = if t.dark { mix(color, Color32::WHITE, 0.38) } else { color };
                        let p = ui.painter();
                        p.rect_filled(r, 14., mix(t.panel, color, f * 0.045));
                        p.rect_stroke(r, 14., Stroke::new(1., mix(t.border, color, f * 0.68)), StrokeKind::Inside);
                        let tile = Rect::from_center_size(r.left_center() + vec2(35., 0.), Vec2::splat(40.));
                        p.rect_filled(tile, 12., mix(t.panel, color, 0.12));
                        glyph(ui, tile.center(), icon, 23., color);
                        let labels = r.with_min_x(r.left() + 68.).with_max_x(r.right() - 28.);
                        text(ui, labels.translate(vec2(0., -11.)), name, 15.5, t.text);
                        text(ui, labels.translate(vec2(0., 11.)), detail, 12., t.weak);
                        glyph(ui, r.right_center() - vec2(18. - f * 2., 0.), ph::CARET_RIGHT, 14., t.weak);
                        if b.clicked() {
                            if i == 0 {
                                app.download.tab = 2;
                                app.go(Page::Download);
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
                            app.go(Page::Instances);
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
                        if select.hovered() {
                            p.rect_filled(row.shrink(4.), 10., t.hover);
                        }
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
