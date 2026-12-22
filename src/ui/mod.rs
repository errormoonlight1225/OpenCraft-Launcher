//! The egui application: window chrome per layout, navigation, toasts, tasks.

mod accounts;
mod cache;
mod toolbox;
mod update;
mod beta;
mod download;
mod home;
mod opencraft;
mod instances;
mod more;
mod netpage;
mod plugins;
pub mod prism;
mod remotepage;
mod settings;
pub mod theme;
pub mod widgets;

use crate::core::{self, config, launch, platform, tasks, ToastKind};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;
use std::collections::HashMap;
use theme::{mix, Layout, Theme};
use widgets::*;

#[derive(Clone, PartialEq, Debug, Hash)]
pub enum Page {
    Home,
    Download,
    Instances,
    Instance(String),
    Accounts,
    Settings,
    Plugins,
    Network,
    More,
    Plugin(String, String),
}

impl Page {
    pub fn title(&self) -> String {
        match self {
            Page::Home => "启动".into(),
            Page::Download => "下载".into(),
            Page::Instances => "实例".into(),
            Page::Instance(id) => id.clone(),
            Page::Accounts => "账户".into(),
            Page::Settings => "设置".into(),
            Page::Plugins => "插件".into(),
            Page::Network => "联机".into(),
            Page::More => "更多".into(),
            Page::Plugin(_, p) => crate::plugins::pages().into_iter().find(|x| &x.1 == p).map(|x| x.2).unwrap_or_else(|| p.clone()),
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            Page::Home => ph::ROCKET_LAUNCH,
            Page::Download => ph::DOWNLOAD_SIMPLE,
            Page::Instances | Page::Instance(_) => ph::CUBE,
            Page::Accounts => ph::USER_CIRCLE,
            Page::Settings => ph::GEAR_SIX,
            Page::Plugins => ph::PUZZLE_PIECE,
            Page::Network => ph::GLOBE_HEMISPHERE_WEST,
            Page::More => ph::DOTS_THREE_CIRCLE,
            Page::Plugin(..) => ph::PLUG,
        }
    }
}

struct Toast {
    text: String,
    kind: ToastKind,
    born: f64,
}

/// "千万别点" ending visual effects (confetti / creeper / fake-delete …).
#[derive(Default)]
pub struct Prank {
    pub kind: u32,
    pub until: f64,
    pub started: f64,
}

/// "千万别点" confirmation box: three buttons, all of them 「确定」.
#[derive(Default)]
pub struct PrankDialog {
    pub open: bool,
}

pub struct App {
    pub page: Page,
    history: Vec<Page>,
    pub theme: Theme,
    system_dark: bool,
    pub images: Images,
    pub faces: HashMap<String, Option<egui::TextureHandle>>,
    face_jobs: HashMap<String, Async<Vec<u8>>>,
    toasts: Vec<Toast>,
    pub home: home::State,
    pub download: download::State,
    pub instances: instances::State,
    pub accounts: accounts::State,
    pub settings: settings::State,
    pub plugins: plugins::State,
    pub net: netpage::State,
    pub remote: remotepage::State,
    pub more: more::State,
    pub toolbox: toolbox::State,
    /// OK-only message box (title, text).
    pub message: Option<(String, String)>,
    /// HMCL's 更新日志 dialog is open (opened from the top-right bubble).
    pub update_dialog: bool,
    started: bool,
    pub prank: Prank,
    pub prank_dialog: PrankDialog,
    cache_tasks: usize,
    cache_page: Page,
    pub tip: usize,
    bg_tex: Option<(String, egui::TextureHandle)>,
    pub(crate) last_theme_key: String,
    icon_key: String,
    pub confirm: Option<(String, String, Box<dyn FnOnce(&mut App) + Send>)>,
    pub frame_time: f64,
}

static APP_CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

fn launch_pending(id: &str) -> bool {
    let title = format!("启动 {id}");
    tasks::list().iter().any(|t| t.title == title && !t.state().done)
}

/// Start launching an instance (callable from anywhere, including plugins).
pub fn launch_instance(id: &str, server: Option<String>) {
    launch_instance_ex(id, server, false);
}

