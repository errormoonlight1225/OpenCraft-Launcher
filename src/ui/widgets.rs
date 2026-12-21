//! Shared widgets and painting helpers.

use super::theme::{mix, Layout, Theme};
use egui::{Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as ph;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A result computed on a worker thread.
pub struct Async<T: Send + 'static> {
    slot: Arc<Mutex<Option<Result<T, String>>>>,
    pub busy: bool,
    pub value: Option<Result<T, String>>,
}

impl<T: Send + 'static> Default for Async<T> {
    fn default() -> Self {
        Self { slot: Arc::new(Mutex::new(None)), busy: false, value: None }
    }
}

impl<T: Send + 'static> Async<T> {
    pub fn start(&mut self, f: impl FnOnce() -> Result<T, String> + Send + 'static) {
        let slot = Arc::new(Mutex::new(None));
        self.slot = slot.clone();
        self.busy = true;
        std::thread::spawn(move || {
            let r = f();
            *slot.lock().unwrap() = Some(r);
            crate::core::request_repaint();
        });
    }
    /// Move a finished result into `value`. Returns true when it just arrived.
    pub fn poll(&mut self) -> bool {
        if let Some(r) = self.slot.lock().unwrap().take() {
            self.value = Some(r);
            self.busy = false;
            return true;
        }
        false
    }
    pub fn ok(&self) -> Option<&T> {
        self.value.as_ref().and_then(|r| r.as_ref().ok())
    }
    pub fn err(&self) -> Option<&String> {
        self.value.as_ref().and_then(|r| r.as_ref().err())
    }
    pub fn idle(&self) -> bool {
        !self.busy && self.value.is_none()
    }
}

/// Remote images (plugin icons, mod icons, skins) loaded into egui's bytes loader.
#[derive(Default)]
pub struct Images {
    state: Arc<Mutex<HashMap<String, Option<Option<Vec<u8>>>>>>,
    registered: std::collections::HashSet<String>,
}

impl Images {
    /// `bytes://` URI for an http(s) image once it has loaded.
    pub fn uri(&mut self, ctx: &egui::Context, url: &str) -> Option<String> {
        if url.is_empty() {
            return None;
        }
        let key = format!("bytes://img/{}", crate::core::net::sha256_bytes(url.as_bytes()));
        let ext = if url.to_lowercase().split('?').next().unwrap_or("").ends_with(".svg") { ".svg" } else { ".png" };
        let full = format!("{key}{ext}");
        if self.registered.contains(&full) {
            return Some(full);
        }
        let mut st = self.state.lock().unwrap();
        match st.get_mut(url) {
            None => {
                st.insert(url.to_string(), None);
                let s = self.state.clone();
                let u = url.to_string();
                std::thread::spawn(move || {
                    let r = crate::core::net::get_raw(&u, &[]).ok().filter(|(c, _)| *c == 200).map(|(_, b)| b);
                    s.lock().unwrap().insert(u, Some(r));
                    crate::core::request_repaint();
                });
                None
            }
            Some(None) => None,
            Some(Some(None)) => None,
            Some(Some(Some(bytes))) => {
                let b = std::mem::take(bytes);
                ctx.include_bytes(full.clone(), b);
                drop(st);
                self.registered.insert(full.clone());
                Some(full)
            }
        }
    }
}

/// Card container with the layout's look.
pub fn card<R>(ui: &mut Ui, t: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (fill, stroke, radius, shadow) = match t.layout {
        Layout::OpenCraft => (t.panel, Stroke::new(1.0, t.border), 13, false),
        Layout::Pcl => (t.panel, Stroke::NONE, 7, true),
        Layout::Hmcl => (t.panel, Stroke::NONE, 4, true),
        Layout::Prism => (t.panel, Stroke::new(1.0, t.border), 2, false),
        Layout::Baka => (t.panel, Stroke::NONE, 0, false),
    };
    let mut f = egui::Frame::NONE.fill(fill).stroke(stroke).corner_radius(radius).inner_margin(egui::Margin::symmetric(16, 13));
    if shadow {
        f = f.shadow(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(if t.dark { 70 } else { 18 }) });
    }
    f.show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    })
    .inner
}

