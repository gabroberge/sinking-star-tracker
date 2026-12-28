//! The icons of the map's marks, the lists and the sidebar: images drawn from the game's own models and textures on
//! the player's installation (`sinking_star_tracker_core::render::icons`), with a vector drawing of each until the images are
//! ready or where no model could be drawn. Nothing is redistributed.

use std::collections::HashMap;
use std::sync::RwLock;

use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2};
use sinking_star_tracker_core::data::{Area, GlowGroup};
use sinking_star_tracker_core::model::goal_roles::Role;
use sinking_star_tracker_core::render::MapImage;

/// The icon images once drawn, by icon name (`ice-cage`, `held-rock`, `area-soko`, …).
static IMAGES: RwLock<Option<HashMap<String, TextureHandle>>> = RwLock::new(None);

/// Keeps the drawn icons for every later `draw_icon`.
pub fn install(ctx: &egui::Context, icons: Vec<(String, MapImage)>) {
    let options = TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: Some(egui::TextureFilter::Linear) };
    let mut images = HashMap::with_capacity(icons.len());
    for (name, image) in icons {
        let color = egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.rgba);
        images.insert(name.clone(), ctx.load_texture(format!("icon-{name}"), color, options));
    }
    *IMAGES.write().unwrap_or_else(|e| e.into_inner()) = Some(images);
}

/// The image name of an icon; None for the marks that are only drawn as vectors.
pub fn image_name(icon: &Icon) -> Option<String> {
    Some(match icon {
        Icon::IceCage => "ice-cage".to_string(),
        Icon::IceGate => "ice-gate".to_string(),
        Icon::Sign => "sign".to_string(),
        Icon::Teleporter => "teleporter".to_string(),
        Icon::Pad => "pad".to_string(),
        Icon::GoldRoom => "gold-room".to_string(),
        Icon::VoiceLog => "voice-log".to_string(),
        Icon::MapScroll => "map-scroll".to_string(),
        Icon::AreaPin => "area-pin".to_string(),
        Icon::Treasure => "treasure".to_string(),
        Icon::TreasureTaken => "treasure-taken".to_string(),
        Icon::Hero => "hero".to_string(),
        Icon::Level { tower, state } => {
            let state = match state {
                PadState::Locked => "locked".to_string(),
                PadState::Solved => "solved".to_string(),
                PadState::Available(glow) => format!("available-{}", format!("{glow:?}").to_lowercase()),
            };
            format!("level-{}{state}", if *tower { "tower-" } else { "" })
        }
        Icon::Emblem(letters) => format!("area-{}", emblem_name(letters)?),
        Icon::TowerBadge { letters, gold } => {
            if letters.is_empty() {
                return None;
            }
            format!("tower-{}{}", letters.to_lowercase(), if *gold { "-gold" } else { "" })
        }
        Icon::Named(name) => name.clone(),
        Icon::RoleBadge(_) | Icon::Fog | Icon::Reach | Icon::Check => return None,
    })
}

/// The emblem image of an area's letters, in the game's fixed order of the pairs.
fn emblem_name(letters: &str) -> Option<&'static str> {
    let has = |c: char| letters.contains(c);
    Some(match (has('H'), has('M'), has('S'), has('P')) {
        (true, false, false, false) => "soko",
        (false, true, false, false) => "mirror",
        (false, false, true, false) => "skipping",
        (false, false, false, true) => "prom",
        (true, true, false, false) => "soko-mirror",
        (true, false, true, false) => "soko-skipping",
        (true, false, false, true) => "soko-prom",
        (false, true, true, false) => "skipping-mirror",
        (false, true, false, true) => "prom-mirror",
        (false, false, true, true) => "skipping-prom",
        _ => return None,
    })
}

/// Paints the icon's image centred at `c` in a box of half-side `r`; false when it is not drawn yet.
fn draw_image(painter: &Painter, name: &str, c: Pos2, r: f32, alpha: f32, grey: bool) -> bool {
    let guard = IMAGES.read().unwrap_or_else(|e| e.into_inner());
    let Some(texture) = guard.as_ref().and_then(|images| images.get(name)) else { return false };
    let level = if grey { 150 } else { 255 };
    let tint = Color32::from_rgba_unmultiplied(level, level, level, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.3));
    painter.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    true
}

use crate::theme;

/// The state a level's entry pad shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadState {
    Locked,
    Available(GlowGroup),
    Solved,
}

