//! The sidebar: the save folder and campaign, the save's summary, the spoiler and chain switches, the goals ladder,
//! Find on the map, the stats and the footer.

use std::collections::HashMap;

use egui::{vec2, RichText, Ui};
use sinking_star_tracker_core::model::areas::area_name;
use sinking_star_tracker_core::model::find_kinds::{find_kinds, in_find_layer, CREDITS_ENTRY, CREDITS_LABEL};
use sinking_star_tracker_core::model::goals::GoalKind;
use sinking_star_tracker_core::model::goals_view::GoalView;
use sinking_star_tracker_core::model::layers::{layer_name, AREA_LAYERS};
use sinking_star_tracker_core::model::progress::RANKS;
use sinking_star_tracker_core::model::totals::{count_of, layer_split};
use sinking_star_tracker_core::model::unlocking::LevelState;
use sinking_star_tracker_core::save::duration_text;

use crate::chips::{level_name_inline, tower_emblem};
use crate::context::ViewContext;
use crate::icons::{area_emblem, gold_badge, icon_widget, Icon};
use crate::markers::find_scope;
use crate::state::{Action, Prefs};
use crate::theme;
use crate::widgets::{self, ICON};

pub struct CampaignSummary {
    pub name: String,
    pub label: String,
}

pub struct SideInput<'a> {
    pub context: Option<&'a ViewContext>,
    pub campaigns: &'a [CampaignSummary],
    pub camp: Option<&'a str>,
    pub saves_dir: Option<&'a std::path::Path>,
    /// A save file changed in the last moments.
    pub live: bool,
    pub warnings: &'a [String],
    pub map_layer: Option<&'a str>,
    pub group_choices: &'a HashMap<String, bool>,
}

pub enum SideEvent {
    Action(Action),
    PickCampaign(String),
    PickFolder,
    Refresh,
    PrefsChanged,
    ToggleGroup(String),
}

const COUNTERS: [(usize, &str); 9] = [(0, "Gems picked up"), (1, "Gems placed"), (2, "Artifacts picked up"), (4, "Dragon follow toggles"), (5, "Wand uses"), (6, "Beam turns"), (7, "Prism uses"), (8, "Levels entered"), (9, "Activate presses")];

fn goal_count_text(goal: &GoalView) -> String {
    let more = if goal.fogged { "+" } else { "" };
    if goal.kind == GoalKind::Ending {
        if goal.done {
            return String::new();
        }
        if let Some((a, b)) = goal.progress {
            return format!("{a} / {b}");
        }
        return match goal.left {
            None => "—".to_string(),
            Some(0) if goal.fogged => "under fog".to_string(),
            Some(left) => format!("{left}{more} left"),
        };
    }
    if goal.next.is_some() {
        return "teleporter".to_string();
    }
    match goal.progress {
        Some((got, total)) => format!("{got} / {total}{more}"),
        None => String::new(),
    }
}

fn goal_tip(goal: &GoalView) -> String {
    let more = if goal.fogged { "+" } else { "" };
    let mut parts = vec![goal.label.clone()];
    if goal.kind == GoalKind::Ending {
        if goal.done {
            parts.push("Earned".to_string());
        } else if let Some((a, b)) = goal.progress {
            parts.push(format!("{a} of {b} Antipode teleporters visited"));
        } else if let Some(left) = goal.left {
            parts.push(format!("{left}{more} plan steps left"));
        }
    } else if let Some(next) = &goal.next {
        parts.push("Activated".to_string());
        parts.push(format!("Next: {next}"));
    } else if let Some((got, total)) = goal.progress {
        parts.push(format!("{got} of {total}{more} {}", goal.unit));
    }
    if goal.on_plan == Some(false) {
        parts.push("Not on the cheapest plan".to_string());
    }
    if goal.fogged {
        parts.push("more is under fog".to_string());
    }
    parts.join(" · ")
}

fn goal_emblem(context: &ViewContext, goal: &GoalView) -> Option<Icon> {
    if let Some(tower) = goal.tower {
        return Some(tower_emblem(&context.model.progress.towers[tower]));
    }
    if let Some(name) = &goal.name {
        return gold_badge(name);
    }
    None
}

fn mark(ui: &mut Ui, goal: &GoalView, top: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(14.0, ICON), egui::Sense::hover());
    let painter = ui.painter();
    if goal.done {
        crate::icons::draw_icon(painter, &Icon::Check, rect.center(), 6.0, 1.0, false);
    } else if goal.active {
        widgets::diamond(painter, rect.center(), 4.5, theme::GOLD);
    } else if top {
        painter.circle_stroke(rect.center(), 4.0, egui::Stroke::new(1.2, theme::MUTED));
    }
}

