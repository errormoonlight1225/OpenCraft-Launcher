//! Colours, fonts and egui style for the built-in layouts (and plugin themes).

use crate::core::config;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    OpenCraft,
    Pcl,
    Hmcl,
    Prism,
    Baka,
}

impl Layout {
    pub fn from_id(s: &str) -> Self {
        match s {
            "opencraft" => Layout::OpenCraft,
            "hmcl" => Layout::Hmcl,
            "prism" => Layout::Prism,
            "bakaxl" => Layout::Baka,
            _ => Layout::Pcl,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Layout::OpenCraft => "opencraft",
            Layout::Pcl => "pcl",
            Layout::Hmcl => "hmcl",
            Layout::Prism => "prism",
            Layout::Baka => "bakaxl",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Layout::OpenCraft => "OpenCraft",
            Layout::Pcl => "PCL CE",
            Layout::Hmcl => "HMCL",
            Layout::Prism => "Prism",
            Layout::Baka => "BakaXL",
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            Layout::OpenCraft => "侧边导航、风景封面与最近游玩（默认）",
            Layout::Pcl => "顶部标签栏 + 左侧启动面板，蓝色清爽风格",
            Layout::Hmcl => "Material 风格，左侧导航抽屉 + 彩色标题栏",
            Layout::Prism => "Qt 桌面风格，工具栏 + 实例网格 + 右侧操作栏",
            Layout::Baka => "Metro 磁贴开始屏幕，大标题 + 圆形返回按钮",
        }
    }
    pub const ALL: [Layout; 5] = [Layout::OpenCraft, Layout::Pcl, Layout::Hmcl, Layout::Prism, Layout::Baka];
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub layout: Layout,
    pub dark: bool,
    pub accent: Color32,
    pub accent_text: Color32,
    /// Window background
    pub bg: Color32,
    /// Second background colour (gradients)
    pub bg2: Color32,
    /// Cards / panels
    pub panel: Color32,
    /// Sidebar / secondary panels
    pub side: Color32,
    /// Title bar
    pub title_bg: Color32,
    pub title_fg: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub radius: u8,
    pub danger: Color32,
    pub success: Color32,
    pub warn: Color32,
    pub background_image: Option<String>,
    /// Qt button colour (Prism themes); None = derived.
    pub button: Option<Color32>,
    /// Qt link colour (Prism themes); None = accent.
    pub link: Option<Color32>,
}

pub fn hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn system_dark() -> bool {
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = std::process::Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).output() {
            return String::from_utf8_lossy(&o.stdout).contains("Dark");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(o) = std::process::Command::new("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "/v", "AppsUseLightTheme"])
            .output()
        {
            return String::from_utf8_lossy(&o.stdout).contains("0x0");
        }
    }
    false
}

pub const ACCENTS: [(&str, &str); 10] = [
    ("#1370f3", "PCL 蓝"),
    ("#5c6bc0", "HMCL 靛"),
    ("#3daee9", "Breeze 蓝"),
    ("#1ba1e2", "Metro 蓝"),
    ("#e5508a", "樱花粉"),
    ("#43a047", "草地绿"),
    ("#fb8c00", "落日橙"),
    ("#8e44ad", "紫水晶"),
    ("#e53935", "红石"),
    ("#00897b", "青绿"),
];

