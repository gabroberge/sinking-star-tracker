//! The results column: the goal's levels in groups or a search's matches, the chips that narrow it, its count, and the
//! list of one kind of mark.

use egui::{vec2, RichText, Ui};
use sinking_star_tracker_core::model::areas::area_name;
use sinking_star_tracker_core::model::credits::CreditsStepStatus;
use sinking_star_tracker_core::model::find_kinds::{find_kinds, CREDITS_ENTRY, CREDITS_LABEL};
use sinking_star_tracker_core::model::layers::layer_name;
use sinking_star_tracker_core::model::progress::state_label;
use sinking_star_tracker_core::model::towers::tower_name;

use crate::chips::{level_name_text_of, level_pad, tower_emblem, why_text, APPROX_TIP, HIDDEN_NAME, NEAR};
use crate::context::{ListGroup, ViewContext, GROUP_ORDER};
use crate::icons::{area_emblem, icon_widget, role_label, Icon, PadState};
use crate::markers::{find_items_of, rank_cage_items, FindItem, MapOverlay, MapTower};
use crate::state::{Action, PanelKey, Show};
use crate::theme;
use crate::widgets::{self, ICON};

pub struct ListInput<'a> {
    pub context: &'a ViewContext,
    pub overlays: &'a [MapOverlay],
    pub towers: &'a [MapTower],
}

fn layer_tag(ui: &mut Ui, key: &str) {
    egui::Frame::new().fill(theme::with_alpha(theme::HOVER, 0.9)).corner_radius(3.0).inner_margin(egui::Margin::symmetric(4, 1)).show(ui, |ui| {
        ui.label(RichText::new(layer_name(key)).size(10.5).color(theme::MUTED));
    });
}

fn level_row(ui: &mut Ui, input: &ListInput, level: usize, out: &mut Vec<Action>) {
    let context = input.context;
    let game = &context.game;
    let data = &game.prog.levels[level];
    let state = context.state(level);
    let entry = if context.filters.searching() { None } else { context.entries.get(&level) };
    let role = entry.and_then(|e| e.role);
    let leads_to = entry.map(|e| e.leads_to.clone()).unwrap_or_default();
    let area_index = context.area_of(level);
    let area = area_index.map(|a| area_name(&game.prog.areas[a])).unwrap_or_default();
    let why = if entry.is_some_and(|e| e.group == ListGroup::Blocked) { why_text(context, level) } else { String::new() };
    let state_text = state_label(context.model.progress.reach_known, state);
    let mut tip: Vec<String> = vec![state_text.to_string()];
    if let Some(role) = role {
        tip.push(role_label(role).to_string());
    }
    if !leads_to.is_empty() {
        tip.push(format!("Leads to {leads_to}"));
    }
    if !why.is_empty() {
        tip.push(why);
    }
    if !area.is_empty() {
        tip.push(area.clone());
    }
    let on = context.selected == Some(level);
    let (pad, blocked) = level_pad(context, level);
    let name_hidden = context.name_hidden(level);
    let response = widgets::row_frame(ui, on, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ICON + 2.0, ICON + 2.0), egui::Sense::hover());
        crate::icons::draw_icon(ui.painter(), &pad, rect.center(), ICON * 0.5, if blocked { 0.55 } else { 1.0 }, false);
        if let Some(role) = role {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, ICON), egui::Sense::hover());
            crate::icons::draw_icon(ui.painter(), &Icon::RoleBadge(role), r.center(), 4.0, 1.0, false);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
            if name_hidden {
                ui.label(RichText::new(HIDDEN_NAME).size(13.5).color(theme::GOLD).underline());
            } else {
                ui.label(RichText::new(&data.n).size(13.5).color(if on { theme::HI } else { theme::TEXT }));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                if let Some(map_layer) = &context.map_layer {
                    if !context.in_view(level) {
                        layer_tag(ui, context.layer_of(level));
                        let _ = map_layer;
                    }
                }
                let mut line = String::new();
                if !leads_to.is_empty() {
                    line.push_str(&leads_to);
                    if !area.is_empty() && !leads_to.ends_with(&area) {
                        line.push_str(" · ");
                    }
                }
                let show_area = !area.is_empty() && (leads_to.is_empty() || !leads_to.ends_with(&area));
                if !line.is_empty() && !(show_area && line.ends_with(" · ")) {
                    ui.label(RichText::new(&line).size(11.5).color(theme::MUTED));
                } else if !line.is_empty() {
                    ui.label(RichText::new(line.trim_end_matches(" · ")).size(11.5).color(theme::MUTED));
                    ui.label(RichText::new("·").size(11.5).color(theme::MUTED));
                }
                if show_area {
                    if data.area_near.unwrap_or(0) != 0 {
                        ui.label(RichText::new(NEAR.trim()).size(11.5).color(theme::MUTED)).on_hover_text("Outside every area box; grouped with the nearest area");
                    }
                    if let Some(a) = area_index {
                        icon_widget(ui, &area_emblem(&game.prog.areas[a]), 12.0, false);
                    }
                    ui.label(RichText::new(&area).size(11.5).color(theme::MUTED));
                }
            });
        });
    });
    let response = response.on_hover_text(tip.join(" · "));
    if response.clicked() {
        if name_hidden {
            out.push(Action::Reveal(level));
        }
        out.push(Action::OpenFresh(PanelKey::Level(level)));
    }
}