/// Card with a title line.
pub fn section<R>(ui: &mut Ui, t: &Theme, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if t.layout == Layout::Hmcl {
        // HMCL: the heading sits above the card
        ui.add_space(4.0);
        ui.label(RichText::new(title).size(15.0).color(t.text.gamma_multiply(0.85)));
        return card(ui, t, add);
    }
    card(ui, t, |ui| {
        match t.layout {
            Layout::Prism => {
                ui.label(RichText::new(title).strong());
            }
            Layout::Baka => {
                ui.label(RichText::new(title).size(18.0).color(t.text));
            }
            Layout::Hmcl => {
                ui.label(RichText::new(title).size(15.0).strong().color(t.accent));
            }
            Layout::OpenCraft | Layout::Pcl => {
                ui.label(RichText::new(title).size(15.0).strong());
            }
        }
        ui.add_space(4.0);
        add(ui)
    })
}

/// Primary (accent filled) button.
pub fn primary(ui: &mut Ui, t: &Theme, text: impl Into<String>) -> Response {
    let text = text.into();
    let b = egui::Button::new(RichText::new(text).color(t.accent_text)).fill(t.accent).stroke(Stroke::NONE).corner_radius(CornerRadius::same(t.radius));
    ui.add(b)
}

pub fn danger(ui: &mut Ui, t: &Theme, text: impl Into<String>) -> Response {
    let b = egui::Button::new(RichText::new(text.into()).color(Color32::WHITE)).fill(t.danger).stroke(Stroke::NONE);
    ui.add(b)
}

pub fn icon_text(icon: &str, text: &str) -> String {
    format!("{icon}  {text}")
}

/// Flat clickable row (nav items, list entries).
/// Small grey group heading in a side navigation (PCL "Minecraft", HMCL "启动器").
pub fn nav_group(ui: &mut Ui, t: &Theme, text: &str, width: f32) {
    match t.layout {
        Layout::Hmcl => {
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
            let x0 = r.left() + 16.0;
            ui.painter().text(egui::pos2(x0, r.center().y - 1.0), Align2::LEFT_CENTER, text, FontId::proportional(13.0), t.text);
            ui.painter().hline(x0..=r.right() - 12.0, r.bottom() - 1.0, Stroke::new(1.0, t.text.gamma_multiply(0.5)));
        }
        // Prism's and BakaXL's lists have no group headings
        Layout::OpenCraft | Layout::Prism | Layout::Baka => {
            let _ = text;
        }
        Layout::Pcl => {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
            ui.painter().text(egui::pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), t.weak);
        }
    }
}