impl Theme {
    pub fn current(system_dark: bool) -> Theme {
        let c = config::get();
        let mut layout = Layout::from_id(&c.layout);
        let plugin_theme = crate::plugins::themes().into_iter().find(|t| t.id == c.theme);
        if let Some(pt) = &plugin_theme {
            layout = Layout::from_id(&pt.layout);
        }
        let mut dark = match c.mode.as_str() {
            "dark" => true,
            "auto" => system_dark,
            _ => false,
        };
        if let Some(d) = plugin_theme.as_ref().and_then(|t| t.dark) {
            dark = d;
        }
        let mut t = if layout == Layout::Prism && plugin_theme.is_none() {
            // Prism has its own theme setting (System / Fusion / Dark / Bright / custom).
            super::prism::theme_from(super::prism::palette(&c.prism, system_dark))
        } else {
            Theme::preset(layout, dark)
        };
        if let Some(a) = c.accent.as_deref().and_then(hex) {
            t.set_accent(a);
        }
        if let Some(pt) = plugin_theme {
            if let Some(a) = pt.accent.as_deref().and_then(hex) {
                if c.accent.is_none() {
                    t.set_accent(a);
                }
            }
            if let Some(b) = pt.bg.as_deref().and_then(hex) {
                t.bg = b;
                t.bg2 = mix(b, t.accent, 0.12);
            }
            if let Some(p) = pt.panel.as_deref().and_then(hex) {
                t.panel = p;
            }
            if let Some(x) = pt.text.as_deref().and_then(hex) {
                t.text = x;
            }
            t.background_image = pt.background_image;
        }
        if !c.background.is_empty() {
            t.background_image = Some(c.background.clone());
        }
        t
    }

    fn set_accent(&mut self, a: Color32) {
        self.accent = a;
        match self.layout {
            Layout::Pcl => {
                if !self.dark {
                    self.title_bg = a;
                    self.bg = mix(Color32::WHITE, a, 0.08);
                    self.bg2 = mix(Color32::WHITE, a, 0.18);
                }
            }
            Layout::Hmcl => self.title_bg = a,
            Layout::Baka => self.title_bg = if self.dark { Color32::from_rgb(20, 20, 20) } else { a },
            Layout::OpenCraft | Layout::Prism => {}
        }
    }

