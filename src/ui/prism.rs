//! Prism layout theming, modelled on Prism Launcher's
//! Settings → Launcher → User Interface: a widget theme (System, Fusion,
//! Dark, Bright or a custom theme folder), an icon theme and a background
//! "cat" in the instance view.
//!
//! Custom themes use the same `theme.json` format as Prism (a folder in
//! `themes/` with `name` and a `colors` map of Qt palette roles), so existing
//! Prism colour themes can be dropped in. Cat packs are images, or folders with
//! a Prism-style `catpack.json` whose variants change with the date.

use super::theme::{hex, mix, Layout, Theme};
use crate::core::{config::PrismConfig, paths};
use egui::Color32;
use serde_json::Value;
use std::path::PathBuf;

/// The Qt palette roles a theme defines.
#[derive(Clone, Copy, Debug)]
pub struct QtPalette {
    pub window: Color32,
    pub window_text: Color32,
    pub base: Color32,
    pub alternate_base: Color32,
    pub text: Color32,
    pub button: Color32,
    pub button_text: Color32,
    pub highlight: Color32,
    pub highlighted_text: Color32,
    pub link: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Breeze-like native look (what "System" gives on most desktops).
const SYSTEM_LIGHT: QtPalette = QtPalette {
    window: rgb(239, 240, 241),
    window_text: rgb(35, 38, 41),
    base: rgb(252, 252, 252),
    alternate_base: rgb(246, 247, 247),
    text: rgb(35, 38, 41),
    button: rgb(246, 247, 247),
    button_text: rgb(35, 38, 41),
    highlight: rgb(61, 174, 233),
    highlighted_text: rgb(255, 255, 255),
    link: rgb(41, 128, 185),
};
const SYSTEM_DARK: QtPalette = QtPalette {
    window: rgb(49, 54, 59),
    window_text: rgb(239, 240, 241),
    base: rgb(35, 38, 41),
    alternate_base: rgb(42, 46, 50),
    text: rgb(239, 240, 241),
    button: rgb(59, 64, 69),
    button_text: rgb(239, 240, 241),
    highlight: rgb(61, 174, 233),
    highlighted_text: rgb(255, 255, 255),
    link: rgb(41, 128, 185),
};
/// Qt's Fusion style palette.
const FUSION_LIGHT: QtPalette = QtPalette {
    window: rgb(239, 239, 239),
    window_text: rgb(0, 0, 0),
    base: rgb(255, 255, 255),
    alternate_base: rgb(247, 247, 247),
    text: rgb(0, 0, 0),
    button: rgb(239, 239, 239),
    button_text: rgb(0, 0, 0),
    highlight: rgb(48, 140, 198),
    highlighted_text: rgb(255, 255, 255),
    link: rgb(0, 0, 255),
};
const FUSION_DARK: QtPalette = QtPalette {
    window: rgb(53, 53, 53),
    window_text: rgb(255, 255, 255),
    base: rgb(42, 42, 42),
    alternate_base: rgb(66, 66, 66),
    text: rgb(255, 255, 255),
    button: rgb(53, 53, 53),
    button_text: rgb(255, 255, 255),
    highlight: rgb(42, 130, 218),
    highlighted_text: rgb(255, 255, 255),
    link: rgb(42, 130, 218),
};
/// The launcher's built-in "Dark" theme.
const DARK: QtPalette = QtPalette {
    window: rgb(49, 54, 59),
    window_text: rgb(255, 255, 255),
    base: rgb(35, 38, 41),
    alternate_base: rgb(49, 54, 59),
    text: rgb(255, 255, 255),
    button: rgb(49, 54, 59),
    button_text: rgb(255, 255, 255),
    highlight: rgb(42, 130, 218),
    highlighted_text: rgb(0, 0, 0),
    link: rgb(42, 130, 218),
};
/// The launcher's built-in "Bright" theme.
const BRIGHT: QtPalette = QtPalette {
    window: rgb(239, 240, 241),
    window_text: rgb(49, 54, 59),
    base: rgb(252, 252, 252),
    alternate_base: rgb(239, 240, 241),
    text: rgb(49, 54, 59),
    button: rgb(239, 240, 241),
    button_text: rgb(49, 54, 59),
    highlight: rgb(61, 174, 233),
    highlighted_text: rgb(239, 240, 241),
    link: rgb(41, 128, 185),
};

fn luminance(c: Color32) -> f32 {
    0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32
}

/* ---------------- themes ---------------- */

#[derive(Clone)]
pub struct ThemeEntry {
    pub id: String,
    pub name: String,
    pub tooltip: String,
}

/// Built-in + custom themes (the folder scan is cached).
pub fn themes() -> Vec<ThemeEntry> {
    super::cache::get("prism-themes", themes_uncached)
}

/// All selectable themes: built-ins, then folders in `themes/`.
fn themes_uncached() -> Vec<ThemeEntry> {
    let mut v = vec![
        ThemeEntry { id: "system".into(), name: "系统".into(), tooltip: "跟随系统的浅色 / 深色外观".into() },
        ThemeEntry { id: "fusion".into(), name: "Fusion".into(), tooltip: "Qt Fusion 风格，跟随系统深浅色".into() },
        ThemeEntry { id: "dark".into(), name: "Dark".into(), tooltip: "内置深色主题".into() },
        ThemeEntry { id: "bright".into(), name: "Bright".into(), tooltip: "内置浅色主题".into() },
    ];
    if let Ok(rd) = std::fs::read_dir(paths::themes()) {
        let mut custom: Vec<ThemeEntry> = rd
            .flatten()
            .filter_map(|e| {
                let dir = e.path();
                let j = read_theme_json(&dir)?;
                let folder = e.file_name().to_string_lossy().to_string();
                let name = j["name"].as_str().unwrap_or(&folder).to_string();
                Some(ThemeEntry { id: format!("custom:{folder}"), name, tooltip: format!("themes/{folder}") })
            })
            .collect();
        custom.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        v.extend(custom);
    }
    v
}

fn read_theme_json(dir: &std::path::Path) -> Option<Value> {
    let s = std::fs::read_to_string(dir.join("theme.json")).ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    v.get("colors")?.as_object()?;
    Some(v)
}

/// Palette for a custom theme (Prism theme.json: `colors.Window`, ...).
fn custom_palette(folder: &str) -> Option<QtPalette> {
    let dir = paths::safe_join(&paths::themes(), folder)?;
    let j = read_theme_json(&dir)?;
    let c = &j["colors"];
    let get = |k: &str| c[k].as_str().and_then(|s| hex(&s[..s.len().min(7)]));
    let window = get("Window")?;
    let window_text = get("WindowText").unwrap_or(if luminance(window) < 128.0 { Color32::WHITE } else { Color32::BLACK });
    let base = get("Base").unwrap_or(window);
    Some(QtPalette {
        window,
        window_text,
        base,
        alternate_base: get("AlternateBase").unwrap_or(base),
        text: get("Text").unwrap_or(window_text),
        button: get("Button").unwrap_or(window),
        button_text: get("ButtonText").unwrap_or(window_text),
        highlight: get("Highlight").unwrap_or(rgb(61, 174, 233)),
        highlighted_text: get("HighlightedText").unwrap_or(Color32::WHITE),
        link: get("Link").unwrap_or(rgb(41, 128, 185)),
    })
}

pub fn palette(cfg: &PrismConfig, system_dark: bool) -> QtPalette {
    match cfg.theme.as_str() {
        "fusion" => if system_dark { FUSION_DARK } else { FUSION_LIGHT },
        "dark" => DARK,
        "bright" => BRIGHT,
        id if id.starts_with("custom:") => custom_palette(&id[7..]).unwrap_or(if system_dark { SYSTEM_DARK } else { SYSTEM_LIGHT }),
        _ => if system_dark { SYSTEM_DARK } else { SYSTEM_LIGHT },
    }
}

/// Build the launcher theme from a Qt palette.
pub fn theme_from(p: QtPalette) -> Theme {
    let dark = luminance(p.window) < 128.0;
    Theme {
        layout: Layout::Prism,
        dark,
        accent: p.highlight,
        accent_text: p.highlighted_text,
        bg: p.window,
        bg2: p.window,
        panel: p.base,
        side: p.alternate_base,
        title_bg: mix(p.window, p.window_text, 0.06),
        title_fg: p.window_text,
        text: p.text,
        weak: mix(p.window_text, p.window, 0.42),
        border: mix(p.window, p.window_text, if dark { 0.22 } else { 0.24 }),
        hover: mix(p.base, p.highlight, 0.2),
        radius: 3,
        danger: rgb(0xda, 0x44, 0x53),
        success: rgb(0x27, 0xae, 0x60),
        warn: rgb(0xf6, 0x74, 0x00),
        background_image: None,
        button: Some(p.button),
        link: Some(p.link),
    }
}

/* ---------------- icon themes ---------------- */

pub const ICON_THEMES: [(&str, &str); 6] = [
    ("colored", "彩色"),
    ("bold", "彩色（粗线）"),
    ("fill", "彩色（填充）"),
    ("flat", "扁平（细线）"),
    ("light", "单色（浅色）"),
    ("dark", "单色（深色）"),
];

/// Glyph weight for an icon theme.
pub fn icon_variant(icons: &str) -> egui_phosphor::Variant {
    match icons {
        "bold" => egui_phosphor::Variant::Bold,
        "fill" => egui_phosphor::Variant::Fill,
        "flat" => egui_phosphor::Variant::Light,
        _ => egui_phosphor::Variant::Regular,
    }
}

/// Colour of a toolbar icon whose "colored" tint is `color`.
pub fn icon_color(icons: &str, color: Color32, t: &Theme) -> Color32 {
    match icons {
        "light" => rgb(0xef, 0xf0, 0xf1),
        "dark" => rgb(0x31, 0x36, 0x3b),
        "flat" => mix(color, t.text, 0.25),
        _ => color,
    }
}

/* ---------------- cat packs ---------------- */

fn is_image(p: &std::path::Path) -> bool {
    p.extension().map(|e| matches!(e.to_string_lossy().to_lowercase().as_str(), "png" | "jpg" | "jpeg")).unwrap_or(false)
}

pub fn catpacks() -> Vec<(String, String)> {
    super::cache::get("prism-catpacks", catpacks_uncached)
}

/// Cat packs: (id, display name). Images directly in `catpacks/`, or folders
/// containing `catpack.json` or images.
fn catpacks_uncached() -> Vec<(String, String)> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(paths::catpacks()) {
        for e in rd.flatten() {
            let p = e.path();
            let file = e.file_name().to_string_lossy().to_string();
            if p.is_file() && is_image(&p) {
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(file.clone());
                v.push((file, name));
            } else if p.is_dir() {
                let name = std::fs::read_to_string(p.join("catpack.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .and_then(|j| j["name"].as_str().map(String::from))
                    .unwrap_or(file.clone());
                if cat_image_in(&p).is_some() {
                    v.push((file, name));
                }
            }
        }
    }
    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    v
}

/// Pick the image for a cat pack folder: a dated variant from catpack.json
/// when today falls in its range, else its default, else the first image.
fn cat_image_in(dir: &std::path::Path) -> Option<PathBuf> {
    if let Some(j) = std::fs::read_to_string(dir.join("catpack.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        let (month, day) = today();
        let md = |v: &Value| (v["month"].as_u64().unwrap_or(0) as u32, v["day"].as_u64().unwrap_or(0) as u32);
        for var in j["variants"].as_array().into_iter().flatten() {
            let (s, e) = (md(&var["startTime"]), md(&var["endTime"]));
            let now = (month, day);
            let inside = if s <= e { s <= now && now <= e } else { now >= s || now <= e };
            if inside {
                if let Some(p) = var["path"].as_str().and_then(|f| paths::safe_join(dir, f)).filter(|p| p.is_file()) {
                    return Some(p);
                }
            }
        }
        if let Some(p) = j["default"].as_str().and_then(|f| paths::safe_join(dir, f)).filter(|p| p.is_file()) {
            return Some(p);
        }
    }
    let mut imgs: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_image(p)).collect();
    imgs.sort();
    imgs.into_iter().next()
}

/// Local (month, day) — good enough from UTC plus the platform's offset.
fn today() -> (u32, u32) {
    let secs = crate::core::platform::now_ms() / 1000;
    let days = (secs / 86400) as i64;
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (m, d)
}

/// Drawn every frame on the Prism home view, so the lookup is cached.
pub fn cat_image(id: &str) -> Option<PathBuf> {
    super::cache::get(&format!("prism-cat:{id}"), || cat_image_uncached(id))
}

fn cat_image_uncached(id: &str) -> Option<PathBuf> {
    if id.is_empty() || id == "none" {
        return None;
    }
    let p = paths::safe_join(&paths::catpacks(), id)?;
    if p.is_file() {
        Some(p)
    } else if p.is_dir() {
        cat_image_in(&p)
    } else {
        None
    }
}

/// The built-in cat: an original sitting-cat silhouette drawn with shapes,
/// looking at your instances from the bottom-right corner.
pub fn paint_default_cat(p: &egui::Painter, area: egui::Rect, t: &Theme, opacity: u8) {
    use egui::{epaint::CubicBezierShape, pos2, vec2, Shape, Stroke};
    let h = (area.height() * 0.42).clamp(90.0, 170.0);
    let u = h / 150.0;
    let ox = area.right() - 80.0 * u;
    let by = area.bottom() - 4.0 * u;
    let base = mix(t.panel, t.text, if t.dark { 0.16 } else { 0.11 });
    let c = base.gamma_multiply(opacity as f32 / 100.0);
    let pt = |x: f32, y: f32| pos2(ox + x * u, by - y * u);
    // tail first, so the body covers its root
    p.add(CubicBezierShape::from_points_stroke([pt(24.0, 10.0), pt(78.0, 6.0), pt(84.0, 58.0), pt(58.0, 84.0)], false, Color32::TRANSPARENT, Stroke::new(10.0 * u, c)));
    p.circle_filled(pt(58.0, 84.0), 5.0 * u, c);
    p.add(Shape::ellipse_filled(pt(0.0, 46.0), vec2(40.0 * u, 48.0 * u), c));
    p.add(Shape::ellipse_filled(pt(-18.0, 5.0), vec2(13.0 * u, 6.0 * u), c));
    p.add(Shape::ellipse_filled(pt(14.0, 5.0), vec2(13.0 * u, 6.0 * u), c));
    p.circle_filled(pt(-6.0, 104.0), 27.0 * u, c);
    p.add(Shape::convex_polygon(vec![pt(-31.0, 116.0), pt(-27.0, 148.0), pt(-8.0, 128.0)], c, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![pt(2.0, 128.0), pt(17.0, 148.0), pt(20.0, 114.0)], c, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    #[test]
    fn date() {
        let (m, d) = super::today();
        assert!((1..=12).contains(&m) && (1..=31).contains(&d));
    }
}
