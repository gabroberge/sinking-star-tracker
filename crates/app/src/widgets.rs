//! The egui widgets of the viewer: chips, inline lines, panel blocks, progress bars.

use egui::{vec2, Align, Color32, CornerRadius, Layout, Response, RichText, Sense, Stroke, StrokeKind, Ui};

use crate::doc::{Block, Chip, Inline, PanelDoc, Tone};
use crate::icons::{draw_icon, icon_widget};
use crate::state::Action;
use crate::theme;

pub const ICON: f32 = 16.0;

/// "67.3%" or "—" for no total.
pub fn percent(done: usize, total: usize) -> String {
    if total == 0 {
        return "—".to_string();
    }
    let tenths = (1000 * done / total) as f64 / 10.0;
    if tenths.fract() == 0.0 {
        format!("{}%", tenths as i64)
    } else {
        format!("{tenths}%")
    }
}

/// A bar of done out of total, with the partially done part drawn after it.
pub fn progress_bar(ui: &mut Ui, done: usize, total: usize, partial: usize, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, Color32::from_rgb(0x1c, 0x2a, 0x36));
    if total > 0 {
        let done_w = rect.width() * (done.min(total) as f32 / total as f32);
        let color = if done >= total { theme::GOOD } else { theme::GOLD };
        painter.rect_filled(egui::Rect::from_min_size(rect.min, vec2(done_w, rect.height())), 3.0, color);
        if partial > 0 {
            let part_w = rect.width() * (partial.min(total - done.min(total)) as f32 / total as f32);
            painter.rect_filled(egui::Rect::from_min_size(rect.min + vec2(done_w, 0.0), vec2(part_w, rect.height())), 3.0, theme::with_alpha(theme::GOLD, 0.45));
        }
    }
    response.on_hover_text(format!("{done} of {total}"))
}

fn tone_colors(tone: Tone, spoiler: bool) -> (Color32, Color32, Color32) {
    if spoiler {
        return (Color32::from_rgb(0x2a, 0x29, 0x18), theme::FRAME, theme::GOLD);
    }
    match tone {
        Tone::Plain => (Color32::from_rgb(0x16, 0x23, 0x3b), Color32::from_rgb(0x4a, 0x3e, 0x1e), theme::TEXT),
        Tone::Done => (Color32::from_rgb(0x15, 0x1d, 0x22), Color32::from_rgb(0x3a, 0x42, 0x48), theme::MUTED),
        Tone::Open => (Color32::from_rgb(0x12, 0x2e, 0x3c), Color32::from_rgb(0x2f, 0x6f, 0x80), theme::ENTERED),
        Tone::Good => (Color32::from_rgb(0x14, 0x2c, 0x1c), Color32::from_rgb(0x3f, 0x7a, 0x4a), theme::GOOD),
        Tone::Warn => (Color32::from_rgb(0x33, 0x22, 0x14), Color32::from_rgb(0x8a, 0x5a, 0x2a), theme::WARN),
        Tone::Locked => (Color32::from_rgb(0x1c, 0x20, 0x26), Color32::from_rgb(0x3a, 0x40, 0x48), theme::LOCKED),
    }
}

/// A chip: an icon and text in a rounded frame; a chip with an action is a button.
pub fn chip(ui: &mut Ui, chip: &Chip) -> Option<Action> {
    let (fill, stroke, text_color) = tone_colors(chip.tone, chip.spoiler);
    let clickable = chip.action.is_some();
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(chip.text.clone(), font.clone(), text_color);
    let note_galley = (!chip.note.is_empty()).then(|| ui.painter().layout_no_wrap(chip.note.clone(), font.clone(), theme::MUTED));
    let icon_w = if chip.icon.is_some() { ICON + 4.0 } else { 0.0 };
    let note_w = note_galley.as_ref().map_or(0.0, |g| g.size().x);
    let size = vec2(galley.size().x + note_w + icon_w + 14.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, if clickable { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let hovered = clickable && response.hovered();
        let painter = ui.painter();
        let fill = if hovered { theme::HOVER } else { fill };
        let stroke_color = if hovered { theme::FRAME } else { stroke };
        painter.rect(rect, CornerRadius::same(11), fill, Stroke::new(1.0, stroke_color), StrokeKind::Inside);
        let mut x = rect.min.x + 7.0;
        if let Some(icon) = &chip.icon {
            draw_icon(painter, icon, egui::pos2(x + ICON / 2.0, rect.center().y), ICON * 0.45, 1.0, chip.tone == Tone::Done);
            x += ICON + 4.0;
        }
        let color = if chip.spoiler { theme::GOLD } else { text_color };
        painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley.clone(), color);
        if chip.spoiler {
            // a dashed underline marks the hidden name
            let y = rect.center().y + galley.size().y / 2.0 - 1.0;
            painter.add(egui::Shape::dashed_line(&[egui::pos2(x, y), egui::pos2(x + galley.size().x, y)], Stroke::new(1.0, theme::GOLD), 3.0, 2.0));
        }
        if let Some(note) = note_galley {
            painter.galley(egui::pos2(x + galley.size().x, rect.center().y - note.size().y / 2.0), note, theme::MUTED);
        }
    }
    let response = if chip.tip.is_empty() { response } else { response.on_hover_text(chip.tip.clone()) };
    if clickable {
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            return chip.action.clone();
        }
    }
    None
}