    pub fn preset(layout: Layout, dark: bool) -> Theme {
        let rgb = Color32::from_rgb;
        match (layout, dark) {
            (Layout::OpenCraft, _) => {
                let tone = |light, night| hex(if dark { night } else { light }).unwrap();
                Theme {
                    layout, dark, accent: tone("5654d8","a9aaff"),
                    accent_text: tone("ffffff","191930"),
                    bg: tone("f6f7fc","131520"), bg2: tone("eff1fa","191b2b"),
                    side: tone("fcfcff","1d2030"), panel: tone("ffffff","222638"),
                    title_bg: tone("f6f7fc","131520"), title_fg: tone("1b213a","f3f5ff"),
                    text: tone("1c243d","f3f5ff"), weak: tone("636d86","b1b9cf"),
                    border: tone("e2e5ef","34394d"), hover: tone("edeffc","30354c"), radius: 9,
                    danger: tone("c43e56","fb8c98"), success: tone("13845d","70d5af"),
                    warn: tone("ae6714","fdc46b"), background_image: None, button: None, link: None,
                }
            }
            (Layout::Pcl, false) => Theme {
                layout,
                dark,
                accent: rgb(0x16, 0x64, 0xce),
                accent_text: Color32::WHITE,
                bg: rgb(0xf3, 0xf6, 0xfb),
                bg2: rgb(0xe7, 0xef, 0xf9),
                panel: Color32::from_rgba_unmultiplied(255, 255, 255, 235),
                side: Color32::from_rgba_unmultiplied(255, 255, 255, 215),
                title_bg: rgb(0x12, 0x24, 0x40),
                title_fg: Color32::WHITE,
                text: rgb(0x34, 0x3d, 0x4a),
                weak: rgb(0x5e, 0x70, 0x87),
                border: rgb(0xdd, 0xe5, 0xf0),
                hover: rgb(0xe6, 0xef, 0xfc),
                radius: 6,
                danger: rgb(0xe0, 0x4f, 0x4f),
                success: rgb(0x2f, 0xa8, 0x5a),
                warn: rgb(0xe6, 0x9b, 0x1e),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Pcl, true) => Theme {
                layout,
                dark,
                accent: rgb(0x4d, 0x94, 0xff),
                accent_text: Color32::WHITE,
                bg: rgb(0x1c, 0x21, 0x2a),
                bg2: rgb(0x16, 0x1a, 0x22),
                panel: Color32::from_rgba_unmultiplied(40, 46, 57, 240),
                side: Color32::from_rgba_unmultiplied(34, 39, 49, 230),
                title_bg: rgb(0x22, 0x2a, 0x38),
                title_fg: rgb(0xe8, 0xee, 0xf7),
                text: rgb(0xe1, 0xe6, 0xee),
                weak: rgb(0x8b, 0x95, 0xa6),
                border: rgb(0x38, 0x41, 0x50),
                hover: rgb(0x32, 0x3b, 0x4b),
                radius: 6,
                danger: rgb(0xef, 0x6b, 0x6b),
                success: rgb(0x4c, 0xc3, 0x78),
                warn: rgb(0xf0, 0xb2, 0x45),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Hmcl, false) => Theme {
                layout,
                dark,
                accent: rgb(0x5c, 0x6b, 0xc0),
                accent_text: Color32::WHITE,
                bg: rgb(0xec, 0xef, 0xf5),
                bg2: rgb(0xdf, 0xe4, 0xf1),
                panel: Color32::WHITE,
                side: Color32::from_rgba_unmultiplied(255, 255, 255, 225),
                title_bg: rgb(0x5c, 0x6b, 0xc0),
                title_fg: Color32::WHITE,
                text: rgb(0x21, 0x21, 0x21),
                weak: rgb(0x75, 0x75, 0x75),
                border: rgb(0xe0, 0xe0, 0xe0),
                hover: rgb(0xee, 0xf0, 0xfa),
                radius: 4,
                danger: rgb(0xe5, 0x39, 0x35),
                success: rgb(0x43, 0xa0, 0x47),
                warn: rgb(0xfb, 0x8c, 0x00),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Hmcl, true) => Theme {
                layout,
                dark,
                accent: rgb(0x7f, 0x8c, 0xd8),
                accent_text: Color32::WHITE,
                bg: rgb(0x20, 0x21, 0x25),
                bg2: rgb(0x1a, 0x1b, 0x1f),
                panel: rgb(0x2c, 0x2d, 0x33),
                side: Color32::from_rgba_unmultiplied(38, 39, 45, 235),
                title_bg: rgb(0x3a, 0x42, 0x7a),
                title_fg: Color32::WHITE,
                text: rgb(0xe8, 0xe8, 0xea),
                weak: rgb(0x9e, 0x9e, 0xa6),
                border: rgb(0x3c, 0x3d, 0x45),
                hover: rgb(0x36, 0x38, 0x46),
                radius: 4,
                danger: rgb(0xef, 0x53, 0x50),
                success: rgb(0x66, 0xbb, 0x6a),
                warn: rgb(0xff, 0xa7, 0x26),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Prism, true) => Theme {
                layout,
                dark,
                accent: rgb(0x3d, 0xae, 0xe9),
                accent_text: Color32::WHITE,
                bg: rgb(0x31, 0x36, 0x3b),
                bg2: rgb(0x31, 0x36, 0x3b),
                panel: rgb(0x23, 0x26, 0x29),
                side: rgb(0x2a, 0x2e, 0x32),
                title_bg: rgb(0x2a, 0x2e, 0x32),
                title_fg: rgb(0xef, 0xf0, 0xf1),
                text: rgb(0xef, 0xf0, 0xf1),
                weak: rgb(0xa1, 0xa9, 0xb1),
                border: rgb(0x4d, 0x53, 0x5a),
                hover: rgb(0x3b, 0x41, 0x47),
                radius: 3,
                danger: rgb(0xda, 0x44, 0x53),
                success: rgb(0x27, 0xae, 0x60),
                warn: rgb(0xf6, 0x74, 0x00),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Prism, false) => Theme {
                layout,
                dark,
                accent: rgb(0x3d, 0xae, 0xe9),
                accent_text: Color32::WHITE,
                bg: rgb(0xef, 0xf0, 0xf1),
                bg2: rgb(0xef, 0xf0, 0xf1),
                panel: rgb(0xfc, 0xfc, 0xfc),
                side: rgb(0xe3, 0xe5, 0xe7),
                title_bg: rgb(0xde, 0xe0, 0xe2),
                title_fg: rgb(0x23, 0x26, 0x29),
                text: rgb(0x23, 0x26, 0x29),
                weak: rgb(0x70, 0x7d, 0x8a),
                border: rgb(0xbc, 0xc0, 0xc4),
                hover: rgb(0xd6, 0xec, 0xf8),
                radius: 3,
                danger: rgb(0xda, 0x44, 0x53),
                success: rgb(0x27, 0xae, 0x60),
                warn: rgb(0xf6, 0x74, 0x00),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Baka, true) => Theme {
                layout,
                dark,
                accent: rgb(0x1b, 0xa1, 0xe2),
                accent_text: Color32::WHITE,
                bg: rgb(0x10, 0x18, 0x24),
                bg2: rgb(0x1b, 0x2b, 0x45),
                panel: Color32::from_rgba_unmultiplied(20, 24, 30, 215),
                side: Color32::from_rgba_unmultiplied(0, 0, 0, 120),
                title_bg: rgb(0x14, 0x14, 0x14),
                title_fg: Color32::WHITE,
                text: Color32::WHITE,
                weak: rgb(0xa8, 0xb4, 0xc4),
                border: rgb(0x3a, 0x45, 0x55),
                hover: Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                radius: 0,
                danger: rgb(0xe5, 0x14, 0x00),
                success: rgb(0x60, 0xa9, 0x17),
                warn: rgb(0xf0, 0xa3, 0x0a),
                background_image: None,
                button: None,
                link: None,
            },
            (Layout::Baka, false) => Theme {
                layout,
                dark,
                accent: rgb(0x1b, 0xa1, 0xe2),
                accent_text: Color32::WHITE,
                bg: rgb(0xc8, 0xe4, 0xf6),
                bg2: rgb(0x8e, 0xc6, 0xec),
                panel: Color32::from_rgba_unmultiplied(255, 255, 255, 225),
                side: Color32::from_rgba_unmultiplied(255, 255, 255, 140),
                title_bg: rgb(0x1b, 0xa1, 0xe2),
                title_fg: Color32::WHITE,
                text: rgb(0x1d, 0x1d, 0x1d),
                weak: rgb(0x55, 0x60, 0x6e),
                border: rgb(0xc2, 0xcc, 0xd6),
                hover: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                radius: 0,
                danger: rgb(0xe5, 0x14, 0x00),
                success: rgb(0x60, 0xa9, 0x17),
                warn: rgb(0xf0, 0xa3, 0x0a),
                background_image: None,
                button: None,
                link: None,
            },
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        let r = CornerRadius::same(self.radius);
        v.override_text_color = Some(self.text);
        v.panel_fill = self.bg;
        v.window_fill = if self.dark { mix(self.panel, Color32::BLACK, 0.05).to_opaque() } else { Color32::WHITE };
        v.window_stroke = Stroke::new(1.0, self.border);
        v.window_corner_radius = CornerRadius::same(self.radius.max(4) + 2);
        v.menu_corner_radius = r;
        v.extreme_bg_color = if self.dark { mix(self.bg, Color32::BLACK, 0.25) } else { Color32::WHITE };
        v.faint_bg_color = mix(self.panel, self.accent, 0.04);
        v.selection.bg_fill = if self.layout == Layout::OpenCraft { mix(self.panel, self.accent, 0.21) } else { self.accent };
        v.slider_trailing_fill = true;
        v.selection.stroke = Stroke::new(1.0, if self.layout == Layout::OpenCraft { self.text } else { self.accent_text });
        v.hyperlink_color = self.link.unwrap_or(self.accent);
        v.window_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if self.dark { 120 } else { 40 }) };
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(if self.dark { 100 } else { 30 }) };
        let input_bg = match self.layout {
            Layout::Prism => self.panel,
            Layout::Baka => if self.dark { Color32::from_rgba_unmultiplied(255, 255, 255, 18) } else { Color32::WHITE },
            _ => if self.dark { mix(self.panel, Color32::WHITE, 0.04) } else { mix(Color32::WHITE, self.accent, 0.035) },
        };
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = input_bg;
        w.inactive.weak_bg_fill = match self.layout {
            Layout::Prism => self.button.unwrap_or(if self.dark { Color32::from_rgb(0x3b, 0x40, 0x45) } else { Color32::from_rgb(0xf6, 0xf7, 0xf7) }),
            _ => mix(if self.dark { self.panel } else { Color32::WHITE }, self.accent, if self.dark { 0.10 } else { 0.08 }),
        };
        w.inactive.bg_stroke = match self.layout {
            Layout::Prism | Layout::Baka => Stroke::new(1.0, self.border),
            _ => Stroke::new(1.0, mix(self.border, self.accent, 0.15)),
        };
        w.inactive.fg_stroke = Stroke::new(1.0, self.text);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = mix(input_bg, self.accent, 0.08);
        w.hovered.weak_bg_fill = mix(w.inactive.weak_bg_fill, self.accent, 0.18);
        w.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.fg_stroke = Stroke::new(1.0, self.text);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = mix(input_bg, self.accent, 0.18);
        w.active.weak_bg_fill = mix(w.inactive.weak_bg_fill, self.accent, 0.32);
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.fg_stroke = Stroke::new(1.0, self.text);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open = w.active;
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.button_padding = egui::vec2(12.0, 5.0);
            s.spacing.interact_size.y = 28.0;
            s.spacing.combo_height = 300.0;
            s.spacing.scroll.floating = true;
            s.spacing.scroll.bar_width = 8.0;
            s.interaction.selectable_labels = false;
            use egui::{FontId, TextStyle};
            let base = if self.layout == Layout::Prism { 13.5 } else { 14.0 };
            s.text_styles = [
                (TextStyle::Heading, FontId::new(if self.layout == Layout::Baka { 30.0 } else { 19.0 }, FontFamily::Proportional)),
                (TextStyle::Body, FontId::new(base, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(base, FontFamily::Proportional)),
                (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
            ]
            .into();
        });
    }
}