/// Launch with all options (demo mode is Prism's "Launch Demo").
pub fn launch_instance_ex(id: &str, server: Option<String>, demo: bool) {
    let id = id.to_string();
    let title = format!("启动 {id}");
    tasks::spawn(title, move |t| {
        let gp = launch::launch(&id, launch::Options { server, demo }, t)?;
        t.stage("等待游戏窗口");
        for _ in 0..600 {
            if gp.window_shown.load(std::sync::atomic::Ordering::SeqCst) || !gp.running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            if t.cancelled() {
                gp.kill();
                break;
            }
        }
        if !gp.running() && gp.exit.lock().unwrap().unwrap_or(0) != 0 {
            core::toast("游戏异常退出，可在「更多 → 日志」中查看崩溃分析", ToastKind::Error);
        } else {
            core::toast(format!("{id} 已启动"), ToastKind::Success);
            if let Some(ctx) = APP_CTX.get() {
                match config::get().after_launch.as_str() {
                    "minimize" => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    "close" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    _ => {}
                }
            }
        }
        Ok(())
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let _ = APP_CTX.set(ctx.clone());
        let c2 = ctx.clone();
        core::set_repaint(move || c2.request_repaint());
        egui_extras::install_image_loaders(&ctx);
        let icon_key = Self::wanted_icons();
        theme::install_fonts(&ctx, prism::icon_variant(&icon_key));
        let system_dark = theme::system_dark();
        let theme = Theme::current(system_dark);
        theme.apply(&ctx);
        // Heavy things happen in the background so the window shows instantly.
        std::thread::spawn(|| {
            crate::plugins::load_all();
        });
        std::thread::spawn(|| {
            let _ = core::versions::manifest(false);
            core::request_repaint();
        });
        if crate::network::can_connect() {
            crate::network::connect();
        }
        let tip = (platform::now_ms() / 1000) as usize;
        // Debug builds: pretend the game joined a server (UI testing).
        #[cfg(debug_assertions)]
        if let Ok(v) = std::env::var("OCL_REMOTE_TEST") {
            if let Some((inst, addr)) = v.split_once('|') {
                crate::remote::start_manual(inst, addr, "Steve");
            }
        }
        // Handy for documentation screenshots.
        let page = match std::env::var("OCL_START_PAGE").as_deref() {
            Ok("network") => Page::Network,
            Ok("settings") => Page::Settings,
            Ok("more") | Ok("beta") => Page::More,
            Ok("download") => Page::Download,
            Ok("accounts") => Page::Accounts,
            Ok("plugins") => Page::Plugins,
            _ => Page::Home,
        };
        App {
            page,
            history: vec![],
            theme,
            system_dark,
            images: Images::default(),
            faces: HashMap::new(),
            face_jobs: HashMap::new(),
            toasts: vec![],
            home: Default::default(),
            download: Default::default(),
            instances: Default::default(),
            accounts: Default::default(),
            settings: settings::State::at_tab(std::env::var("OCL_SETTINGS_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0)),
            plugins: Default::default(),
            net: Default::default(),
            remote: Default::default(),
            more: { let mut m = more::State::default(); if std::env::var("OCL_START_PAGE").as_deref() == Ok("beta") { m.sub = more::Sub::Beta; } m },
            toolbox: Default::default(),
            message: None,
            update_dialog: false,
            started: false,
            prank: Prank::default(),
            prank_dialog: PrankDialog::default(),
            cache_tasks: 0,
            cache_page: Page::Home,
            tip,
            bg_tex: None,
            last_theme_key: String::new(),
            icon_key,
            confirm: None,
            frame_time: 0.0,
        }
    }

    pub fn go(&mut self, p: Page) {
        // PCL (like PCL CE) has no separate 联机 / 插件 pages: both live on 工具.
        let p = if self.theme.layout == Layout::Pcl {
            match p {
                Page::Network => {
                    self.more.sub = more::Sub::Lobby;
                    Page::More
                }
                Page::Plugins => {
                    if !self.more.sub.is_plugin() {
                        self.more.sub = more::Sub::Store;
                    }
                    Page::More
                }
                p => p,
            }
        } else {
            p
        };
        if p == Page::Instances {
            self.instances.section = instances::LibraryPage::Games;
        }
        if p != self.page {
            if p == Page::Home {
                self.history.clear();
            } else {
                self.history.push(self.page.clone());
            }
            self.page = p;
        }
    }

    /// Open a sub-page of 更多 / 工具 (the 大厅 outside PCL is its own page).
    pub fn open_more(&mut self, s: more::Sub) {
        if s == more::Sub::Lobby {
            // go() turns this into 工具 → 大厅 in the PCL layout.
            self.go(Page::Network);
        } else {
            self.more.sub = s;
            self.go(Page::More);
        }
    }

    /// 设置 → 查看日志, optionally for one game process.
    pub fn open_logs(&mut self, proc: Option<u64>) {
        if proc.is_some() {
            self.more.log_proc = proc;
        }
        self.settings.tab = settings::TAB_LOGS;
        self.go(Page::Settings);
    }

    pub fn back(&mut self) {
        self.page = self.history.pop().unwrap_or(Page::Home);
    }

    /// Show a message box with a single 确定 button.
    pub fn info(&mut self, title: &str, text: &str) {
        self.message = Some((title.into(), text.into()));
    }

    pub fn ask(&mut self, title: &str, text: &str, f: impl FnOnce(&mut App) + Send + 'static) {
        self.confirm = Some((title.into(), text.into(), Box::new(f)));
    }

    /// Icon font weight: Prism has an icon-theme setting, other layouts use Regular.
    fn wanted_icons() -> String {
        let c = config::get();
        if Layout::from_id(&c.layout) == Layout::Prism {
            c.prism.icons.clone()
        } else {
            "regular".into()
        }
    }

    fn refresh_theme(&mut self, ctx: &egui::Context) {
        let v = Self::wanted_icons();
        if v != self.icon_key {
            theme::install_fonts(ctx, prism::icon_variant(&v));
            self.icon_key = v;
        }
        let c = config::get();
        let key = format!("{}|{}|{}|{:?}|{}|{}|{}|{}", c.layout, c.theme, c.mode, c.accent, c.background, crate::plugins::themes().len(), self.system_dark, c.prism.theme);
        if key != self.last_theme_key {
            self.last_theme_key = key;
            self.theme = Theme::current(self.system_dark);
            self.theme.apply(ctx);
        }
    }

    /// Skin face texture for an account (cached).
    pub fn face(&mut self, ctx: &egui::Context, a: &core::accounts::Account) -> Option<egui::TextureHandle> {
        if let Some(t) = self.faces.get(&a.id) {
            return t.clone();
        }
        let job = self.face_jobs.entry(a.id.clone()).or_default();
        if job.idle() {
            let acc = a.clone();
            job.start(move || {
                let url = core::accounts::skin_url(&acc).ok_or("no skin")?;
                let (s, b) = core::net::get_raw(&url, &[]).map_err(|e| e.0)?;
                if s != 200 {
                    return Err("http".into());
                }
                Ok(b)
            });
        }
        if job.poll() {
            let tex = job.ok().and_then(|b| skin_face(ctx, &format!("face-{}", a.id), b));
            self.faces.insert(a.id.clone(), tex.clone());
            return tex;
        }
        None
    }

    pub fn avatar(&mut self, ui: &mut Ui, a: Option<&core::accounts::Account>, size: f32) -> egui::Response {
        let ctx = ui.ctx().clone();
        match a {
            Some(a) => match self.face(&ctx, a) {
                Some(tex) => ui.add(egui::Image::new((tex.id(), Vec2::splat(size))).corner_radius(3).sense(Sense::click())),
                None => placeholder_face(ui, &a.name, size),
            },
            None => placeholder_face(ui, "?", size),
        }
    }

    fn all_tips(&self) -> Vec<String> {
        let mut v: Vec<String> = more::TIPS.iter().map(|s| s.to_string()).collect();
        v.extend(crate::plugins::tips());
        v
    }

    pub fn current_tip(&self) -> String {
        let tips = self.all_tips();
        tips[self.tip % tips.len()].clone()
    }

    pub fn next_tip(&mut self) {
        self.tip = self.tip.wrapping_add(1 + (platform::now_ms() as usize % 7));
    }
}

/* ------------------------------------------------------------------ */
/* Frame                                                               */
/* ------------------------------------------------------------------ */

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.net.shutdown();
        config::flush();
        core::selfupdate::install_on_exit();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let perf_t0 = std::time::Instant::now();
        let ctx = ui.ctx().clone();
        self.frame_time = ctx.input(|i| i.time);
        self.refresh_theme(&ctx);
        if !self.started {
            self.started = true;
            update::startup(self);
        }
        // 重启安装: the helper is waiting for this process to exit.
        if core::selfupdate::exit_requested() {
            config::flush();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        for (text, kind) in core::take_toasts() {
            self.toasts.push(Toast { text, kind, born: self.frame_time });
            cache::invalidate();
        }
        // Anything that may have changed files on disk drops the UI cache.
        let running = tasks::running();
        if running != self.cache_tasks || self.page != self.cache_page {
            cache::invalidate();
            if running < self.cache_tasks {
                self.home.dirty = true;
            }
            self.cache_tasks = running;
            self.cache_page = self.page.clone();
        }
        // Keep animating while something is running.
        if tasks::running() > 0 || launch::processes().iter().any(|p| p.running()) || self.prank.until > self.frame_time {
            ctx.request_repaint_after(std::time::Duration::from_millis(if self.prank.until > self.frame_time { 16 } else { 250 }));
        }

        // Esc / mouse "back" button: leave a sub-page (unless a dialog or a
        // text field is using the key).
        let no_modal = self.confirm.is_none() && self.message.is_none() && !self.prank_dialog.open && self.page != Page::Home;
        if no_modal && ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.back();
        }

        // Game folder added from the picker thread, or a folder dropped on the
        // window (anywhere but 百宝箱, whose avatar generator takes drops).
        if core::gamedirs::take_changed() {
            self.home.dirty = true;
            cache::invalidate();
        }
        if matches!(self.page, Page::Home | Page::Download | Page::Instances) {
            instances::handle_pack_drop(self, &ctx);
        }
        let toolbox = self.page == Page::More && self.more.sub == more::Sub::Toolbox;
        if !toolbox {
            let dirs: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_dir()).collect());
            for d in dirs {
                instances::add_gamedir(self, &d);
            }
        }

        let full = ui.max_rect();
        let mut root = ui.new_child(egui::UiBuilder::new().max_rect(full));
        self.paint_background(&mut root, full);

        // 「千万别点」: transform the page itself (input follows the transform).
        // Set every frame, so it always returns to identity when the prank ends.
        let page_tf = more::prank_transform(&self.prank, self.frame_time, full);
        // Only use a separate (transformed) layer while the prank runs: egui's
        // ScrollArea takes the mouse wheel only when the pointer's top *area*
        // is its own layer, and a bare layer is not an area, so on it the
        // wheel would scroll nothing.
        let mut ui2 = if page_tf == egui::emath::TSTransform::IDENTITY {
            root.new_child(egui::UiBuilder::new().max_rect(full).id_salt("page"))
        } else {
            let u = root.new_child(egui::UiBuilder::new().max_rect(full).id_salt("page").layer_id(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("page"))));
            ctx.set_transform_layer(u.layer_id(), page_tf);
            u
        };
        match self.theme.layout {
            Layout::OpenCraft => opencraft::shell(self, &mut ui2),
            Layout::Pcl => self.layout_pcl(&mut ui2),
            Layout::Hmcl => self.layout_hmcl(&mut ui2),
            Layout::Prism => self.layout_prism(&mut ui2),
            Layout::Baka => self.layout_baka(&mut ui2),
        }
        self.draw_tasks(&ctx);
        self.draw_toasts(&ctx);
        self.draw_confirm(&ctx);
        update::overlay(self, &ctx);
        self.draw_message(&ctx);
        self.draw_remote_prompt(&ctx);
        self.draw_prank_dialog(&ctx);
        more::draw_prank_overlay(self, &ctx);
        if !config::get().native_titlebar {
            resize_edges(&ctx, full);
        }
        perf_log(perf_t0.elapsed(), &format!("{:?}", self.page));
    }
}