struct AreaCount {
    all: usize,
    solved: usize,
}

fn area_counts(context: &ViewContext) -> Vec<AreaCount> {
    let areas = &context.game.prog.areas;
    let mut counts: Vec<AreaCount> = areas.iter().map(|_| AreaCount { all: 0, solved: 0 }).collect();
    for level in 0..context.game.prog.levels.len() {
        let Some(area) = context.model.level_area[level] else { continue };
        if context.hidden(level) {
            continue;
        }
        counts[area].all += 1;
        if context.state(level) == LevelState::Solved {
            counts[area].solved += 1;
        }
    }
    counts
}

fn listed_areas(context: &ViewContext, counts: &[AreaCount]) -> Vec<usize> {
    let areas = &context.game.prog.areas;
    let mut listed: Vec<usize> = (0..areas.len()).filter(|&i| counts[i].all > 0 && context.model.area_shown(i)).collect();
    listed.sort_by_key(|&i| areas[i].order);
    listed
}

fn area_rows(ui: &mut Ui, input: &SideInput, context: &ViewContext, prefs: &mut Prefs, events: &mut Vec<SideEvent>) {
    let areas = &context.game.prog.areas;
    let counts = area_counts(context);
    let listed = listed_areas(context, &counts);
    let finished = |i: usize| counts[i].solved == counts[i].all;
    let layer_of = |i: usize| -> String {
        let layer = &areas[i].layer;
        if layer.is_empty() {
            "ground".to_string()
        } else {
            layer.clone()
        }
    };
    let mut layers: Vec<String> = AREA_LAYERS.iter().map(|s| s.to_string()).collect();
    for &i in &listed {
        let l = layer_of(i);
        if !layers.contains(&l) {
            layers.push(l);
        }
    }
    if let Some(map_layer) = input.map_layer {
        if let Some(pos) = layers.iter().position(|l| l == map_layer) {
            let l = layers.remove(pos);
            layers.insert(0, l);
        }
    }
    let listed_layers: std::collections::HashSet<String> = listed.iter().map(|&i| layer_of(i)).collect();
    let grouped = listed_layers.len() > 1;
    let picked = context.filters.area;
    let row = |ui: &mut Ui, i: usize, events: &mut Vec<SideEvent>| {
        let done = finished(i);
        let on = picked == Some(i);
        let response = widgets::row_frame(ui, on, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, ICON), egui::Sense::hover());
            if done {
                crate::icons::draw_icon(ui.painter(), &Icon::Check, rect.center(), 6.0, 1.0, false);
            }
            icon_widget(ui, &area_emblem(&areas[i]), ICON, false);
            let name = area_name(&areas[i]);
            ui.label(RichText::new(&name).size(12.5).color(if done { theme::MUTED } else { theme::TEXT }));
            widgets::trailing(ui, |ui| {
                ui.label(RichText::new(format!("{} / {}", counts[i].solved, counts[i].all)).size(11.5).color(theme::MUTED));
            });
        });
        if response.clicked() {
            events.push(SideEvent::Action(Action::PickArea(i)));
        }
    };
    for layer in &layers {
        let in_layer: Vec<usize> = listed.iter().copied().filter(|&i| layer_of(i) == *layer).collect();
        if in_layer.is_empty() {
            continue;
        }
        let done: Vec<usize> = in_layer.iter().copied().filter(|&i| finished(i)).collect();
        let open = match input.group_choices.get(layer) {
            Some(&chosen) => chosen,
            None => input.map_layer.map_or(true, |m| m == layer),
        };
        if grouped {
            let response = widgets::row_frame(ui, false, |ui| {
                ui.label(RichText::new(layer_name(layer)).size(12.0).color(theme::MUTED).strong());
                widgets::disclosure(ui, open);
                widgets::trailing(ui, |ui| {
                    ui.label(RichText::new(format!("{} / {}", done.len(), in_layer.len())).size(11.5).color(theme::MUTED));
                });
            });
            if response.clicked() {
                events.push(SideEvent::ToggleGroup(layer.clone()));
            }
            if !open {
                continue;
            }
        }
        ui.indent(("areas", layer), |ui| {
            for &i in in_layer.iter().filter(|&&i| !finished(i)) {
                row(ui, i, events);
            }
            if !done.is_empty() {
                let response = widgets::row_frame(ui, false, |ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new(format!("{} finished", done.len())).size(12.0).color(theme::MUTED));
                    widgets::disclosure(ui, prefs.finished_open);
                });
                if response.on_hover_text("Areas with every level solved").clicked() {
                    prefs.finished_open = !prefs.finished_open;
                    events.push(SideEvent::PrefsChanged);
                }
                if prefs.finished_open {
                    for &i in &done {
                        row(ui, i, events);
                    }
                }
            }
        });
    }
}