fn group_head(ui: &mut Ui, title: &str, count: usize, tip: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(title).size(11.5).color(theme::GOLD).strong());
        if !tip.is_empty() {
            label.on_hover_text(tip);
        }
        ui.label(RichText::new(format!("· {count}")).size(11.5).color(theme::MUTED));
    });
}

fn find_row(ui: &mut Ui, input: &ListInput, item: &FindItem, note: &str, out: &mut Vec<Action>) {
    let context = input.context;
    let response = widgets::row_frame(ui, false, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        icon_widget(ui, &item.icon, ICON + 2.0, item.done);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
            if let (Some(map_layer), Some(layer)) = (&context.map_layer, &item.layer) {
                if layer != map_layer {
                    layer_tag(ui, layer);
                }
            }
            let mut place = item.place.clone();
            if let Some(label) = &item.label {
                place = if item.place.is_empty() { label.clone() } else { format!("{label} · {}", item.place) };
            }
            if item.area_near {
                ui.label(RichText::new(NEAR.trim()).size(13.0).color(theme::MUTED));
            }
            if !place.is_empty() {
                ui.label(RichText::new(&place).size(13.0));
            }
            if let Some(near) = item.near_level {
                let sep = if item.place.is_empty() && item.label.is_none() { "" } else { " · " };
                ui.label(RichText::new(format!("{sep}near {}", level_name_text_of(context, near))).size(12.0).color(theme::MUTED));
            }
            ui.label(RichText::new(format!("· {}", item.state.to_lowercase())).size(12.0).color(theme::MUTED));
            if !note.is_empty() {
                ui.label(RichText::new(format!("· {note}")).size(12.0).color(theme::MUTED));
            }
        });
    });
    if response.clicked() {
        out.push(Action::OpenFindItem(item.id.clone()));
    }
}