pub fn nav_item(ui: &mut Ui, t: &Theme, icon: &str, text: &str, active: bool, width: f32, height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    match t.layout {
        Layout::OpenCraft => {
            if active || hovered {
                p.rect_filled(rect.shrink2(Vec2::new(4., 1.)), 9., if active { mix(t.panel, t.accent, 0.14) } else { t.hover });
            }
        }
        Layout::Pcl => {
            // PCL: no fill for the current item, just accent text and a bar on the edge
            if hovered && !active {
                p.rect_filled(rect, 0.0, t.accent.gamma_multiply(0.06));
            }
            if active {
                p.rect_filled(Rect::from_min_size(egui::pos2(rect.left(), rect.top() + height * 0.22), Vec2::new(3.0, height * 0.56)), 1.5, t.accent);
            }
        }
        Layout::Hmcl => {
            if active {
                p.rect_filled(rect, 0.0, mix(t.side, t.accent, 0.16));
            } else if hovered {
                p.rect_filled(rect, 0.0, t.hover);
            }
        }
        Layout::Prism => {
            if active {
                p.rect_filled(rect, 2.0, mix(t.panel, t.accent, 0.35));
                p.rect_stroke(rect, 2.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            } else if hovered {
                p.rect_filled(rect, 2.0, t.hover);
            }
        }
        Layout::Baka => {
            if active {
                p.rect_filled(rect, 0.0, t.accent);
            } else if hovered {
                p.rect_filled(rect, 0.0, t.hover);
            }
        }
    }
    let fg = if active && t.layout == Layout::Baka {
        Color32::WHITE
    } else if active && t.layout != Layout::Prism {
        t.accent
    } else {
        t.text
    };
    let x = rect.left() + if t.layout == Layout::Pcl { 18.0 } else { 14.0 };
    if !icon.is_empty() {
        p.text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, icon, FontId::proportional(17.0), fg);
    }
    p.text(egui::pos2(x + if icon.is_empty() { 0.0 } else { 28.0 }, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(14.5), fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pill selector (segmented control). Returns the new selection.
pub fn pills(ui: &mut Ui, t: &Theme, items: &[&str], selected: usize) -> usize {
    let mut out = selected;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, it) in items.iter().enumerate() {
            let on = i == selected;
            let text = RichText::new(*it).color(if on { t.accent_text } else { t.text });
            let b = egui::Button::new(text)
                .fill(if on { t.accent } else { Color32::TRANSPARENT })
                .stroke(if on { Stroke::NONE } else { Stroke::new(1.0, t.border) })
                .corner_radius(CornerRadius::same(if t.layout == Layout::Pcl { 13 } else { t.radius }));
            if ui.add(b).clicked() {
                out = i;
            }
        }
    });
    out
}

/// Small coloured tag.
pub fn tag(ui: &mut Ui, color: Color32, text: &str) {
    egui::Frame::NONE.fill(color.gamma_multiply(0.16)).corner_radius(3).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).size(11.5).color(color));
    });
}

pub fn weak(t: &Theme, s: impl Into<String>) -> RichText {
    RichText::new(s.into()).color(t.weak).size(12.5)
}

pub fn human_bytes(b: u64) -> String {
    let f = b as f64;
    if f >= 1073741824.0 {
        format!("{:.1} GB", f / 1073741824.0)
    } else if f >= 1048576.0 {
        format!("{:.1} MB", f / 1048576.0)
    } else if f >= 1024.0 {
        format!("{:.0} KB", f / 1024.0)
    } else {
        format!("{b} B")
    }
}

pub fn human_duration(secs: u64) -> String {
    if secs >= 3600 {
        format!("{} 小时 {} 分", secs / 3600, secs % 3600 / 60)
    } else if secs >= 60 {
        format!("{} 分钟", secs / 60)
    } else {
        format!("{secs} 秒")
    }
}

pub fn human_ago(ms: u64) -> String {
    if ms == 0 {
        return "从未".into();
    }
    let d = crate::core::platform::now_ms().saturating_sub(ms) / 1000;
    if d < 60 {
        "刚刚".into()
    } else if d < 3600 {
        format!("{} 分钟前", d / 60)
    } else if d < 86400 {
        format!("{} 小时前", d / 3600)
    } else {
        format!("{} 天前", d / 86400)
    }
}

pub fn human_count(n: u64) -> String {
    if n >= 100_000_000 {
        format!("{:.1} 亿", n as f64 / 1e8)
    } else if n >= 10_000 {
        format!("{:.1} 万", n as f64 / 1e4)
    } else {
        n.to_string()
    }
}