/// A drawable icon.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Icon {
    IceCage,
    IceGate,
    Sign,
    Teleporter,
    Pad,
    GoldRoom,
    VoiceLog,
    MapScroll,
    AreaPin,
    Treasure,
    TreasureTaken,
    Hero,
    Level { tower: bool, state: PadState },
    /// An area's emblem: the worlds' letters, empty for an area with no emblem.
    Emblem(String),
    /// A tower's badge: its worlds' letters, gold once its dropdowns are solved; empty letters for three or more worlds.
    TowerBadge { letters: String, gold: bool },
    RoleBadge(Role),
    Fog,
    Reach,
    Check,
    /// An object of the world by its image name (`held-rock`, `held-light-open-east`, …).
    Named(String),
}

pub fn glow_color(glow: GlowGroup) -> Color32 {
    match glow {
        GlowGroup::Green => theme::GLOW_GREEN,
        GlowGroup::Orange => theme::GLOW_ORANGE,
        GlowGroup::Yellow => theme::GLOW_YELLOW,
        GlowGroup::Blue => theme::GLOW_BLUE,
        GlowGroup::Purple => theme::GLOW_PURPLE,
    }
}

pub fn role_color(role: Role) -> Color32 {
    match role {
        Role::Req => theme::ROLE_REQ,
        Role::One => theme::ROLE_ONE,
        Role::Optional => theme::ROLE_OPTIONAL,
    }
}

pub fn role_label(role: Role) -> &'static str {
    match role {
        Role::Req => "Required",
        Role::One => "One of several",
        Role::Optional => "Optional",
    }
}

/// The letters of a tower's badge by its worlds' bits (Heroes 1, Mirror Isles 2, Skipping Stones 4, Beamcasters 8);
/// empty for three or more worlds.
pub fn tower_letters(bits: u32) -> String {
    match bits & 15 {
        1 => "h",
        2 => "m",
        4 => "s",
        8 => "p",
        3 => "hm",
        5 => "hs",
        9 => "hp",
        6 => "ms",
        10 => "mp",
        12 => "sp",
        _ => "",
    }
    .to_uppercase()
}

/// The letters of an area's emblem from its texture name (`OverworldIcon_Soko_Prom` → "SP").
pub fn area_letters(area: &Area) -> String {
    let name = area.image.strip_prefix("OverworldIcon_").unwrap_or(&area.image);
    name.split('_')
        .filter_map(|part| match part.to_lowercase().as_str() {
            "soko" => Some('H'),
            "mirror" => Some('M'),
            "skipping" => Some('S'),
            "prom" => Some('P'),
            _ => None,
        })
        .collect()
}

pub fn area_emblem(area: &Area) -> Icon {
    Icon::Emblem(area_letters(area))
}

/// The gold badge of a pair's gold achievement (`GOLD_HM`); None for any other name.
pub fn gold_badge(achievement: &str) -> Option<Icon> {
    let letters = achievement.strip_prefix("GOLD_")?;
    if letters.len() != 2 || !letters.chars().all(|c| "HMSP".contains(c)) {
        return None;
    }
    Some(Icon::TowerBadge { letters: letters.to_string(), gold: true })
}

fn letters_color(letters: &str) -> Color32 {
    match letters.chars().next() {
        Some('H') => Color32::from_rgb(0xe8, 0x96, 0x3a),
        Some('M') => Color32::from_rgb(0x8f, 0xd6, 0xf0),
        Some('S') => Color32::from_rgb(0x96, 0xdc, 0x7e),
        Some('P') => Color32::from_rgb(0xc0, 0x8a, 0xff),
        _ => theme::MUTED,
    }
}

fn poly(points: Vec<Pos2>, fill: Color32, stroke: Stroke) -> Shape {
    Shape::Path(PathShape { points, closed: true, fill, stroke: PathStroke::from(stroke) })
}

fn open_path(points: Vec<Pos2>, stroke: Stroke) -> Shape {
    Shape::Path(PathShape { points, closed: false, fill: Color32::TRANSPARENT, stroke: PathStroke::from(stroke) })
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = from + (to - from) * i as f32 / steps as f32;
            pos2(center.x + radius * t.cos(), center.y + radius * t.sin())
        })
        .collect()
}

/// Draws an icon's image only, centred at `c` with the given radius; false when the image is not drawn yet.
pub fn draw_icon_image(painter: &Painter, icon: &Icon, c: Pos2, r: f32, alpha: f32, grey: bool) -> bool {
    image_name(icon).is_some_and(|name| draw_image(painter, &name, c, r, alpha, grey))
}