/// A link: text that acts when clicked.
pub fn link(ui: &mut Ui, text: &str, action: &Action) -> Option<Action> {
    let response = ui.add(egui::Label::new(RichText::new(text).color(theme::FRAME_HI).underline()).sense(Sense::click()));
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        return Some(action.clone());
    }
    None
}

pub fn inline_line(ui: &mut Ui, parts: &[Inline]) -> Option<Action> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for part in parts {
            match part {
                Inline::Text(text) => {
                    ui.label(RichText::new(text).size(13.0));
                }
                Inline::Muted(text) => {
                    ui.label(RichText::new(text).size(13.0).color(theme::MUTED));
                }
                Inline::Link(text, action) => {
                    if let Some(a) = link(ui, text, action) {
                        out = Some(a);
                    }
                }
                Inline::Chip(c) => {
                    if let Some(a) = chip(ui, c) {
                        out = Some(a);
                    }
                }
                Inline::Icon(icon) => {
                    icon_widget(ui, icon, ICON, false);
                }
            }
        }
    });
    out
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).color(theme::MUTED).strong());
}

pub fn block(ui: &mut Ui, block: &Block) -> Option<Action> {
    let mut out = None;
    match block {
        Block::Head(text) => heading(ui, text),
        Block::SubHead(text) => {
            ui.label(RichText::new(text).size(12.0).color(theme::MUTED));
        }
        Block::Line(parts) => out = inline_line(ui, parts),
        Block::Muted(text) => {
            ui.label(RichText::new(text).size(12.5).color(theme::MUTED));
        }
        Block::Steps(rows) => {
            for row in rows {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 9.0, theme::GOLD);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, row.number.to_string(), egui::FontId::proportional(12.0), theme::INK);
                    ui.vertical(|ui| {
                        if !row.caption.is_empty() {
                            ui.label(RichText::new(&row.caption).size(11.5).color(theme::MUTED));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for c in &row.chips {
                                if let Some(a) = chip(ui, c) {
                                    out = Some(a);
                                }
                            }
                        });
                    });
                });
            }
        }
        Block::Error(lines) => {
            egui::Frame::new().fill(Color32::from_rgb(0x3a, 0x16, 0x14)).stroke(Stroke::new(1.0, theme::BAD)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                for line in lines {
                    if let Some(a) = inline_line(ui, line) {
                        out = Some(a);
                    }
                }
            });
        }
        Block::Column { rows, line_at } => {
            egui::Frame::new().fill(Color32::from_rgb(0x08, 0x14, 0x1c)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                for (index, c) in rows.iter().enumerate() {
                    if *line_at == Some(index) {
                        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                        ui.painter().line_segment([rect.left_center(), rect.right_center()], Stroke::new(2.0, theme::GOLD));
                        response.on_hover_text("The tower activates with the levels below");
                    }
                    if let Some(a) = chip(ui, c) {
                        out = Some(a);
                    }
                }
            });
        }
        Block::Progress { done, total, text } => {
            ui.horizontal(|ui| {
                progress_bar(ui, *done, *total, 0, 140.0);
                ui.label(RichText::new(text).size(12.5).color(theme::MUTED));
            });
        }
        Block::Foot(links) => {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (text, action) in links {
                    if let Some(a) = link(ui, text, action) {
                        out = Some(a);
                    }
                }
            });
        }
    }
    out
}

/// A panel: Back, Previous, its head and its blocks. Returns the action of a click.
pub fn panel(ui: &mut Ui, doc: &PanelDoc, has_previous: bool) -> Option<Action> {
    let mut out = None;
    ui.horizontal(|ui| {
        if ui.button("Back").on_hover_text("Back to the list (Esc)").clicked() {
            out = Some(Action::ClosePanel);
        }
        if has_previous && ui.button("Previous").on_hover_text("Previous panel").clicked() {
            out = Some(Action::Back);
        }
    });
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        icon_widget(ui, &doc.head.icon, 28.0, false);
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                for part in &doc.head.title {
                    match part {
                        Inline::Chip(c) => {
                            if let Some(a) = chip(ui, c) {
                                out = Some(a);
                            }
                        }
                        Inline::Text(t) => {
                            ui.label(RichText::new(t).size(17.0).strong().color(theme::TITLE));
                        }
                        other => {
                            if let Some(a) = inline_line(ui, std::slice::from_ref(other)) {
                                out = Some(a);
                            }
                        }
                    }
                }
            });
            if !doc.head.place.is_empty() {
                if let Some(a) = inline_line(ui, &doc.head.place) {
                    out = Some(a);
                }
            }
        });
    });
    ui.add_space(4.0);
    for b in &doc.blocks {
        if let Some(a) = block(ui, b) {
            out = Some(a);
        }
    }
    out
}