/// `OCL_PERF=1`: print the average / worst time of `ui()` every 2 seconds.
fn perf_log(d: std::time::Duration, page: &str) {
    use std::sync::Mutex;
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("OCL_PERF").is_some()) {
        return;
    }
    static ACC: Mutex<(u32, f64, f64, Option<std::time::Instant>)> = Mutex::new((0, 0.0, 0.0, None));
    let mut a = ACC.lock().unwrap();
    let ms = d.as_secs_f64() * 1000.0;
    a.0 += 1;
    a.1 += ms;
    a.2 = a.2.max(ms);
    let start = *a.3.get_or_insert_with(std::time::Instant::now);
    if start.elapsed().as_secs_f64() >= 2.0 {
        eprintln!("[perf] {page}: {} frames, avg {:.2} ms, worst {:.2} ms", a.0, a.1 / a.0 as f64, a.2);
        *a = (0, 0.0, 0.0, Some(std::time::Instant::now()));
    }
}

impl App {
    fn paint_background(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.theme.clone();
        if let Some(path) = t.background_image.clone() {
            if self.bg_tex.as_ref().map(|(p, _)| p != &path).unwrap_or(true) {
                self.bg_tex = std::fs::read(&path)
                    .ok()
                    .and_then(|b| image::load_from_memory(&b).ok())
                    .map(|img| {
                        let img = img.to_rgba8();
                        let size = [img.width() as usize, img.height() as usize];
                        let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                        (path.clone(), ui.ctx().load_texture("bg", ci, egui::TextureOptions::LINEAR))
                    });
            }
            if let Some((_, tex)) = &self.bg_tex {
                // cover
                let ts = tex.resolution_vec2();
                let scale = (rect.width() / ts.x).max(rect.height() / ts.y);
                let sz = ts * scale;
                let r = Rect::from_center_size(rect.center(), sz);
                ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                ui.painter().rect_filled(rect, 0.0, if t.dark { Color32::from_black_alpha(90) } else { Color32::from_white_alpha(40) });
                return;
            }
        }
        match t.layout {
            Layout::OpenCraft => gradient_diag(ui, rect, t.bg, t.bg2),
            Layout::Pcl => {
                gradient_diag(ui, rect, t.bg, t.bg2);
                if !t.dark {
                    // soft decorative circles like PCL's background
                    let p = ui.painter();
                    p.circle_filled(rect.right_bottom() + Vec2::new(-120.0, -60.0), 260.0, t.accent.gamma_multiply(0.05));
                    p.circle_filled(rect.left_bottom() + Vec2::new(140.0, 30.0), 180.0, t.accent.gamma_multiply(0.04));
                }
            }
            Layout::Hmcl => {
                gradient(ui, rect, t.bg, t.bg2);
                let p = ui.painter();
                // abstract landscape like HMCL's default wallpaper
                let base = rect.bottom();
                let hill = |cx: f32, r: f32, c: Color32| p.circle_filled(egui::pos2(cx, base + r * 0.55), r, c);
                hill(rect.left() + rect.width() * 0.2, rect.width() * 0.45, mix(t.bg2, t.accent, 0.10));
                hill(rect.left() + rect.width() * 0.8, rect.width() * 0.5, mix(t.bg2, t.accent, 0.16));
            }
            Layout::Prism => {
                ui.painter().rect_filled(rect, 0.0, t.bg);
            }
            Layout::Baka => {
                gradient_diag(ui, rect, t.bg2, t.bg);
                let p = ui.painter();
                let time = ui.ctx().input(|i| i.time) as f32;
                // slow drifting light strips (Metro wallpaper feel)
                for i in 0..5 {
                    let x = rect.left() + ((i as f32 * 211.0 + time * 6.0) % (rect.width() + 300.0)) - 150.0;
                    let r = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(90.0 + i as f32 * 24.0, rect.height()));
                    p.rect_filled(r, 0.0, Color32::from_white_alpha(if t.dark { 5 } else { 16 }));
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
    }

    /* ---------------- window controls ---------------- */
    fn title_bar_interact(&mut self, ui: &mut Ui, rect: Rect) {
        if config::get().native_titlebar {
            return;
        }
        let resp = ui.interact(rect, ui.scope_id().with(("titlebar", rect.left().to_bits())), Sense::click_and_drag());
        if resp.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        } else if resp.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    /// Window controls. `style`: 0 = Windows (min / max / close, BakaXL),
    /// 1 = min + close only (PCL, HMCL), 2 = Breeze chevrons (Prism).
    fn window_buttons(&mut self, ui: &mut Ui, fg: Color32, hover: Color32, style: u8) {
        if config::get().native_titlebar {
            return;
        }
        ui.spacing_mut().item_spacing.x = if style == 2 { 4.0 } else { 0.0 };
        let h = ui.available_height();
        let btn = |ui: &mut Ui, icon: &str, close: bool| {
            if style == 2 {
                if close {
                    ui.add_space(6.0);
                }
                let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, h), Sense::click());
                if resp.hovered() {
                    let c = if close { Color32::from_rgb(0xda, 0x44, 0x53) } else { hover };
                    ui.painter().circle_filled(r.center(), 9.0, c);
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(13.0), if resp.hovered() && close { Color32::WHITE } else { fg });
                return resp.clicked();
            }
            let w = if style == 1 { 48.0 } else { 44.0 };
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
            if resp.hovered() {
                let c = if close && style == 0 { Color32::from_rgb(0xe8, 0x11, 0x23) } else { hover };
                ui.painter().rect_filled(r, 0.0, c);
            }
            let size = if style == 1 { 18.0 } else { 15.0 };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(size), if resp.hovered() && close && style == 0 { Color32::WHITE } else { fg });
            resp.clicked()
        };
        if style == 2 {
            ui.add_space(6.0);
        }
        if btn(ui, ph::X, true) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if style != 1 {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            let icon = match (style, max) {
                (2, false) => ph::CARET_UP,
                (2, true) => ph::DIAMOND,
                (_, false) => ph::SQUARE,
                (_, true) => ph::CORNERS_IN,
            };
            if btn(ui, icon, false) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
        }
        if btn(ui, if style == 2 { ph::CARET_DOWN } else { ph::MINUS }, false) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// Body of the current page.
    pub fn page_body(&mut self, ui: &mut Ui) {
        let page = self.page.clone();
        match page {
            Page::Home => home::show(self, ui),
            Page::Download => download::show(self, ui),
            Page::Instances => instances::show_list(self, ui),
            Page::Instance(id) => instances::show_detail(self, ui, &id),
            Page::Accounts => accounts::show(self, ui),
            Page::Settings => settings::show(self, ui),
            Page::Plugins => plugins::show(self, ui),
            Page::Network => netpage::show(self, ui),
            Page::More => more::show(self, ui),
            Page::Plugin(p, id) => {
                let t = self.theme.clone();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(16).show(ui, |ui| {
                        card(ui, &t, |ui| crate::plugins::render_page(&p, &id, ui));
                    });
                });
            }
        }
    }

    fn nav_pages(&self) -> Vec<Page> {
        let mut v = vec![Page::Home, Page::Download, Page::Instances, Page::Accounts, Page::Network, Page::Plugins, Page::Settings, Page::More];
        for (p, id, _, _) in crate::plugins::pages() {
            v.push(Page::Plugin(p, id));
        }
        v
    }

    /* ---------------- PCL CE ---------------- */
    fn layout_pcl(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let full = ui.max_rect();
        let bar_h = 48.0;
        let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), bar_h));
        ui.painter().rect_filled(bar, 0.0, t.title_bg);
        self.title_bar_interact(ui, bar);
        let p = ui.painter();
        let left = bar.left_center();
        p.text(left + Vec2::new(25.0, 0.0), Align2::CENTER_CENTER, ph::CUBE, FontId::proportional(24.0), t.title_fg);
        p.text(left + Vec2::new(46.0, -8.0), Align2::LEFT_CENTER, "Open Craft", FontId::proportional(17.0), t.title_fg);
        p.text(left + Vec2::new(46.0, 10.0), Align2::LEFT_CENTER, format!("v{}", core::VERSION), FontId::proportional(12.0), t.title_fg);
        // tabs centred
        // Same four tabs as PCL CE: 启动 / 下载 / 设置 / 工具 (联机 and 插件 live under 工具).
        let tabs = [(Page::Home, ph::PLAY, "启动"), (Page::Download, ph::DOWNLOAD_SIMPLE, "下载"), (Page::Settings, ph::GEAR_SIX, "设置"), (Page::More, ph::WRENCH, "工具")];
        let tab_w = 98.0;
        let total = tab_w * tabs.len() as f32;
        let mut x = bar.center().x - total / 2.0;
        let active_top = match &self.page {
            Page::Home | Page::Instances | Page::Instance(_) | Page::Accounts => Page::Home,
            Page::Plugins | Page::Plugin(..) | Page::Network => Page::More,
            p => p.clone(),
        };
        // Sub-pages (PCL style): the tab row turns into 「← 页面标题」.
        let sub = matches!(self.page, Page::Instances | Page::Instance(_) | Page::Accounts | Page::Plugins | Page::Plugin(..));
        if sub {
            let title = match &self.page {
                Page::Instances => "版本选择".to_string(),
                Page::Instance(id) => format!("版本设置 - {id}"),
                p => p.title(),
            };
            let tw = ui.painter().layout_no_wrap(title.clone(), FontId::proportional(15.0), t.title_fg).size().x;
            let r = Rect::from_center_size(bar.center(), Vec2::new(tw + 58.0, 34.0));
            let resp = ui.interact(r, ui.scope_id().with("pcl-back"), Sense::click());
            let p = ui.painter();
            p.rect_filled(r, 17.0, if resp.hovered() { Color32::from_white_alpha(38) } else { Color32::from_white_alpha(18) });
            p.text(r.left_center() + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, ph::ARROW_LEFT, FontId::proportional(17.0), t.title_fg);
            p.text(r.left_center() + Vec2::new(38.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(15.0), t.title_fg);
            if resp.on_hover_text("返回（Esc）").clicked() {
                self.back();
            }
        }
        for (pg, icon, label) in tabs {
            if sub {
                break;
            }
            let r = Rect::from_min_size(egui::pos2(x, bar.top() + 7.0), Vec2::new(tab_w - 8.0, 34.0));
            let resp = ui.interact(r, ui.scope_id().with(("pcltab", label)), Sense::click());
            let on = active_top == pg;
            let p = ui.painter();
            if on {
                p.rect_filled(r, 9.0, Color32::from_white_alpha(38));
            } else if resp.hovered() {
                p.rect_filled(r, 17.0, Color32::from_white_alpha(38));
            }
            let fg = if on { t.title_fg } else { t.title_fg.gamma_multiply(0.84) };
            p.text(r.center() - Vec2::new(16.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(18.0), fg);
            p.text(r.center() + Vec2::new(11.0, 0.0), Align2::CENTER_CENTER, label, FontId::proportional(15.0), fg);
            if resp.clicked() {
                self.go(pg);
            }
            x += tab_w;
        }
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
        self.window_buttons(&mut bu, t.title_fg, Color32::from_white_alpha(40), 1);
        let body = Rect::from_min_max(egui::pos2(full.left(), bar.bottom()), full.max);
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body));
        self.page_body(&mut b);
    }

    /* ---------------- HMCL ---------------- */
    fn layout_hmcl(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let full = ui.max_rect();
        let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), 40.0));
        ui.painter().rect_filled(bar, 0.0, t.title_bg);
        self.title_bar_interact(ui, bar);
        let on_home = self.page == Page::Home;
        let mut x = bar.left() + 12.0;
        if !on_home {
            // back + home buttons like HMCL's title bar
            for (icon, act) in [(ph::ARROW_LEFT, 0), (ph::X, 1)] {
                let r = Rect::from_center_size(egui::pos2(x + 14.0, bar.center().y), Vec2::splat(30.0));
                let resp = ui.interact(r, ui.scope_id().with(("hmclnav", act)), Sense::click());
                if resp.hovered() {
                    ui.painter().circle_filled(r.center(), 15.0, Color32::from_white_alpha(40));
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), t.title_fg);
                if resp.clicked() {
                    if act == 0 {
                        self.back();
                    } else {
                        self.go(Page::Home);
                    }
                }
                x += 34.0;
            }
        }
        let title = if on_home { format!("Open Craft Launcher v{}", core::VERSION) } else { format!("{}   ·   v{}", self.page.title(), core::VERSION) };
        ui.painter().text(egui::pos2(x + 6.0, bar.center().y), Align2::LEFT_CENTER, title, FontId::proportional(15.0), t.title_fg);
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
        self.window_buttons(&mut bu, t.title_fg, Color32::from_white_alpha(40), 1);

        let body = Rect::from_min_max(egui::pos2(full.left(), bar.bottom()), full.max);
        if on_home {
            // drawer
            let side = Rect::from_min_size(body.min, Vec2::new(210.0, body.height()));
            ui.painter().rect_filled(side, 0.0, t.side);
            let mut s = ui.new_child(egui::UiBuilder::new().max_rect(side.shrink2(Vec2::new(0.0, 8.0))));
            s.set_clip_rect(side);
            egui::ScrollArea::vertical().id_salt("hmcl-drawer").auto_shrink([false, false]).show(&mut s, |ui| self.hmcl_drawer(ui));
            let content = Rect::from_min_max(egui::pos2(side.right(), body.top()), body.max);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(content));
            self.page_body(&mut c);
        } else {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body));
            self.page_body(&mut c);
        }
    }

    fn hmcl_drawer(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let w = ui.available_width();
        let header = |ui: &mut Ui, s: &str| nav_group(ui, &t, s, w);
        header(ui, "账户");
        let acc = core::accounts::selected();
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, t.hover);
        }
        let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(14.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        self.avatar(&mut cu, acc.as_ref(), 32.0);
        cu.vertical(|ui| {
            ui.label(RichText::new(acc.as_ref().map(|a| a.name.clone()).unwrap_or("未登录".into())).strong());
            ui.label(weak(&t, acc.as_ref().map(|a| format!("{}账户", a.kind_name())).unwrap_or("点击添加账户".into())));
        });
        if resp.clicked() {
            self.go(Page::Accounts);
        }
        header(ui, "游戏");
        let inst = self.home.selected_instance();
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, t.hover);
        }
        let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(14.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        instance_tile(&mut cu, inst.as_ref().map(|i| i.loader.as_str()).unwrap_or("vanilla"), 32.0);
        cu.vertical(|ui| {
            ui.label(RichText::new(inst.as_ref().map(|i| i.id.clone()).unwrap_or("没有实例".into())).strong());
            ui.label(weak(&t, inst.as_ref().map(|i| i.display_loader()).unwrap_or("前往下载安装".into())));
        });
        // As in HMCL's RootPage: click opens the selected instance's settings
        // (the list when there is none), the wheel switches instance.
        if resp.hovered() {
            // One step per wheel notch (raw events, not the smoothed delta).
            let dy: f32 = ui.input(|i| i.raw.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y.signum() } else { 0.0 }).sum());
            if dy != 0.0 && !self.home.list.is_empty() {
                let cur = inst.as_ref().and_then(|i| self.home.list.iter().position(|x| x.id == i.id)).unwrap_or(0);
                let n = self.home.list.len();
                let next = if dy < 0.0 { (cur + 1) % n } else { (cur + n - 1) % n };
                home::select_instance(&self.home.list[next].id.clone());
            }
        }
        let resp = resp.on_hover_text("滚动鼠标滚轮切换实例");
        if resp.clicked() {
            match &inst {
                Some(i) => self.go(Page::Instance(i.id.clone())),
                None => self.go(Page::Instances),
            }
        }
        for (pg, label) in [(Page::Instances, "实例列表"), (Page::Download, "下载")] {
            if nav_item(ui, &t, pg.icon(), label, false, w, 40.0).clicked() {
                self.go(pg);
            }
        }
        header(ui, "通用");
        for (pg, label) in [(Page::Settings, "设置"), (Page::Network, "多人联机"), (Page::Plugins, "插件"), (Page::More, "更多")] {
            if nav_item(ui, &t, pg.icon(), label, false, w, 40.0).clicked() {
                self.go(pg);
            }
        }
        for (p, id, title, _) in crate::plugins::pages() {
            if nav_item(ui, &t, ph::PLUG, &title, false, w, 40.0).clicked() {
                self.go(Page::Plugin(p, id));
            }
        }
    }

    /* ---------------- Prism ---------------- */
    fn layout_prism(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let full = ui.max_rect();
        let native = config::get().native_titlebar;
        let title_h = if native { 0.0 } else { 30.0 };
        let title = Rect::from_min_size(full.min, Vec2::new(full.width(), title_h));
        if !native {
            ui.painter().rect_filled(title, 0.0, t.title_bg);
            self.title_bar_interact(ui, title);
            ui.painter().text(title.center(), Align2::CENTER_CENTER, format!("Open Craft Launcher v{}", core::VERSION), FontId::proportional(13.0), t.title_fg);
            ui.painter().text(title.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, ph::CUBE, FontId::proportional(15.0), t.accent);
            let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(title).layout(egui::Layout::right_to_left(egui::Align::Center)));
            self.window_buttons(&mut bu, t.title_fg, t.hover, 2);
        }
        // toolbar
        let tb = Rect::from_min_size(egui::pos2(full.left(), title.bottom()), Vec2::new(full.width(), 40.0));
        ui.painter().rect_filled(tb, 0.0, t.bg);
        ui.painter().hline(tb.x_range(), tb.bottom() - 0.5, Stroke::new(1.0, t.border));
        let mut tbu = ui.new_child(egui::UiBuilder::new().max_rect(tb.shrink2(Vec2::new(6.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tbu.spacing_mut().item_spacing.x = 2.0;
        let pcfg = config::get().prism;
        let icons = pcfg.icons.clone();
        // Prism tool button: icon + text, optional drop-down caret
        let tool = |ui: &mut Ui, icon: &str, color: Color32, label: &str, on: bool, caret: bool| -> egui::Response {
            let galley_w = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), FontId::proportional(13.0), t.text).size().x);
            let extra = if caret { 16.0 } else { 0.0 };
            let w = if label.is_empty() { 30.0 } else { galley_w + 36.0 + extra };
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
            if on {
                ui.painter().rect_filled(r, 3.0, mix(t.bg, t.accent, 0.3));
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 3.0, t.hover);
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            }
            let ix = if label.is_empty() { r.center().x } else { r.left() + 16.0 };
            ui.painter().text(egui::pos2(ix, r.center().y), Align2::CENTER_CENTER, icon, FontId::proportional(18.0), prism::icon_color(&icons, color, &t));
            if !label.is_empty() {
                ui.painter().text(r.left_center() + Vec2::new(30.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), t.text);
            }
            if caret {
                ui.painter().text(r.right_center() - Vec2::new(10.0, 0.0), Align2::CENTER_CENTER, ph::CARET_DOWN, FontId::proportional(11.0), t.weak);
            }
            resp
        };
        let pg = self.page.clone();
        if tool(&mut tbu, ph::PLUS_SQUARE, Color32::from_rgb(0x27, 0xae, 0x60), "添加实例", pg == Page::Download, false).clicked() {
            self.toggle(Page::Download);
            self.download.tab = 0;
        }
        let fr = tool(&mut tbu, ph::FOLDER, Color32::from_rgb(0xc0, 0x8a, 0x3e), "文件夹", false, true);
        egui::Popup::menu(&fr).show(|ui| {
            for (label, path) in [
                ("游戏目录", core::paths::game()),
                ("启动器数据", core::paths::data()),
                ("主题", core::paths::themes()),
                ("猫猫包", core::paths::catpacks()),
                ("插件", core::paths::plugins()),
            ] {
                if ui.button(format!("{}  {label}", ph::FOLDER_OPEN)).clicked() {
                    let _ = std::fs::create_dir_all(&path);
                    core::paths::open_path(&path);
                }
            }
            ui.separator();
            ui.label(RichText::new("切换游戏文件夹").small().color(t.weak));
            for d in core::gamedirs::all() {
                let on = core::gamedirs::is_current(&d.path);
                if ui.selectable_label(on, format!("{}  {}", if on { ph::CHECK } else { " " }, d.name)).on_hover_text(d.path.display().to_string()).clicked() && !on {
                    core::gamedirs::select(&d.path);
                }
            }
            if ui.button(format!("{}  添加游戏文件夹…", ph::FOLDER_PLUS)).clicked() {
                core::gamedirs::pick_and_add();
            }
        });
        if tool(&mut tbu, ph::GEAR_SIX, Color32::from_rgb(0x5d, 0x6d, 0x7e), "设置", pg == Page::Settings, false).clicked() {
            self.toggle(Page::Settings);
        }
        for (p, icon, color, label) in [
            (Page::Network, ph::GLOBE_HEMISPHERE_WEST, Color32::from_rgb(0x1a, 0xbc, 0x9c), "联机"),
            (Page::Plugins, ph::PUZZLE_PIECE, Color32::from_rgb(0x9b, 0x59, 0xb6), "插件"),
        ] {
            if tool(&mut tbu, icon, color, label, pg == p, false).clicked() {
                self.toggle(p);
            }
        }
        // Beta (游戏内功能 / OpenCraft Agent / 地图下载): Prism has no 更多 page in its toolbar.
        let beta_on = pg == Page::More && self.more.sub == more::Sub::Beta;
        if tool(&mut tbu, ph::FLASK, Color32::from_rgb(0xe6, 0x7e, 0x22), "Beta", beta_on, false).clicked() {
            if beta_on {
                self.toggle(Page::More);
            } else {
                self.open_more(more::Sub::Beta);
            }
        }
        for (p, id, title, _) in crate::plugins::pages() {
            let page = Page::Plugin(p, id);
            if tool(&mut tbu, ph::PLUG, t.accent, &title, pg == page, false).clicked() {
                self.toggle(page);
            }
        }
        let hr = tool(&mut tbu, ph::QUESTION, Color32::from_rgb(0x34, 0x98, 0xdb), "帮助", pg == Page::More && self.more.sub != more::Sub::Beta, true);
        let mut help_go = None;
        egui::Popup::menu(&hr).show(|ui| {
            for (i, (icon, label)) in [(ph::TOOLBOX, "百宝箱"), (ph::LIGHTBULB, "你知道吗"), (ph::TERMINAL_WINDOW, "查看日志"), (ph::ARROW_CIRCLE_UP, "检查更新"), (ph::INFO, "关于 / 系统信息"), (ph::FLASK, "Beta 测试版功能")].into_iter().enumerate() {
                if ui.button(format!("{icon}  {label}")).clicked() {
                    help_go = Some(i);
                }
            }
        });
        match help_go {
            Some(0) => self.open_more(more::Sub::Toolbox),
            Some(1) => self.open_more(more::Sub::Tips),
            Some(2) => self.open_logs(None),
            Some(3) => core::selfupdate::start_check(false, true),
            Some(5) => self.open_more(more::Sub::Beta),
            Some(_) => {
                self.settings.tab = settings::TAB_ABOUT;
                self.go(Page::Settings);
            }
            None => {}
        }
        tbu.add(egui::Separator::default().vertical().spacing(10.0));
        let cat_on = !pcfg.cat_hidden && pcfg.cat != "none";
        let cr = tool(&mut tbu, ph::CAT, if t.dark { Color32::from_rgb(0xef, 0xf0, 0xf1) } else { Color32::from_rgb(0x23, 0x26, 0x29) }, "", false, false);
        if cr.on_hover_text(if cat_on { "隐藏猫猫" } else { "显示猫猫" }).clicked() {
            config::update(|c| {
                if c.prism.cat == "none" {
                    c.prism.cat.clear();
                    c.prism.cat_hidden = false;
                } else {
                    c.prism.cat_hidden = !c.prism.cat_hidden;
                }
            });
        }
        // account chip on the right
        let acc = core::accounts::selected();
        tbu.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let name = acc.as_ref().map(|a| a.name.clone()).unwrap_or("无账户".into());
            let resp = ui.add(egui::Button::new(format!("{name}  {}", ph::CARET_DOWN)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, t.border)));
            self.avatar(ui, acc.as_ref(), 22.0);
            egui::Popup::menu(&resp).show(|ui| {
                for a in core::accounts::list() {
                    let on = acc.as_ref().map(|x| x.id == a.id).unwrap_or(false);
                    if ui.selectable_label(on, format!("{} ({})", a.name, a.kind_name())).clicked() {
                        core::accounts::select(&a.id);
                    }
                }
                ui.separator();
                if ui.button("管理账户…").clicked() {
                    self.go(Page::Accounts);
                }
            });
        });

        // status bar
        let sb = Rect::from_min_max(egui::pos2(full.left(), full.bottom() - 24.0), full.max);
        ui.painter().rect_filled(sb, 0.0, t.bg);
        ui.painter().hline(sb.x_range(), sb.top() + 0.5, Stroke::new(1.0, t.border));
        let total_play: u64 = self.home.list.iter().map(|i| i.settings.play_time).sum();
        let status = match self.home.selected_instance() {
            Some(i) => format!("Minecraft {}  ·  上次游玩 {}", i.mc_version, human_ago(i.settings.last_played)),
            None => "没有实例".into(),
        };
        ui.painter().text(sb.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, status, FontId::proportional(12.0), t.text);
        ui.painter().text(sb.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, format!("总游戏时长：{}", human_duration(total_play)), FontId::proportional(12.0), t.text);

        let body = Rect::from_min_max(egui::pos2(full.left(), tb.bottom()), egui::pos2(full.right(), sb.top()));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body));
        if self.page == Page::Home {
            self.page_body(&mut b);
        } else {
            // Prism opens everything else as a dialog-like page with a Close footer.
            let foot = Rect::from_min_max(egui::pos2(body.left(), body.bottom() - 44.0), body.max);
            let content = Rect::from_min_max(body.min, egui::pos2(body.right(), foot.top()));
            let mut c = b.new_child(egui::UiBuilder::new().max_rect(content));
            self.page_body(&mut c);
            b.painter().hline(foot.x_range(), foot.top() + 0.5, Stroke::new(1.0, t.border));
            let mut f = b.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(Vec2::new(12.0, 8.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if f.add(egui::Button::new(format!("{}  关闭", ph::X)).min_size(Vec2::new(90.0, 26.0))).clicked() {
                self.go(Page::Home);
            }
            if !self.history.is_empty() && f.add(egui::Button::new(format!("{}  返回", ph::ARROW_LEFT)).min_size(Vec2::new(90.0, 26.0))).clicked() {
                self.back();
            }
        }
    }

    fn toggle(&mut self, p: Page) {
        if self.page == p {
            self.go(Page::Home);
        } else {
            self.go(p);
        }
    }

    /* ---------------- BakaXL ---------------- */
    fn layout_baka(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let full = ui.max_rect();
        // accent window border
        ui.painter().rect_stroke(full, 0.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), 32.0));
        self.title_bar_interact(ui, bar);
        ui.painter().text(bar.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, format!("OPEN CRAFT LAUNCHER   v{}", core::VERSION), FontId::proportional(12.5), t.text.gamma_multiply(0.85));
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
        self.window_buttons(&mut bu, t.text, t.hover, 0);
        let body = Rect::from_min_max(egui::pos2(full.left() + 1.0, bar.bottom()), full.max - Vec2::splat(1.0));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body));
        if self.page == Page::Home {
            self.page_body(&mut b);
            return;
        }
        // Metro page header: round back button + big title
        let head = Rect::from_min_size(body.min, Vec2::new(body.width(), 70.0));
        let back = Rect::from_center_size(head.left_center() + Vec2::new(40.0, 0.0), Vec2::splat(38.0));
        let resp = b.interact(back, b.scope_id().with("metro-back"), Sense::click());
        b.painter().circle_stroke(back.center(), 18.0, Stroke::new(2.0, if resp.hovered() { t.accent } else { t.text }));
        b.painter().text(back.center(), Align2::CENTER_CENTER, ph::ARROW_LEFT, FontId::proportional(18.0), if resp.hovered() { t.accent } else { t.text });
        if resp.clicked() {
            self.back();
        }
        b.painter().text(egui::pos2(back.right() + 18.0, head.center().y), Align2::LEFT_CENTER, self.page.title(), FontId::proportional(32.0), t.text);
        let content = Rect::from_min_max(egui::pos2(body.left(), head.bottom()), body.max);
        let mut c = b.new_child(egui::UiBuilder::new().max_rect(content));
        self.page_body(&mut c);
    }

    /* ---------------- overlays ---------------- */
    fn draw_tasks(&mut self, ctx: &egui::Context) {
        let update = core::selfupdate::state();
        let mut list = tasks::list();
        // The update has its own compact progress and cancellation controls.
        if let Some(task) = &update.task {
            list.retain(|item| item.id != task.id);
        }
        if list.is_empty() {
            return;
        }
        let t = self.theme.clone();
        egui::Area::new(egui::Id::unique("tasks")).anchor(Align2::LEFT_BOTTOM, Vec2::new(14.0, if update.background { -82.0 } else { -14.0 })).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(ui.visuals().window_fill).corner_radius(t.radius.max(4)).inner_margin(12).show(ui, |ui| {
                ui.set_width(300.0);
                ui.label(RichText::new(format!("{}  任务", ph::LIST_CHECKS)).strong());
                for task in list.iter().rev().take(4) {
                    let s = task.state();
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&task.title).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if s.done {
                                if ui.small_button(ph::X).clicked() {
                                    tasks::dismiss(task.id);
                                }
                            } else if ui.small_button("取消").clicked() {
                                task.cancel();
                            }
                        });
                    });
                    if let Some(e) = &s.error {
                        ui.label(RichText::new(e).color(t.danger).size(12.0));
                    } else if s.done {
                        ui.label(RichText::new("完成").color(t.success).size(12.0));
                    } else {
                        ui.label(weak(&t, format!("{} {}", s.stage, s.detail)));
                        match s.progress {
                            Some(p) => {
                                ui.add(egui::ProgressBar::new(p).desired_height(6.0).fill(t.accent));
                            }
                            None => {
                                ui.add(egui::ProgressBar::new(((ctx.input(|i| i.time) * 0.7) % 1.0) as f32).desired_height(6.0).fill(t.accent.gamma_multiply(0.6)));
                            }
                        }
                    }
                }
            });
        });
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        let now = self.frame_time;
        self.toasts.retain(|t| now - t.born < 5.0);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        let t = self.theme.clone();
        egui::Area::new(egui::Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
            for toast in self.toasts.iter().rev().take(5) {
                let (icon, c) = match toast.kind {
                    ToastKind::Info => (ph::INFO, t.accent),
                    ToastKind::Success => (ph::CHECK_CIRCLE, t.success),
                    ToastKind::Warn => (ph::WARNING, t.warn),
                    ToastKind::Error => (ph::X_CIRCLE, t.danger),
                };
                egui::Frame::popup(ui.style()).fill(ui.visuals().window_fill).corner_radius(t.radius.max(4)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).color(c).size(18.0));
                        ui.add(egui::Label::new(&toast.text).wrap());
                    });
                });
                ui.add_space(6.0);
            }
        });
    }

    /// A server asks to use the OC remote service: trust it or not.
    fn draw_remote_prompt(&mut self, ctx: &egui::Context) {
        let Some(p) = crate::remote::pending() else { return };
        let t = self.theme.clone();
        let perms = core::config::get().remote.perms;
        let mut result = None;
        egui::Modal::new(egui::Id::unique("remote-trust")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::BROADCAST).size(22.0).color(t.accent));
                ui.heading("OC 远程服务请求");
            });
            ui.add_space(6.0);
            ui.label(RichText::new(format!("服务器「{}」({}) 想要向启动器发送指令。", p.name, p.address)).strong());
            ui.add_space(4.0);
            ui.label("信任后，它可以：");
            ui.label(widgets::weak(&t, "· 显示消息、获取启动器信息"));
            for (k, label, _) in crate::remote::PERMS {
                if perms.iter().any(|x| x == k) {
                    let warn = *k == "mods.write";
                    let text = format!("· {label}{}", if warn { "（会在你的电脑上运行代码）" } else { "" });
                    ui.label(if warn { RichText::new(text).color(t.warn) } else { widgets::weak(&t, text) });
                }
            }
            ui.add_space(4.0);
            ui.label(widgets::weak(&t, "可在 设置 → 远程服务 中修改权限或撤销信任。"));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::primary(ui, &t, "信任此服务器").clicked() {
                    result = Some(true);
                }
                if ui.button("拒绝").clicked() {
                    result = Some(false);
                }
            });
        });
        if let Some(ok) = result {
            crate::remote::decide(ok);
        }
    }

    /// 「千万别点」: a box whose three buttons all say 「确定」. Closing it any
    /// other way (Esc / clicking outside) counts as backing out.
    fn draw_prank_dialog(&mut self, ctx: &egui::Context) {
        if !self.prank_dialog.open {
            return;
        }
        let t = self.theme.clone();
        let mut confirmed = false;
        let n = config::get().dont_click_count;
        let modal = egui::Modal::new(egui::Id::unique("dont-click")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("千万别点").size(18.0).strong());
            ui.add_space(8.0);
            ui.label("你确定要继续吗？\n后果自负，启动器概不负责。");
            if n > 0 {
                ui.add_space(4.0);
                ui.label(weak(&t, format!("你已经点过 {n} 次了。")));
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for i in 0..3 {
                    let b = egui::Button::new(RichText::new("确定").color(if i == 0 { Color32::WHITE } else { t.text })).min_size(Vec2::new(76.0, 30.0));
                    let b = if i == 0 { b.fill(t.accent) } else { b };
                    if ui.add(b).clicked() {
                        confirmed = true;
                    }
                }
            });
        });
        if confirmed {
            self.prank_dialog.open = false;
            more::dont_click_confirmed(self);
        } else if modal.should_close() {
            self.prank_dialog.open = false;
        }
    }

    fn draw_message(&mut self, ctx: &egui::Context) {
        let Some((title, text)) = &self.message else { return };
        let (title, text) = (title.clone(), text.clone());
        let mut close = false;
        let r = egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(&title);
            ui.add_space(6.0);
            ui.label(&text);
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("确定").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    close = true;
                }
            });
        });
        if close || r.should_close() {
            self.message = None;
        }
    }

    fn draw_confirm(&mut self, ctx: &egui::Context) {
        let Some((title, text, _)) = &self.confirm else { return };
        let (title, text) = (title.clone(), text.clone());
        let t = self.theme.clone();
        let mut result = None;
        egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(&title);
            ui.add_space(6.0);
            ui.label(&text);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if danger(ui, &t, "确定").clicked() {
                    result = Some(true);
                }
                if ui.button("取消").clicked() {
                    result = Some(false);
                }
            });
        });
        if let Some(ok) = result {
            if let Some((_, _, f)) = self.confirm.take() {
                if ok {
                    f(self);
                }
            }
        }
    }
}