/// The heading above the list and the chips under it; `q` is the search box's text.
pub fn results_header(ui: &mut Ui, input: &ListInput, q: &mut String, out: &mut Vec<Action>) -> bool {
    let context = input.context;
    let filters = &context.filters;
    let mut q_changed = false;
    if filters.find.is_empty() {
        let response = ui.add(egui::TextEdit::singleline(q).hint_text("Search levels").desired_width(f32::INFINITY));
        if response.changed() {
            q_changed = true;
        }
    }
    let Some(goal) = &context.goal else {
        if filters.find.is_empty() {
            widgets::muted(ui, "Working out the goals…");
        }
        return q_changed;
    };
    if !filters.find.is_empty() {
        return q_changed;
    }
    let count = context.list.len();
    let noun = if count == 1 { "level" } else { "levels" };
    ui.horizontal(|ui| {
        if filters.searching() {
            ui.label(RichText::new(format!("{count} {noun}")).size(13.0));
            return;
        }
        if filters.show == Show::All {
            ui.label(RichText::new(format!("{count} {noun}")).size(13.0));
        } else {
            let quantity = if filters.show == Show::Solved { format!("{count} solved") } else { format!("{count} left") };
            ui.label(RichText::new(&goal.label).size(13.0).strong());
            ui.label(RichText::new(format!("· {quantity}")).size(13.0).color(theme::MUTED));
        }
        widgets::trailing(ui, |ui| {
            for (show, label) in [(Show::All, "All"), (Show::Solved, "Solved"), (Show::Todo, "To do")] {
                if ui.selectable_label(filters.show == show, label).clicked() && filters.show != show {
                    out.push(Action::SetShow(show));
                }
            }
        });
    });
    if !filters.searching() {
        ui.horizontal_wrapped(|ui| {
            if let Some(tower) = filters.tower {
                if let Some(t) = context.model.progress.towers.get(tower) {
                    let c = crate::doc::Chip::text(format!("{} ×", tower_name(t.t))).icon(tower_emblem(t)).action(Action::ClearTower).tip("Show every tower");
                    if let Some(a) = widgets::chip(ui, &c) {
                        out.push(a);
                    }
                }
            }
            if let Some(area) = filters.area {
                if let Some(a) = context.game.prog.areas.get(area) {
                    let c = crate::doc::Chip::text(format!("{} ×", area_name(a))).icon(area_emblem(a)).action(Action::ClearArea).tip("Show every area");
                    if let Some(action) = widgets::chip(ui, &c) {
                        out.push(action);
                    }
                }
            }
        });
    }
    q_changed
}

fn empty_text(context: &ViewContext) -> String {
    let Some(goal) = &context.goal else { return "Working out the goals…".to_string() };
    let filters = &context.filters;
    if filters.searching() || filters.narrowed() {
        return "No levels match".to_string();
    }
    if filters.show == Show::Solved {
        return "No solved levels yet.".to_string();
    }
    if goal.done {
        return format!("{} is done.", goal.label);
    }
    if goal.fogged {
        return "Nothing to show yet; more is under fog.".to_string();
    }
    format!("No levels left for {}.", goal.label)
}

/// The rows of the goal's list.
pub fn goal_rows(ui: &mut Ui, input: &ListInput, out: &mut Vec<Action>) {
    let context = input.context;
    let filters = &context.filters;
    let mut any = false;
    if context.filters.lists_by_name() {
        for &level in &context.list {
            level_row(ui, input, level, out);
            any = true;
        }
    } else {
        for group in GROUP_ORDER {
            let members: Vec<usize> = context.list.iter().copied().filter(|&l| context.entries.get(&l).is_some_and(|e| e.group == group)).collect();
            if members.is_empty() {
                continue;
            }
            let on_plan: Vec<usize> = members.iter().copied().filter(|&l| !context.is_off_plan(l)).collect();
            let off_plan: Vec<usize> = members.iter().copied().filter(|&l| context.is_off_plan(l)).collect();
            group_head(ui, group.heading(), members.len(), if group == ListGroup::Blocked { APPROX_TIP } else { "" });
            for level in on_plan.into_iter().chain(off_plan) {
                level_row(ui, input, level, out);
            }
            any = true;
        }
    }
    if !any {
        ui.add_space(8.0);
        widgets::muted(ui, &empty_text(context));
    }
    // the cages the rank opens follow the goal's levels in the list of what is to do
    if !filters.searching() && !filters.narrowed() && filters.show == Show::Todo {
        let cages = rank_cage_items(context, input.overlays, input.towers);
        if !cages.is_empty() {
            group_head(ui, "Cages your rank opens", cages.len(), "");
            for (item, note) in &cages {
                find_row(ui, input, item, note, out);
            }
        }
    }
    let more_fogged = if filters.lists_by_name() {
        context.model.hidden_level_count() > 0
    } else {
        context.goal.as_ref().is_some_and(|goal| filters.show == Show::Todo && context.model.goal_levels_fogged(goal))
    };
    if more_fogged {
        ui.add_space(8.0);
        widgets::muted(ui, "More levels under fog");
    }
}