/// Load fonts: egui defaults + a system CJK font + Phosphor icons.
pub fn install_fonts(ctx: &egui::Context, icons: egui_phosphor::Variant) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, icons);
    let candidates: &[(&str, u32)] = if cfg!(windows) {
        &[(r"C:\Windows\Fonts\msyh.ttc", 0), (r"C:\Windows\Fonts\msyh.ttf", 0), (r"C:\Windows\Fonts\simhei.ttf", 0), (r"C:\Windows\Fonts\simsun.ttc", 0)]
    } else if cfg!(target_os = "macos") {
        &[
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Light.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
            ("/Library/Fonts/Arial Unicode.ttf", 0),
        ]
    } else {
        &[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf", 0),
            ("/usr/share/fonts/noto-cjk/NotoSansCJKsc-Regular.otf", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
            ("/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
            ("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf", 0),
            ("/usr/share/fonts/adobe-source-han-sans/SourceHanSansCN-Regular.otf", 0),
        ]
    };
    let mut found = candidates.iter().find(|(p, _)| std::path::Path::new(p).exists()).map(|(p, i)| (p.to_string(), *i));
    if found.is_none() && cfg!(target_os = "linux") {
        // fc-match as a last resort
        if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{file}", ":lang=zh-cn"]).output() {
            let p = String::from_utf8_lossy(&o.stdout).to_string();
            if !p.is_empty() && std::path::Path::new(&p).exists() {
                found = Some((p, 0));
            }
        }
    }
    if let Some((path, index)) = found {
        if let Ok(bytes) = std::fs::read(&path) {
            let mut fd = FontData::from_owned(bytes);
            fd.index = index;
            fonts.font_data.insert("cjk".into(), Arc::new(fd));
            // CJK after the default Latin font but before emoji fallbacks.
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                let list = fonts.families.entry(fam).or_default();
                let pos = 1.min(list.len());
                list.insert(pos, "cjk".into());
            }
        }
    }
    ctx.set_fonts(fonts);
}