fn goal_row(ui: &mut Ui, context: &ViewContext, goal: &GoalView, selected_key: &str, is_child: bool, foldable: bool, open: bool, emblem_slot: bool, events: &mut Vec<SideEvent>, prefs: &mut Prefs) {
    let selected = goal.key == selected_key;
    let mut count = goal_count_text(goal);
    if is_child && goal.progress.map(|p| p.1) == Some(1) && goal.next.is_none() {
        count.clear();
    }
    let emblem = goal_emblem(context, goal);
    let response = widgets::row_frame(ui, selected, |ui| {
        mark(ui, goal, !is_child);
        match &emblem {
            Some(icon) => {
                icon_widget(ui, icon, ICON, false);
            }
            None if emblem_slot => {
                ui.add_space(ICON + 4.0);
            }
            None => {}
        }
        let color = if goal.done { theme::MUTED } else if goal.on_plan == Some(false) { theme::MUTED } else { theme::TEXT };
        ui.label(RichText::new(&goal.label).size(if is_child { 12.5 } else { 13.0 }).color(color));
        if foldable {
            let r = widgets::disclosure(ui, open);
            if r.clicked() {
                if prefs.goals_open.contains(&goal.key) {
                    prefs.goals_open.remove(&goal.key);
                } else {
                    prefs.goals_open.insert(goal.key.clone());
                }
                events.push(SideEvent::PrefsChanged);
            }
        }
        widgets::trailing(ui, |ui| {
            ui.label(RichText::new(&count).size(11.5).color(theme::MUTED));
        });
    });
    let response = response.on_hover_text(goal_tip(goal));
    if response.clicked() {
        events.push(SideEvent::Action(Action::PickGoal(goal.key.clone())));
    }
    if !is_child && goal.active {
        if let Some((a, b)) = goal.progress {
            if b > 0 {
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    widgets::progress_bar(ui, a, b, 0, ui.available_width() - 8.0);
                });
            }
        }
    }
}

fn goals_section(ui: &mut Ui, input: &SideInput, context: &ViewContext, prefs: &mut Prefs, events: &mut Vec<SideEvent>) {
    widgets::heading(ui, "Goals");
    let goals = &context.model.goals.goals;
    if goals.is_empty() {
        widgets::muted(ui, "Working out the goals…");
        return;
    }
    let Some(selected) = context.model.goal_for(&context.filters.goal) else { return };
    let selected_key = selected.key.clone();
    let emblem_slot = goals.iter().any(|g| goal_emblem(context, g).is_some());
    let counts = area_counts(context);
    let has_areas = !listed_areas(context, &counts).is_empty();
    for goal in goals {
        let foldable = goal.children.as_ref().is_some_and(|c| !c.is_empty()) || (goal.kind == GoalKind::Completionist && has_areas);
        let open = foldable && prefs.goals_open.contains(&goal.key);
        goal_row(ui, context, goal, &selected_key, false, foldable, open, emblem_slot, events, prefs);
        if open {
            ui.indent(("goal", &goal.key), |ui| {
                if goal.kind == GoalKind::Completionist {
                    area_rows(ui, input, context, prefs, events);
                } else if let Some(children) = &goal.children {
                    let slot = children.iter().any(|g| goal_emblem(context, g).is_some());
                    for child in children {
                        goal_row(ui, context, child, &selected_key, true, false, false, slot, events, prefs);
                    }
                }
            });
        }
    }
}