/// Draws an icon centred at `c` with the given radius (half its box). `alpha` dims it; `grey` draws it used.
pub fn draw_icon(painter: &Painter, icon: &Icon, c: Pos2, r: f32, alpha: f32, grey: bool) {
    if let Some(name) = image_name(icon) {
        if draw_image(painter, &name, c, r, alpha, grey) {
            return;
        }
    }
    let tint = |color: Color32| {
        let color = if grey { theme::greyed(color) } else { color };
        theme::with_alpha(color, alpha)
    };
    let ink = tint(theme::INK);
    let thin = (r * 0.16).max(0.8);
    let outline = Stroke::new(thin, ink);
    match icon {
        Icon::IceCage => {
            let color = tint(theme::RIM_CAGE);
            let rect = Rect::from_center_size(c, vec2(r * 1.5, r * 1.6));
            painter.rect(rect, (r * 0.3) as u8, tint(Color32::from_rgb(0x1a, 0x3a, 0x4a)), Stroke::new(thin, color), StrokeKind::Middle);
            for i in -1..=1 {
                let x = c.x + i as f32 * r * 0.45;
                painter.line_segment([pos2(x, rect.top() + thin), pos2(x, rect.bottom() - thin)], Stroke::new(thin, color));
            }
        }
        Icon::IceGate => {
            let color = tint(theme::RIM_GATE);
            let w = r * 0.75;
            let mut pts = vec![pos2(c.x - w, c.y + r * 0.85), pos2(c.x - w, c.y - r * 0.1)];
            pts.extend(arc(pos2(c.x, c.y - r * 0.1), w, std::f32::consts::PI, std::f32::consts::TAU, 10));
            pts.push(pos2(c.x + w, c.y + r * 0.85));
            painter.add(poly(pts, tint(Color32::from_rgb(0x14, 0x24, 0x4a)), Stroke::new(thin, color)));
            painter.line_segment([pos2(c.x, c.y - r * 0.5), pos2(c.x, c.y + r * 0.8)], Stroke::new(thin, color));
        }
        Icon::Sign => {
            let wood = tint(Color32::from_rgb(0xa8, 0x7a, 0x3c));
            painter.line_segment([pos2(c.x, c.y - r * 0.1), pos2(c.x, c.y + r * 0.9)], Stroke::new(thin * 1.4, wood));
            let board = Rect::from_center_size(pos2(c.x, c.y - r * 0.35), vec2(r * 1.6, r * 0.9));
            painter.rect(board, 1.0, tint(theme::RIM_SIGN), outline, StrokeKind::Middle);
            painter.line_segment([pos2(board.left() + r * 0.3, c.y - r * 0.35), pos2(board.right() - r * 0.3, c.y - r * 0.35)], Stroke::new(thin * 0.8, ink));
        }
        Icon::Teleporter => {
            let color = tint(theme::RIM_TELEPORTER);
            painter.circle_stroke(c, r * 0.85, Stroke::new(thin, color));
            painter.circle_stroke(c, r * 0.5, Stroke::new(thin, color));
            painter.circle_filled(c, r * 0.2, color);
        }
        Icon::Pad => {
            let color = tint(theme::RIM_WARP_PAD);
            let pts = vec![pos2(c.x, c.y - r * 0.8), pos2(c.x + r * 0.8, c.y), pos2(c.x, c.y + r * 0.8), pos2(c.x - r * 0.8, c.y)];
            painter.add(poly(pts, tint(Color32::from_rgb(0x4a, 0x24, 0x40)), Stroke::new(thin, color)));
            painter.circle_filled(c, r * 0.2, color);
        }
        Icon::GoldRoom => {
            let color = tint(theme::RIM_GOLD_ROOM);
            let pts = vec![pos2(c.x, c.y - r * 0.9), pos2(c.x + r * 0.9, c.y), pos2(c.x, c.y + r * 0.9), pos2(c.x - r * 0.9, c.y)];
            painter.add(poly(pts, tint(Color32::from_rgb(0x2c, 0x1e, 0x4a)), Stroke::new(thin, color)));
            painter.circle_stroke(c, r * 0.35, Stroke::new(thin, tint(theme::GOLD)));
        }
        Icon::VoiceLog => {
            let color = tint(theme::RIM_LOG);
            painter.circle_filled(pos2(c.x - r * 0.35, c.y), r * 0.25, color);
            for (i, radius) in [0.5f32, 0.8].iter().enumerate() {
                let _ = i;
                painter.add(open_path(arc(pos2(c.x - r * 0.35, c.y), r * radius, -0.9, 0.9, 8), Stroke::new(thin, color)));
            }
        }
        Icon::MapScroll => {
            let color = tint(theme::RIM_SCROLL);
            let rect = Rect::from_center_size(c, vec2(r * 1.4, r * 1.1));
            painter.rect(rect, 1.0, tint(Color32::from_rgb(0x3a, 0x40, 0x1a)), Stroke::new(thin, color), StrokeKind::Middle);
            painter.add(open_path(vec![pos2(rect.left() + r * 0.3, rect.bottom() - r * 0.3), pos2(c.x, c.y - r * 0.2), pos2(rect.right() - r * 0.3, rect.top() + r * 0.3)], Stroke::new(thin, color)));
        }
        Icon::AreaPin => {
            let color = tint(theme::RIM_PIN);
            painter.add(poly(vec![pos2(c.x - r * 0.45, c.y), pos2(c.x + r * 0.45, c.y), pos2(c.x, c.y + r * 0.9)], color, outline));
            painter.circle(pos2(c.x, c.y - r * 0.25), r * 0.5, color, outline);
            painter.circle_filled(pos2(c.x, c.y - r * 0.25), r * 0.18, ink);
        }
        Icon::Treasure | Icon::TreasureTaken => {
            let taken = matches!(icon, Icon::TreasureTaken);
            let color = tint(if taken { theme::RIM_DONE } else { theme::RIM_PLINTH });
            let body = Rect::from_min_max(pos2(c.x - r * 0.75, c.y - r * 0.1), pos2(c.x + r * 0.75, c.y + r * 0.75));
            painter.rect(body, 1.0, tint(Color32::from_rgb(0x1a, 0x3a, 0x34)), Stroke::new(thin, color), StrokeKind::Middle);
            let lid = if taken {
                Rect::from_min_max(pos2(c.x - r * 0.75, c.y - r * 0.8), pos2(c.x + r * 0.75, c.y - r * 0.45))
            } else {
                Rect::from_min_max(pos2(c.x - r * 0.75, c.y - r * 0.5), pos2(c.x + r * 0.75, c.y - r * 0.1))
            };
            painter.rect(lid, 1.0, tint(Color32::from_rgb(0x1a, 0x3a, 0x34)), Stroke::new(thin, color), StrokeKind::Middle);
            if !taken {
                painter.circle_filled(pos2(c.x, c.y + r * 0.1), r * 0.15, tint(theme::GOLD));
            }
        }
        Icon::Hero => {
            let white = tint(Color32::from_rgb(0xff, 0xf8, 0xe8));
            painter.circle(pos2(c.x, c.y - r * 0.45), r * 0.32, white, outline);
            let body = vec![pos2(c.x - r * 0.55, c.y + r * 0.85), pos2(c.x - r * 0.4, c.y - r * 0.05), pos2(c.x + r * 0.4, c.y - r * 0.05), pos2(c.x + r * 0.55, c.y + r * 0.85)];
            painter.add(poly(body, tint(Color32::from_rgb(0x3a, 0x8a, 0xc8)), outline));
        }
        Icon::Level { tower, state } => {
            let (fill, rim) = match state {
                PadState::Locked => (tint(Color32::from_rgb(0x2a, 0x30, 0x38)), tint(theme::LOCKED)),
                PadState::Available(glow) => (tint(glow_color(*glow)), ink),
                PadState::Solved => (tint(Color32::from_rgb(0x3a, 0x3c, 0x40)), tint(theme::RIM_DONE)),
            };
            let pad = Rect::from_center_size(pos2(c.x, c.y + r * 0.15), vec2(r * 1.5, r * 1.1));
            painter.rect(pad, (r * 0.35) as u8, fill, Stroke::new(thin, rim), StrokeKind::Middle);
            if *tower {
                let tri = vec![pos2(c.x - r * 0.45, c.y - r * 0.2), pos2(c.x, c.y - r * 0.95), pos2(c.x + r * 0.45, c.y - r * 0.2)];
                painter.add(poly(tri, tint(theme::OPEN), outline));
            }
            match state {
                PadState::Locked => {
                    painter.line_segment([pos2(c.x - r * 0.3, c.y + r * 0.15), pos2(c.x + r * 0.3, c.y + r * 0.15)], Stroke::new(thin, tint(theme::LOCKED)));
                }
                PadState::Solved => {
                    painter.add(open_path(vec![pos2(c.x - r * 0.4, c.y + r * 0.15), pos2(c.x - r * 0.1, c.y + r * 0.45), pos2(c.x + r * 0.45, c.y - r * 0.2)], Stroke::new(thin * 1.2, tint(theme::GOOD))));
                }
                PadState::Available(_) => {
                    painter.circle_filled(pos2(c.x, c.y + r * 0.15), r * 0.2, ink);
                }
            }
        }
        Icon::Emblem(letters) => {
            if letters.is_empty() {
                return;
            }
            let color = tint(letters_color(letters));
            painter.circle(c, r * 0.9, tint(Color32::from_rgb(0x16, 0x23, 0x3b)), Stroke::new(thin, color));
            painter.text(c, Align2::CENTER_CENTER, letters, FontId::proportional((r * if letters.len() > 1 { 0.85 } else { 1.2 }).max(6.0)), color);
        }
        Icon::TowerBadge { letters, gold } => {
            if letters.is_empty() {
                return;
            }
            let (fill, color) = if *gold { (tint(theme::GOLD), ink) } else { (tint(Color32::from_rgb(0x16, 0x23, 0x3b)), tint(letters_color(letters))) };
            let pts = vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)];
            painter.add(poly(pts, fill, Stroke::new(thin, if *gold { ink } else { color })));
            painter.text(c, Align2::CENTER_CENTER, letters, FontId::proportional((r * if letters.len() > 1 { 0.75 } else { 1.1 }).max(6.0)), color);
        }
        Icon::RoleBadge(role) => {
            let color = tint(role_color(*role));
            let shape = match role {
                Role::Req => poly(vec![pos2(c.x, c.y - r * 1.0), pos2(c.x + r * 0.95, c.y + r * 0.7), pos2(c.x - r * 0.95, c.y + r * 0.7)], color, outline),
                Role::One => Shape::rect_stroke(Rect::from_center_size(c, vec2(r * 1.6, r * 1.6)), 0.0, outline, StrokeKind::Middle),
                Role::Optional => Shape::circle_stroke(c, r * 0.85, outline),
            };
            if matches!(role, Role::One) {
                painter.rect_filled(Rect::from_center_size(c, vec2(r * 1.6, r * 1.6)), 0.0, color);
            } else if matches!(role, Role::Optional) {
                painter.circle_filled(c, r * 0.85, color);
            }
            painter.add(shape);
        }
        Icon::Fog => {
            let color = tint(Color32::from_rgb(0xc9, 0xd3, 0xde));
            painter.circle_filled(pos2(c.x - r * 0.35, c.y + r * 0.1), r * 0.45, color);
            painter.circle_filled(pos2(c.x + r * 0.1, c.y - r * 0.15), r * 0.55, color);
            painter.circle_filled(pos2(c.x + r * 0.5, c.y + r * 0.2), r * 0.4, color);
            painter.rect_filled(Rect::from_min_max(pos2(c.x - r * 0.35, c.y + r * 0.1), pos2(c.x + r * 0.5, c.y + r * 0.6)), 0.0, color);
        }
        Icon::Reach => {
            painter.rect(Rect::from_center_size(c, vec2(r * 1.4, r * 0.9)), 1.0, tint(theme::REACH), outline, StrokeKind::Middle);
        }
        Icon::Check => {
            painter.add(open_path(vec![pos2(c.x - r * 0.6, c.y), pos2(c.x - r * 0.15, c.y + r * 0.45), pos2(c.x + r * 0.65, c.y - r * 0.5)], Stroke::new((r * 0.28).max(1.2), tint(theme::GOLD))));
        }
        Icon::Named(name) => {
            painter.circle(c, r * 0.7, tint(object_color(name)), outline);
        }
    }
}