/// Resize handles for the undecorated window.
fn resize_edges(ctx: &egui::Context, rect: Rect) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let m = 5.0;
    let l = pos.x - rect.left() < m;
    let r = rect.right() - pos.x < m;
    let tp = pos.y - rect.top() < m;
    let b = rect.bottom() - pos.y < m;
    use egui::viewport::ResizeDirection as D;
    let dir = match (l, r, tp, b) {
        (true, _, true, _) => Some((D::NorthWest, egui::CursorIcon::ResizeNorthWest)),
        (_, true, true, _) => Some((D::NorthEast, egui::CursorIcon::ResizeNorthEast)),
        (true, _, _, true) => Some((D::SouthWest, egui::CursorIcon::ResizeSouthWest)),
        (_, true, _, true) => Some((D::SouthEast, egui::CursorIcon::ResizeSouthEast)),
        (true, ..) => Some((D::West, egui::CursorIcon::ResizeWest)),
        (_, true, ..) => Some((D::East, egui::CursorIcon::ResizeEast)),
        (_, _, true, _) => Some((D::North, egui::CursorIcon::ResizeNorth)),
        (_, _, _, true) => Some((D::South, egui::CursorIcon::ResizeSouth)),
        _ => None,
    };
    if let Some((d, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
        }
    }
}