fn find_head(ui: &mut Ui, label: &str, todo: usize, done: usize, find_done: bool, out: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if ui.button("Back").on_hover_text("Back to the goal's levels").clicked() {
            out.push(Action::FindBack);
        }
        ui.label(RichText::new(label).size(13.0).strong());
        ui.label(RichText::new(format!("· {todo} left")).size(13.0).color(theme::MUTED));
    });
    ui.horizontal(|ui| {
        let enabled = find_done || done > 0;
        if ui.add_enabled_ui(enabled, |ui| ui.selectable_label(find_done, format!("Done {done}"))).inner.clicked() {
            out.push(Action::ToggleFindDone);
        }
    });
}

/// The list of one Find on the map entry: its heading and its rows.
pub fn find_rows(ui: &mut Ui, input: &ListInput, out: &mut Vec<Action>) {
    let context = input.context;
    let kind = context.filters.find.clone();
    if kind == CREDITS_ENTRY {
        credits_rows(ui, input, out);
        return;
    }
    let label = find_kinds().into_iter().find(|(k, _)| *k == kind).map(|(_, l)| l).unwrap_or_default();
    let items = find_items_of(context, input.overlays, input.towers, &kind);
    let todo: Vec<&FindItem> = items.iter().filter(|i| !i.done).collect();
    let done: Vec<&FindItem> = items.iter().filter(|i| i.done).collect();
    find_head(ui, &label, todo.len(), done.len(), context.filters.find_done, out);
    let mut any = false;
    if !todo.is_empty() {
        group_head(ui, "Still to do", todo.len(), "");
        for item in &todo {
            find_row(ui, input, item, "", out);
        }
        any = true;
    }
    if context.filters.find_done && !done.is_empty() {
        group_head(ui, "Done", done.len(), "");
        for item in &done {
            find_row(ui, input, item, "", out);
        }
        any = true;
    }
    if !any {
        widgets::muted(ui, "Nothing left to find here.");
    }
}

fn credits_rows(ui: &mut Ui, input: &ListInput, out: &mut Vec<Action>) {
    let context = input.context;
    let credits = &context.model.credits;
    let logs_todo = credits.logs.iter().filter(|l| !l.heard).count() + credits.chains.iter().filter(|c| !c.done).count();
    let logs_done = credits.logs.len() + credits.chains.len() - logs_todo;
    find_head(ui, CREDITS_LABEL, logs_todo, logs_done, context.filters.find_done, out);
    let draw = |ui: &mut Ui, done_wanted: bool| {
        for log in credits.logs.iter().filter(|l| l.heard == done_wanted) {
            ui.horizontal(|ui| {
                icon_widget(ui, &Icon::VoiceLog, ICON, log.heard);
                ui.label(RichText::new(format!("{} · {}", log.label, if log.heard { "heard" } else { "not heard" })).size(13.0));
            });
        }
        for chain in credits.chains.iter().filter(|c| c.done == done_wanted) {
            for (index, step) in chain.steps.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 9.0, theme::GOLD);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, (index + 1).to_string(), egui::FontId::proportional(12.0), theme::INK);
                    let (tone, state) = match step.status {
                        CreditsStepStatus::Entered => (crate::doc::Tone::Open, PadState::Available(sinking_star_tracker_core::data::GlowGroup::Green)),
                        CreditsStepStatus::Solved => (crate::doc::Tone::Done, PadState::Solved),
                        _ => (crate::doc::Tone::Plain, PadState::Locked),
                    };
                    let c = crate::doc::Chip::text(&step.label).icon(Icon::Level { tower: false, state }).tone(tone);
                    widgets::chip(ui, &c);
                });
            }
        }
    };
    let mut any = false;
    if logs_todo > 0 {
        group_head(ui, "Still to do", logs_todo, "");
        draw(ui, false);
        any = true;
    }
    if context.filters.find_done && logs_done > 0 {
        group_head(ui, "Done", logs_done, "");
        draw(ui, true);
        any = true;
    }
    if !any {
        widgets::muted(ui, "Nothing left to find here.");
    }
    let _ = out;
}