fn find_section(ui: &mut Ui, context: &ViewContext, prefs: &mut Prefs, events: &mut Vec<SideEvent>, panel_open: bool) {
    let model = &context.model;
    let scope = find_scope(context);
    let title = match &scope {
        Some(layer) => format!("{} finds", layer_name(layer)),
        None => "Find on the map".to_string(),
    };
    let head = widgets::row_frame(ui, false, |ui| {
        ui.label(RichText::new(title.to_uppercase()).size(11.0).color(theme::MUTED).strong());
        widgets::disclosure(ui, prefs.find_open);
    });
    if head.clicked() {
        prefs.find_open = !prefs.find_open;
        events.push(SideEvent::PrefsChanged);
    }
    if !prefs.find_open {
        return;
    }
    let listed = |kind: &str| context.filters.find == kind && !panel_open;
    for (kind, label) in find_kinds() {
        let (count, by_layer) = match &scope {
            None => (model.totals.stats.of(kind), model.totals.stats.by.get(kind).cloned().unwrap_or_default()),
            Some(layer) => {
                let marks: Vec<_> = model.totals.marks.of(kind).iter().filter(|(l, _)| in_find_layer(Some(layer), l.as_deref())).cloned().collect();
                (count_of(&marks), layer_split(&marks, model.known.as_deref()))
            }
        };
        if count.1 == 0 {
            continue;
        }
        let mut note = String::new();
        if kind == "signs" {
            let ready = model.totals.ready_sign_layers.iter().filter(|l| in_find_layer(scope.as_deref(), l.as_deref())).count();
            if ready > 0 {
                note = format!(" · {ready} to read");
            }
        }
        let shown = prefs.overlay_on(kind);
        let done = count.0 >= count.1;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
            let icon = find_icon(kind);
            let (rect, response) = ui.allocate_exact_size(vec2(ICON + 6.0, ICON + 6.0), egui::Sense::click());
            let fill = if shown { theme::with_alpha(theme::SEL_BG, 1.0) } else { egui::Color32::TRANSPARENT };
            ui.painter().rect_filled(rect, 4.0, fill);
            crate::icons::draw_icon(ui.painter(), &icon, rect.center(), ICON * 0.45, if shown { 1.0 } else { 0.5 }, !shown);
            let action = format!("{} {} on the map", if shown { "Hide" } else { "Show" }, label.to_lowercase());
            if response.on_hover_text(action).clicked() {
                events.push(SideEvent::Action(Action::ToggleOverlay(kind.to_string())));
            }
            let on = listed(kind);
            let row = widgets::row_frame(ui, on, |ui| {
                ui.label(RichText::new(&label).size(12.5).color(if done { theme::MUTED } else { theme::TEXT }));
                widgets::trailing(ui, |ui| {
                    ui.label(RichText::new(format!("{} / {}{note}", count.0, count.1)).size(11.5).color(theme::MUTED));
                    if done {
                        icon_widget(ui, &Icon::Check, 12.0, false);
                    }
                });
            });
            let tip = if by_layer.is_empty() { "List them".to_string() } else { format!("{by_layer} · List them") };
            if row.on_hover_text(tip).clicked() {
                events.push(SideEvent::Action(Action::ToggleFind(kind.to_string())));
            }
        });
    }
    if scope.is_none() && model.credits.total > 0 {
        let done = model.credits.done >= model.credits.total;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ICON + 6.0, ICON + 6.0), egui::Sense::hover());
            crate::icons::draw_icon(ui.painter(), &Icon::VoiceLog, rect.center(), ICON * 0.45, 1.0, false);
            let row = widgets::row_frame(ui, listed(CREDITS_ENTRY), |ui| {
                ui.label(RichText::new(CREDITS_LABEL).size(12.5).color(if done { theme::MUTED } else { theme::TEXT }));
                widgets::trailing(ui, |ui| {
                    ui.label(RichText::new(format!("{} / {}", model.credits.done, model.credits.total)).size(11.5).color(theme::MUTED));
                });
            });
            if row.on_hover_text("List them").clicked() {
                events.push(SideEvent::Action(Action::ToggleFind(CREDITS_ENTRY.to_string())));
            }
        });
    }
    // the share of the map uncovered
    let mut cleared = 0;
    let mut total = 0;
    let mut parts = Vec::new();
    for key in AREA_LAYERS {
        if let Some(known) = &model.known {
            if !known.iter().any(|k| k == key) {
                continue;
            }
        }
        if !in_find_layer(scope.as_deref(), Some(key)) {
            continue;
        }
        let (c, t) = model.fog.screens(key);
        if t == 0 {
            continue;
        }
        cleared += c;
        total += t;
        parts.push(format!("{} {c} / {t}", layer_name(key)));
    }
    if total > 0 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ICON + 6.0, ICON + 6.0), egui::Sense::hover());
            crate::icons::draw_icon(ui.painter(), &Icon::Fog, rect.center(), ICON * 0.45, 1.0, false);
            let row = widgets::row_frame(ui, false, |ui| {
                ui.label(RichText::new("Map uncovered").size(12.5));
                widgets::trailing(ui, |ui| {
                    ui.label(RichText::new(widgets::percent(cleared, total)).size(11.5).color(theme::MUTED));
                });
            });
            row.on_hover_text(format!("Screens cleared of fog · {}", parts.join(" · ")));
        });
    }
}