/// Side-tab container: renders tabs the way each layout does and returns the body ui.
pub fn tabbed(theme: &Theme, ui: &mut Ui, id: &str, tabs: &[(&str, &str)], current: &mut usize, body: impl FnOnce(&mut Ui, usize)) {
    tabbed_groups(theme, ui, id, tabs, &[], current, body)
}

/// Side tabs with group headings: `groups` = (index of first tab, heading).
pub fn tabbed_groups(theme: &Theme, ui: &mut Ui, id: &str, tabs: &[(&str, &str)], groups: &[(usize, &str)], current: &mut usize, body: impl FnOnce(&mut Ui, usize)) {
    let t = theme.clone();
    let full = ui.max_rect();
    match t.layout {
        Layout::OpenCraft => opencraft::tabs(ui, &t, id, tabs, current, body),
        Layout::Baka => {
            // Pivot headers
            let head = Rect::from_min_size(full.min + Vec2::new(30.0, 0.0), Vec2::new(full.width() - 30.0, 40.0));
            let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(head).layout(egui::Layout::left_to_right(egui::Align::Center)));
            hu.spacing_mut().item_spacing.x = 22.0;
            for (i, (_, label)) in tabs.iter().enumerate() {
                let on = i == *current;
                let r = hu.add(egui::Label::new(RichText::new(*label).size(19.0).color(if on { t.text } else { t.weak })).sense(Sense::click()));
                if r.clicked() {
                    *current = i;
                }
            }
            let rest = Rect::from_min_max(egui::pos2(full.left(), head.bottom()), full.max);
            let mut b = ui.new_child(egui::UiBuilder::new().max_rect(rest));
            body(&mut b, *current);
        }
        _ => {
            let w = match t.layout {
                Layout::Pcl => 160.0,
                Layout::Hmcl => 190.0,
                _ => 170.0,
            };
            let side = Rect::from_min_size(full.min, Vec2::new(w, full.height()));
            let p = ui.painter();
            match t.layout {
                Layout::Pcl => {
                    p.rect_filled(side, 0.0, t.side);
                }
                Layout::Hmcl => {
                    p.rect_filled(side, 0.0, t.side);
                }
                _ => {
                    p.rect_filled(side.shrink(8.0), 2.0, t.panel);
                    p.rect_stroke(side.shrink(8.0), 2.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                }
            }
            let inner = if t.layout == Layout::Prism { side.shrink(10.0) } else { side.shrink2(Vec2::new(0.0, 10.0)) };
            let mut s = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt((id, "tabs")));
            s.spacing_mut().item_spacing.y = if t.layout == Layout::Prism { 1.0 } else { 2.0 };
            for (i, (icon, label)) in tabs.iter().enumerate() {
                if let Some((_, g)) = groups.iter().find(|(gi, _)| *gi == i) {
                    nav_group(&mut s, &t, g, inner.width());
                }
                let h = if t.layout == Layout::Prism { 30.0 } else if t.layout == Layout::Pcl { 42.0 } else { 40.0 };
                if nav_item(&mut s, &t, icon, label, i == *current, inner.width(), h).clicked() {
                    *current = i;
                }
            }
            let rest = Rect::from_min_max(egui::pos2(side.right(), full.top()), full.max);
            let mut b = ui.new_child(egui::UiBuilder::new().max_rect(rest).id_salt((id, "body", *current)));
            body(&mut b, *current);
        }
    }
}

/// Standard scrolling content area with page padding.
pub fn scroll_page(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 18 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            add(ui);
        });
    });
}

pub fn run() -> eframe::Result<()> {
    let c = config::get();
    let icon = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut vp = egui::ViewportBuilder::default()
        .with_title(format!("Open Craft Launcher v{}", core::VERSION))
        .with_inner_size([1000.0, 640.0])
        .with_min_inner_size([820.0, 520.0])
        .with_decorations(c.native_titlebar)
        .with_transparent(false)
        .with_app_id("opencraft-launcher");
    if let Some(i) = icon {
        vp = vp.with_icon(std::sync::Arc::new(i));
    }
    let opts = eframe::NativeOptions { viewport: vp, centered: true, ..Default::default() };
    eframe::run_native("Open Craft Launcher", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
