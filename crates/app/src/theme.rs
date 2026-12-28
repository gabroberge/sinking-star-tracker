//! The viewer's colours and the egui visuals built from them.

use egui::{Color32, CornerRadius, Stroke, Visuals};

pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xe3, 0xcd);
pub const HI: Color32 = Color32::from_rgb(0xf5, 0xd8, 0x4a);
pub const MUTED: Color32 = Color32::from_rgb(0xb2, 0xaa, 0x94);
pub const TITLE: Color32 = Color32::from_rgb(0xf1, 0xe6, 0xc4);
pub const BG: Color32 = Color32::from_rgb(0x0a, 0x22, 0x34);
pub const PANEL: Color32 = Color32::from_rgb(0x04, 0x0c, 0x12);
pub const PANEL2: Color32 = Color32::from_rgba_premultiplied(0x12, 0x18, 0x1a, 0x12);
pub const HOVER: Color32 = Color32::from_rgb(0x1c, 0x2a, 0x36);
pub const LINE: Color32 = Color32::from_rgb(0x6a, 0x55, 0x1f);
pub const FRAME: Color32 = Color32::from_rgb(0x9f, 0x7e, 0x26);
pub const FRAME_HI: Color32 = Color32::from_rgb(0xf2, 0xd1, 0x6b);
pub const GOLD: Color32 = HI;
pub const GOOD: Color32 = Color32::from_rgb(0x96, 0xdc, 0x7e);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0xb0, 0x7a);
pub const ENTERED: Color32 = Color32::from_rgb(0x8f, 0xd6, 0xf0);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x94, 0x78);
pub const SEL_BG: Color32 = Color32::from_rgb(0x2a, 0x29, 0x18);
pub const WATER: Color32 = Color32::from_rgb(0x0f, 0x4f, 0x74);
pub const INK: Color32 = Color32::from_rgb(0x0b, 0x12, 0x18);
pub const FOG: Color32 = Color32::from_rgb(0xef, 0xe4, 0xc8);
pub const LOCKED: Color32 = Color32::from_rgb(0x98, 0xa2, 0xae);
pub const OPEN: Color32 = Color32::from_rgb(0xef, 0xe6, 0xcf);
pub const DISC: Color32 = Color32::from_rgba_premultiplied(0x0a, 0x10, 0x15, 0xdb);
pub const RIM_LEVEL: Color32 = Color32::from_rgb(0xc4, 0xcc, 0xd6);
pub const RIM_CAGE: Color32 = Color32::from_rgb(0x8f, 0xe3, 0xff);
pub const RIM_GATE: Color32 = Color32::from_rgb(0x6d, 0x9b, 0xff);
pub const RIM_SIGN: Color32 = Color32::from_rgb(0xe8, 0xe2, 0xd0);
pub const RIM_TELEPORTER: Color32 = Color32::from_rgb(0xff, 0x7b, 0xd5);
pub const RIM_TOWER_PAD: Color32 = Color32::from_rgb(0xff, 0x9f, 0x43);
pub const RIM_WARP_PAD: Color32 = Color32::from_rgb(0xff, 0xb8, 0xe8);
pub const RIM_GOLD_ROOM: Color32 = Color32::from_rgb(0xb7, 0x94, 0xff);
pub const RIM_LOG: Color32 = Color32::from_rgb(0xff, 0x6b, 0x7f);
pub const RIM_SCROLL: Color32 = Color32::from_rgb(0xc8, 0xe8, 0x6a);
pub const RIM_PLINTH: Color32 = Color32::from_rgb(0x4f, 0xe3, 0xb5);
pub const RIM_PIN: Color32 = Color32::from_rgb(0xff, 0xe1, 0x4d);
pub const RIM_DONE: Color32 = Color32::from_rgb(0x7d, 0x87, 0x94);
pub const RIM_READY: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);
pub const REACH: Color32 = Color32::from_rgb(0x5f, 0xd4, 0x9c);
pub const REACH_EDGE: Color32 = Color32::from_rgb(0x7f, 0xe0, 0xb0);
pub const UNLOCK_LINE: Color32 = Color32::from_rgb(0x7f, 0xd6, 0xff);