pub fn find_icon(kind: &str) -> Icon {
    match kind {
        "pods" => Icon::IceCage,
        "doorways" => Icon::IceGate,
        "signs" => Icon::Sign,
        "tps" => Icon::Teleporter,
        "towerPads" => Icon::GoldRoom,
        "minorPads" => Icon::Pad,
        "logs" => Icon::VoiceLog,
        "maps" => Icon::MapScroll,
        "pins" => Icon::AreaPin,
        "treasures" => Icon::Treasure,
        _ => Icon::Reach,
    }
}

fn stats_section(ui: &mut Ui, context: &ViewContext, prefs: &mut Prefs, events: &mut Vec<SideEvent>) {
    let status = context.model.status();
    let head = widgets::row_frame(ui, false, |ui| {
        ui.label(RichText::new("STATS").size(11.0).color(theme::MUTED).strong());
        widgets::disclosure(ui, prefs.stats_open);
    });
    if head.on_hover_text("Counters kept in the save").clicked() {
        prefs.stats_open = !prefs.stats_open;
        events.push(SideEvent::PrefsChanged);
    }
    if !prefs.stats_open {
        return;
    }
    for (index, label) in COUNTERS {
        let value = status.counters[index];
        if context.model.hide && value == 0 {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.0));
            widgets::trailing(ui, |ui| {
                ui.label(RichText::new(group_digits(value)).size(12.0).color(theme::MUTED));
            });
        });
    }
}