/// A colour for a world object by its icon name.
pub fn object_color(name: &str) -> Color32 {
    let n = name.strip_prefix("held-").unwrap_or(name);
    if n.starts_with("rock") {
        Color32::from_rgb(0x9a, 0x9a, 0x92)
    } else if n.starts_with("crystal") {
        Color32::from_rgb(0x8f, 0xe3, 0xff)
    } else if n.starts_with("skipping") {
        Color32::from_rgb(0x96, 0xdc, 0x7e)
    } else if n.starts_with("lily") {
        Color32::from_rgb(0x4f, 0xe3, 0xb5)
    } else if n.starts_with("gem") {
        Color32::from_rgb(0xc0, 0x8a, 0xff)
    } else if n.starts_with("light") {
        Color32::from_rgb(0xf5, 0xd8, 0x4a)
    } else if n.starts_with("mirror") {
        Color32::from_rgb(0xd0, 0xe8, 0xff)
    } else {
        Color32::from_rgb(0xe8, 0x96, 0x3a)
    }
}

/// An icon in a ui row, `size` points square.
pub fn icon_widget(ui: &mut Ui, icon: &Icon, size: f32, grey: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        draw_icon(ui.painter(), icon, rect.center(), size * 0.45, if grey { 0.6 } else { 1.0 }, grey);
    }
    response
}