/// Paint a vertical two-colour gradient.
pub fn gradient(ui: &Ui, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Diagonal gradient (top-left → bottom-right).
pub fn gradient_diag(ui: &Ui, rect: Rect, a: Color32, b: Color32) {
    let m = mix(a, b, 0.5);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), m);
    mesh.colored_vertex(rect.left_bottom(), m);
    mesh.colored_vertex(rect.right_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Square block icon for an instance (by loader).
pub fn loader_icon(loader: &str) -> (&'static str, Color32) {
    match loader {
        "fabric" => (ph::SCROLL, Color32::from_rgb(0xdb, 0xb6, 0x87)),
        "quilt" => (ph::SQUARES_FOUR, Color32::from_rgb(0x9b, 0x6b, 0xd6)),
        "forge" => (ph::HAMMER, Color32::from_rgb(0x5c, 0x7c, 0xa8)),
        "neoforge" => (ph::FIRE, Color32::from_rgb(0xe0, 0x80, 0x3a)),
        "optifine" => (ph::EYE, Color32::from_rgb(0xc0, 0x40, 0x40)),
        "snapshot" => (ph::CODE, Color32::from_rgb(0xc8, 0x7a, 0x45)),
        "fool" => (ph::SMILEY_WINK, Color32::from_rgb(0xd9, 0x5c, 0x9a)),
        "old" => (ph::HOURGLASS_MEDIUM, Color32::from_rgb(0x8d, 0x7b, 0x68)),
        _ => (ph::CUBE, Color32::from_rgb(0x5c, 0xa1, 0x4e)),
    }
}

/// Draw a grass-block style tile for an instance icon.
pub fn instance_tile(ui: &mut Ui, loader: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let (icon, c) = loader_icon(loader);
    let p = ui.painter();
    p.rect_filled(rect, size * 0.16, mix(c, Color32::BLACK, 0.1));
    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(size, size * 0.32)), CornerRadius { nw: (size * 0.16) as u8, ne: (size * 0.16) as u8, sw: 0, se: 0 }, mix(c, Color32::WHITE, 0.25));
    p.text(rect.center() + Vec2::new(0.0, size * 0.08), Align2::CENTER_CENTER, icon, FontId::proportional(size * 0.5), Color32::WHITE);
    resp
}

/// Crop a Minecraft skin's face (with hat layer) into a texture.
pub fn skin_face(ctx: &egui::Context, key: &str, png: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    if img.width() < 64 {
        return None;
    }
    let s = img.width() / 64;
    let mut out = egui::ColorImage::filled([8, 8], Color32::TRANSPARENT);
    for y in 0..8 {
        for x in 0..8 {
            let base = img.get_pixel((8 + x) * s, (8 + y) * s);
            let hat = img.get_pixel((40 + x) * s, (8 + y) * s);
            let c = if hat[3] > 0 { hat } else { base };
            out[(x as usize, y as usize)] = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 255);
        }
    }
    Some(ctx.load_texture(key, out, egui::TextureOptions::NEAREST))
}

/// Steve-ish placeholder face generated from the name.
pub fn placeholder_face(ui: &mut Ui, name: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let skin = Color32::from_rgb(0xc6, 0x8e, 0x6b);
    let hair = Color32::from_rgb(((h >> 3) % 90 + 40) as u8, ((h >> 9) % 60 + 25) as u8, ((h >> 15) % 50 + 15) as u8);
    let p = ui.painter();
    let px = size / 8.0;
    p.rect_filled(rect, 2.0, skin);
    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(size, px * 2.0)), 0.0, hair);
    p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, px * 2.0), Vec2::new(px, px)), 0.0, hair);
    p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(px * 7.0, px * 2.0), Vec2::new(px, px)), 0.0, hair);
    for (x, c) in [(1.0, Color32::WHITE), (2.0, Color32::from_rgb(0x3b, 0x2a, 0x7a)), (5.0, Color32::from_rgb(0x3b, 0x2a, 0x7a)), (6.0, Color32::WHITE)] {
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(px * x, px * 4.0), Vec2::new(px, px)), 0.0, c);
    }
    p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(px * 3.0, px * 6.0), Vec2::new(px * 2.0, px)), 0.0, Color32::from_rgb(0x8a, 0x4c, 0x3d));
    resp
}

pub fn spinner_label(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

pub fn empty_state(ui: &mut Ui, t: &Theme, icon: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(30.0);
        ui.label(RichText::new(icon).size(40.0).color(t.weak));
        ui.label(RichText::new(text).color(t.weak));
        ui.add_space(30.0);
    });
}

/// Labelled form row: label column + control.
pub fn form_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized([110.0, 26.0], egui::Label::new(label).halign(egui::Align::LEFT));
        add(ui);
    });
}