fn group_digits(value: u32) -> String {
    let s = value.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn hero_line(ui: &mut Ui, context: &ViewContext, events: &mut Vec<SideEvent>) {
    let model = &context.model;
    if let Some(level) = model.in_level {
        let response = widgets::row_frame(ui, false, |ui| {
            icon_widget(ui, &Icon::Hero, ICON, false);
            if let Some(a) = widgets::inline_line(ui, &[level_name_inline(context, level)]) {
                events.push(SideEvent::Action(a));
            }
        });
        if response.on_hover_text("Show it on the map").clicked() {
            events.push(SideEvent::Action(Action::GoTo(level)));
        }
        return;
    }
    if model.on_overworld {
        let mut place: Vec<crate::doc::Inline> = vec![crate::doc::Inline::text("Overworld")];
        if let Some(area) = model.hero_area {
            let data = &context.game.prog.areas[area];
            place = vec![crate::doc::Inline::Icon(area_emblem(data)), crate::doc::Inline::text(area_name(data))];
        }
        if let Some(hero) = model.hero {
            let pad_level = (0..context.game.prog.levels.len()).find(|&i| {
                if context.hidden(i) {
                    return false;
                }
                let p = &context.game.prog.levels[i].p;
                p[0] == hero[0].round() && p[1] == hero[1].round() && p[2] == hero[2].round()
            });
            if let Some(level) = pad_level {
                place = vec![level_name_inline(context, level)];
            }
        }
        let response = widgets::row_frame(ui, false, |ui| {
            icon_widget(ui, &Icon::Hero, ICON, false);
            if let Some(a) = widgets::inline_line(ui, &place) {
                events.push(SideEvent::Action(a));
            }
        });
        if model.hero.is_some() && response.on_hover_text("Centre the map on the hero").clicked() {
            events.push(SideEvent::Action(Action::ShowHero));
        }
        return;
    }
    let name = if model.demo() { String::new() } else { model.status().current_level.clone() };
    widgets::muted(ui, &name);
}

/// Draws the sidebar; returns what it asks for.
pub fn sidebar(ui: &mut Ui, input: &SideInput, prefs: &mut Prefs, panel_open: bool) -> Vec<SideEvent> {
    let mut events = Vec::new();
    ui.label(RichText::new(sinking_star_tracker_core::APP_NAME).size(17.0).strong().color(theme::TITLE));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let label = match input.camp.and_then(|c| input.campaigns.iter().find(|s| s.name == c)) {
            Some(s) => s.label.clone(),
            None => "Open save folder…".to_string(),
        };
        let picker = egui::ComboBox::from_id_salt("campaign").selected_text(label).width(190.0).show_ui(ui, |ui| {
            for summary in input.campaigns {
                if ui.selectable_label(input.camp == Some(summary.name.as_str()), &summary.label).clicked() {
                    events.push(SideEvent::PickCampaign(summary.name.clone()));
                }
            }
            ui.separator();
            if ui.selectable_label(false, "Open another folder…").clicked() {
                events.push(SideEvent::PickFolder);
            }
        });
        if let Some(dir) = input.saves_dir {
            picker.response.on_hover_text(format!("Save folder (read only)\n{}", dir.display()));
        }
        let refresh = widgets::glyph_button(ui, widgets::Glyph::Refresh).on_hover_text(match input.saves_dir {
            Some(dir) => format!("Read the saves again\n{}", dir.display()),
            None => "Read the saves again".to_string(),
        });
        if refresh.clicked() {
            events.push(SideEvent::Refresh);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.5, if input.live { theme::GOOD } else { theme::with_alpha(theme::MUTED, 0.4) });
    });
    for warning in input.warnings {
        ui.label(RichText::new(warning).size(11.5).color(theme::WARN));
    }
    if input.campaigns.is_empty() {
        // a first start, or a folder with no save: say where the saves were looked for and offer the choice
        ui.add_space(4.0);
        ui.label(RichText::new("No save found").color(theme::WARN));
        if let Some(dir) = input.saves_dir {
            ui.label(RichText::new(format!("Looked in {}", dir.display())).size(11.5).color(theme::MUTED));
        }
        if ui.button("Pick the save folder…").on_hover_text("The folder the game saves to (Saved Games\\Order of the Sinking Star in the Windows user folder)").clicked() {
            events.push(SideEvent::PickFolder);
        }
        if input.context.is_some() {
            ui.label(RichText::new("A sample campaign is shown meanwhile.").size(11.5).color(theme::MUTED));
        }
        ui.add_space(4.0);
    }
    let Some(context) = input.context else {
        ui.add_space(8.0);
        return events;
    };
    let model = &context.model;
    let status = model.status();
    // rank · playtime, with the saved time in the tooltip
    let rank = RANKS.get(status.rank as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("Rank {}", status.rank));
    let play = duration_text(sinking_star_tracker_core::save::apollo_seconds(status.play_lo, status.play_hi));
    let saved = sinking_star_tracker_core::save::apollo_unix_millis(status.saved_lo, status.saved_hi);
    ui.label(RichText::new(format!("{rank} · {play}")).size(12.5).color(theme::MUTED)).on_hover_text(format!("Saved {}", sinking_star_tracker_core::saves::time_text(saved)));
    // solved
    let not_hidden = model.game.prog.levels.len() - model.hidden.iter().filter(|h| **h).count();
    let partial = (0..model.game.prog.levels.len()).filter(|&i| model.progress.state[i] == LevelState::Partial && !model.hidden[i]).count();
    ui.horizontal(|ui| {
        ui.label(RichText::new(widgets::percent(model.progress.solved, not_hidden)).size(15.0).strong().color(theme::GOLD)).on_hover_text("of levels not under fog");
        ui.label(RichText::new("solved").size(12.0).color(theme::MUTED));
        widgets::progress_bar(ui, model.progress.solved, not_hidden, partial, ui.available_width() - 6.0);
    });
    ui.add_space(4.0);
    let mut hide = prefs.hide_spoilers;
    if widgets::switch(ui, &mut hide, "No spoilers", "Hide what the save has not reached: fog, hidden names, unknown towers") {
        prefs.hide_spoilers = hide;
        events.push(SideEvent::PrefsChanged);
    }
    let mut full = prefs.full_chain;
    if widgets::switch(ui, &mut full, "Full chain", "A selected level draws its whole need chain back to the hub") {
        prefs.full_chain = full;
        events.push(SideEvent::PrefsChanged);
    }
    if model.hide {
        let mut note = if model.no_fog { "This build has no fog data".to_string() } else if model.fog.none { "Fog needs overworld.history".to_string() } else { String::new() };
        if !note.is_empty() {
            if model.fog.none && !model.no_fog {
                note.push_str("; only entered levels are shown");
            }
            widgets::muted(ui, &note);
        }
    }
    hero_line(ui, context, &mut events);
    goals_section(ui, input, context, prefs, &mut events);
    ui.add_space(6.0);
    find_section(ui, context, prefs, &mut events, panel_open);
    ui.add_space(6.0);
    stats_section(ui, context, prefs, &mut events);
    events
}