/// A small toggle switch with a label.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, tip: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
        if response.clicked() {
            *on = !*on;
            changed = true;
        }
        let painter = ui.painter();
        let fill = if *on { theme::GOLD } else { Color32::from_rgb(0x2a, 0x35, 0x40) };
        painter.rect_filled(rect, 8.0, fill);
        let knob_x = if *on { rect.max.x - 8.0 } else { rect.min.x + 8.0 };
        painter.circle_filled(egui::pos2(knob_x, rect.center().y), 6.0, if *on { theme::INK } else { theme::TEXT });
        let label_response = ui.add(egui::Label::new(RichText::new(label).size(13.0)).sense(Sense::click()));
        if label_response.clicked() {
            *on = !*on;
            changed = true;
        }
        response.on_hover_text(tip);
    });
    changed
}

/// A row that the whole width of which is a button, with a highlight when `on`.
pub fn row_frame(ui: &mut Ui, on: bool, add: impl FnOnce(&mut Ui)) -> Response {
    let fill = if on { theme::SEL_BG } else { Color32::TRANSPARENT };
    let response = egui::Frame::new().fill(fill).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // a top-aligned row: a centre-aligned one would let a child ui fill the height left in the column
        ui.with_layout(Layout::left_to_right(Align::Min), add);
    });
    let r = ui.interact(response.response.rect, response.response.id.with("row"), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(response.response.rect, 4.0, theme::with_alpha(theme::HOVER, 0.5));
    }
    r
}

/// The right-aligned end of a row (a count, a chip), one row tall: a plain right-to-left child inside a row would
/// grow to the height left in the column.
pub fn trailing(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), add);
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(theme::MUTED));
}

/// A thin bar of a fraction done (0..1), `width` wide.
pub fn fraction_bar(ui: &mut Ui, fraction: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, Color32::from_rgb(0x1c, 0x2a, 0x36));
    let w = rect.width() * fraction.clamp(0.0, 1.0);
    painter.rect_filled(egui::Rect::from_min_size(rect.min, vec2(w, rect.height())), 2.0, theme::GOLD);
}

/// A small triangle that points down when open, right when closed; clickable.
pub fn disclosure(ui: &mut Ui, open: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::click());
    let c = rect.center();
    let points = if open {
        vec![c + vec2(-3.5, -2.0), c + vec2(3.5, -2.0), c + vec2(0.0, 2.5)]
    } else {
        vec![c + vec2(-2.0, -3.5), c + vec2(-2.0, 3.5), c + vec2(2.5, 0.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(points, theme::MUTED, Stroke::NONE));
    response
}

/// A filled diamond.
pub fn diamond(painter: &egui::Painter, center: egui::Pos2, r: f32, color: Color32) {
    painter.add(egui::Shape::convex_polygon(vec![center + vec2(0.0, -r), center + vec2(r, 0.0), center + vec2(0.0, r), center + vec2(-r, 0.0)], color, Stroke::NONE));
}

/// The painted icons of small buttons.
#[derive(Clone, Copy)]
pub enum Glyph {
    Refresh,
    Home,
}

/// A square button with a painted icon.
pub fn glyph_button(ui: &mut Ui, glyph: Glyph) -> Response {
    let size = vec2(ui.spacing().interact_size.y, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let visuals = ui.style().interact(&response);
    ui.painter().rect(rect, visuals.corner_radius, visuals.bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
    let color = visuals.fg_stroke.color;
    let stroke = Stroke::new(1.4, color);
    let c = rect.center();
    let painter = ui.painter();
    match glyph {
        Glyph::Refresh => {
            let r = 5.0;
            let points: Vec<egui::Pos2> = (0..=20).map(|k| {
                let a = -0.35 * std::f32::consts::PI + k as f32 / 20.0 * 1.6 * std::f32::consts::PI;
                c + vec2(a.cos() * r, a.sin() * r)
            }).collect();
            painter.add(egui::Shape::line(points, stroke));
            let a = -0.35 * std::f32::consts::PI;
            let tip = c + vec2(a.cos() * r, a.sin() * r);
            painter.add(egui::Shape::convex_polygon(vec![tip + vec2(-3.0, -1.5), tip + vec2(2.5, -2.5), tip + vec2(0.5, 3.0)], color, Stroke::NONE));
        }
        Glyph::Home => {
            painter.add(egui::Shape::line(vec![c + vec2(-6.0, 0.0), c + vec2(0.0, -6.0), c + vec2(6.0, 0.0)], stroke));
            painter.rect_stroke(egui::Rect::from_min_max(c + vec2(-4.0, -1.0), c + vec2(4.0, 6.0)), 0.0, stroke, egui::StrokeKind::Middle);
        }
    }
    response
}