/// The role colours: required, one of several, optional.
pub const ROLE_REQ: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x5d);
pub const ROLE_ONE: Color32 = Color32::from_rgb(0xc6, 0xd8, 0x6a);
pub const ROLE_OPTIONAL: Color32 = Color32::from_rgb(0xb3, 0x9d, 0xdb);

/// The glow colours of the pads of the levels that can be entered.
pub const GLOW_GREEN: Color32 = Color32::from_rgb(0x7f, 0xe0, 0x7a);
pub const GLOW_ORANGE: Color32 = Color32::from_rgb(0xf5, 0xa0, 0x4a);
pub const GLOW_YELLOW: Color32 = Color32::from_rgb(0xf5, 0xd8, 0x4a);
pub const GLOW_BLUE: Color32 = Color32::from_rgb(0x6f, 0xb8, 0xff);
pub const GLOW_PURPLE: Color32 = Color32::from_rgb(0xc0, 0x8a, 0xff);

pub fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// A colour mixed towards grey, for a used mark.
pub fn greyed(color: Color32) -> Color32 {
    let [r, g, b, a] = color.to_array();
    let lum = (0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32) as u8;
    Color32::from_rgba_premultiplied(lum, lum, lum, a)
}

/// The font family of the map's area labels: the system's bold face where one is found.
pub const LABEL_FAMILY: &str = "label";

/// The system's interface font and its bold face where found (Segoe UI on Windows, DejaVu Sans on
/// Linux) ahead of egui's bundled fonts, which stay as fallbacks; the label family is the bold face.
pub fn fonts() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    let windows_fonts = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".to_string());
    let faces: [(&str, Vec<String>); 2] = [
        (
            "ui",
            vec![
                format!("{windows_fonts}\\segoeui.ttf"),
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
                "/usr/share/fonts/dejavu/DejaVuSans.ttf".to_string(),
                "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
            ],
        ),
        (
            "ui-bold",
            vec![
                format!("{windows_fonts}\\segoeuib.ttf"),
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string(),
                "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf".to_string(),
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf".to_string(),
            ],
        ),
    ];
    for (name, paths) in faces {
        if let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
            defs.font_data.insert(name.to_string(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        }
    }
    if defs.font_data.contains_key("ui") {
        defs.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "ui".to_string());
    }
    let bold = ["ui-bold", "ui"].into_iter().find(|name| defs.font_data.contains_key(*name));
    let mut label_family: Vec<String> = bold.map(str::to_string).into_iter().collect();
    label_family.extend(defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
    defs.families.insert(egui::FontFamily::Name(LABEL_FAMILY.into()), label_family);
    defs
}

pub fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x02, 0x08, 0x0c);
    v.faint_bg_color = PANEL2;
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.weak_bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x16, 0x23, 0x3b);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x16, 0x23, 0x3b);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x4a, 0x3e, 0x1e));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x2a, 0x35, 0x50);
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, FRAME);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TITLE);
    v.widgets.active.bg_fill = Color32::from_rgb(0x3a, 0x32, 0x12);
    v.widgets.active.weak_bg_fill = SEL_BG;
    v.widgets.active.bg_stroke = Stroke::new(1.0, FRAME_HI);
    v.widgets.active.fg_stroke = Stroke::new(1.0, HI);
    v.widgets.open.bg_fill = SEL_BG;
    v.widgets.open.weak_bg_fill = SEL_BG;
    v.widgets.open.bg_stroke = Stroke::new(1.0, FRAME);
    v.widgets.open.fg_stroke = Stroke::new(1.0, HI);
    v.selection.bg_fill = SEL_BG;
    v.selection.stroke = Stroke::new(1.0, HI);
    v.hyperlink_color = FRAME_HI;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = CornerRadius::same(4);
    }
    v
}
