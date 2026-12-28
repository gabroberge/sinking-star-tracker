//! What the map draws for the progress view: the level markers by state or role, the towers, the area labels and the
//! overlays (Freezers, signs, pads, gold rooms, voice logs, map scrolls, Area_Pins, treasures), and the items of
//! Find on the map.

use sinking_star_tracker_core::data::{Position, FOG_LAYER_KEYS};
use sinking_star_tracker_core::model::achievements::achievement_name;
use sinking_star_tracker_core::model::areas::area_name;
use sinking_star_tracker_core::model::find_kinds::{find_layer_of, in_find_layer, rank_cages, CREDITS_ENTRY};
use sinking_star_tracker_core::model::goal_roles::{role_for, Role};
use sinking_star_tracker_core::model::layers::{layer_name, AREA_LAYERS};
use sinking_star_tracker_core::model::names::{capitalized, freezer_noun, is_doorway, voice_log_name};
use sinking_star_tracker_core::model::progress::state_label;
use sinking_star_tracker_core::model::towers::tower_name;
use sinking_star_tracker_core::model::unlocking::{LevelState, SignRule, SignState};

use crate::chips::{gate_mode, level_name_text_of, level_pad, sign_need, sign_text, tower_label};
use crate::context::{compare_text, ViewContext};
use crate::icons::{role_label, Icon};
use crate::state::PanelKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    None,
    Ready,
    Gold,
}

#[derive(Debug, Clone)]
pub struct MapOverlay {
    pub id: String,
    pub panel: Option<PanelKey>,
    /// A level whose entrance is on the cell of this Freezer: drawn as one marker.
    pub merge: Option<usize>,
    /// The overlay switch it belongs to.
    pub kind: &'static str,
    /// The Find on the map row that lists it; None for a tower status sign.
    pub find_kind: Option<&'static str>,
    pub label: Option<String>,
    pub place: Option<String>,
    pub state: String,
    pub done: bool,
    /// Whether the goal needs it (a Freezer); true for the rest.
    pub req: bool,
    pub layer: Option<String>,
    pub position: Position,
    pub icon: Icon,
    /// What an open cage held, by icon name.
    pub holds: Option<String>,
    pub accent: Accent,
    pub dim_until_done: bool,
    pub tip: String,
}

impl MapOverlay {
    pub fn x(&self) -> f64 {
        self.position[0]
    }

    pub fn y(&self) -> f64 {
        self.position[1]
    }
}

#[derive(Debug, Clone)]
pub struct MapTower {
    pub tower_index: usize,
    pub position: Position,
    pub activated: bool,
    pub on_pad: bool,
    pub pad_found: bool,
    pub tip: String,
}

#[derive(Debug, Clone)]
pub struct MapLabel {
    pub position: Position,
    pub text: String,
}

/// How a level marker is drawn.
#[derive(Debug, Clone)]
pub struct MarkerStyle {
    /// The list filter leaves the level out.
    pub hidden: bool,
    /// Under fog.
    pub gone: bool,
    pub pad: Icon,
    pub blocked: bool,
    pub role: Option<Role>,
    pub big: bool,
    pub current: bool,
    pub rank: u8,
    pub tip: String,
    /// The Freezer on its cell, open or not.
    pub ice: Option<(usize, bool, bool)>,
}

/// Which overlay markers the map draws for the goal.
pub fn marker_shown(overlay: &MapOverlay, solved_shown: bool, completionist: bool) -> bool {
    if solved_shown {
        return true;
    }
    if overlay.done {
        return false;
    }
    let is_freezer = overlay.kind == "pods" || overlay.kind == "doorways";
    if completionist && is_freezer {
        return true;
    }
    overlay.req
}

fn draw_rank(state: LevelState, in_goal: bool, on_plan: bool, current: bool) -> u8 {
    if current {
        return 4;
    }
    if state == LevelState::Solved {
        return 0;
    }
    if state == LevelState::Locked || state == LevelState::Blocked || !in_goal {
        return 1;
    }
    if on_plan {
        3
    } else {
        2
    }
}

pub fn marker_style(context: &ViewContext, level: usize) -> MarkerStyle {
    let game = &context.game;
    let progress = &context.model.progress;
    let data = &game.prog.levels[level];
    let state = context.state(level);
    let current = context.model.in_level == Some(level);
    let entry = context.entries.get(&level);
    let in_goal = entry.is_some_and(|e| e.role.is_some());
    let rank = draw_rank(state, in_goal, entry.is_some_and(|e| e.on_plan), current);
    let (pad, blocked) = level_pad(context, level);
    let role = entry.and_then(|e| e.role).filter(|_| state != LevelState::Solved);
    let freezer = context.ice_of[level];
    let ice = freezer.map(|f| (f, is_doorway(game, f), progress.gate_open[f]));
    let mut tip = format!("{}\n{}", level_name_text_of(context, level), state_label(progress.reach_known, state));
    if let Some(role) = entry.and_then(|e| e.role) {
        tip.push_str(&format!(" · {}", role_label(role)));
    }
    if context.tower_shown(level) {
        tip.push_str(&format!("\n{}", tower_name(data.t.unwrap_or(0))));
        if data.d.unwrap_or(0) != 0 {
            tip.push_str(" · dropdown");
        }
    }
    if let Some(a) = &data.a {
        tip.push_str(&format!("\n{}", achievement_name(a)));
    }
    if let Some(f) = freezer {
        let openness = if progress.gate_open[f] { "Open" } else { "Closed" };
        tip.push_str(&format!("\nIn a {} · {openness}", freezer_noun(game, f)));
    }
    MarkerStyle { hidden: !context.matches(level), gone: context.hidden(level), pad, blocked, role, big: context.tower_shown(level), current, rank, tip, ice }
}

pub fn tower_markers(context: &ViewContext) -> Vec<MapTower> {
    let progress = &context.model.progress;
    progress
        .towers
        .iter()
        .enumerate()
        .filter(|(i, _)| !context.model.tower_hidden[*i])
        .map(|(i, tower)| {
            let mut position = tower.p;
            let mut pad_line = String::new();
            let mut pad_found = false;
            if let Some(pad) = tower.pad {
                position = context.game.prog.teleporters[pad].p;
                pad_found = context.model.pad_disc(pad);
                pad_line = if pad_found { "\nTeleporter · discovered".to_string() } else { "\nTeleporter · not discovered".to_string() };
            }
            let activated = if tower.active { " · activated" } else { "" };
            MapTower { tower_index: i, position, activated: tower.active, on_pad: tower.pad.is_some(), pad_found, tip: format!("{}\n{} / {} solved{activated}{pad_line}", tower_label(tower), tower.solved_normal, tower.req) }
        })
        .collect()
}

/// The names of the areas shown; bigger areas first, so they keep their label when labels crowd.
pub fn area_labels(context: &ViewContext) -> Vec<MapLabel> {
    let areas = &context.game.prog.areas;
    let mut sizes = vec![0usize; areas.len()];
    for area in context.model.level_area.iter().flatten() {
        sizes[*area] += 1;
    }
    let mut sized: Vec<(usize, usize)> = (0..areas.len())
        .filter(|&i| {
            let area = &areas[i];
            context.model.area_shown(i) && context.model.shown_at(Some(context.game.map_layer_of(area.p[2])), &area.p)
        })
        .map(|i| (i, sizes[i]))
        .collect();
    sized.sort_by(|a, b| b.1.cmp(&a.1));
    sized.into_iter().map(|(i, _)| MapLabel { position: areas[i].p, text: area_name(&areas[i]) }).collect()
}

fn level_name_line(context: &ViewContext, level: usize) -> String {
    if context.hidden(level) {
        return "A level under fog".to_string();
    }
    level_name_text_of(context, level)
}

fn fog_layer(l: u32) -> Option<String> {
    FOG_LAYER_KEYS.get(l as usize).map(|s| s.to_string())
}

fn gate_overlay(context: &ViewContext, freezer_index: usize) -> MapOverlay {
    let game = &context.game;
    let progress = &context.model.progress;
    let freezer = &game.prog.freezers[freezer_index];
    let is_open = progress.gate_open[freezer_index];
    let leads = progress.leads[freezer_index].iter().filter(|&&l| !context.hidden(l)).count();
    let mode = gate_mode(freezer);
    let mut options: Vec<String> = freezer.req.iter().map(|&l| level_name_line(context, l)).collect();
    for sign in freezer.signs.as_deref().unwrap_or(&[]) {
        options.push(sign_text(context, sign.pid, &SignRule::from(sign)));
    }
    let with_mode = if mode.is_empty() { String::new() } else { format!(" {mode}") };
    let in_area = context.model.gate_area(freezer_index).map(|a| format!(" · {a}")).unwrap_or_default();
    let mut tip = format!("{}{in_area}\n", capitalized(freezer_noun(game, freezer_index)));
    if is_open {
        tip.push_str("Open");
    } else {
        tip.push_str(&format!("Closed\n—\nOpens with{with_mode}\n{}", options.join("\n")));
        if leads > 0 {
            let plural = if leads > 1 { "s" } else { "" };
            tip.push_str(&format!("\n—\nLeads to {leads} level{plural} not reached (approx.)"));
        }
    }
    let doorway = is_doorway(game, freezer_index);
    let (kind, icon, holds) = if doorway { ("doorways", Icon::IceGate, None) } else { ("pods", Icon::IceCage, freezer.holds.clone()) };
    MapOverlay {
        id: format!("g{freezer_index}"),
        panel: Some(PanelKey::Gate(freezer_index)),
        merge: context.ice_level.get(&freezer_index).copied(),
        kind,
        find_kind: Some(kind),
        label: None,
        place: None,
        state: if is_open { "Open" } else { "Closed" }.to_string(),
        done: is_open,
        req: role_for(context.goal_roles(), 'g', freezer_index) != Some(Role::Optional),
        layer: fog_layer(freezer.l),
        position: freezer.p,
        icon,
        holds,
        accent: Accent::None,
        dim_until_done: false,
        tip,
    }
}

fn sign_overlay(context: &ViewContext, sign_index: usize) -> MapOverlay {
    let progress = &context.model.progress;
    let sign = &context.game.prog.signs[sign_index];
    let mut state = progress.sign_state(sign);
    let status_sign = sign.status.unwrap_or(0) != 0;
    if status_sign && state == SignState::Ready {
        state = SignState::Read;
    }
    let mut panel = Some(PanelKey::Sign(sign_index));
    let mut find_kind = Some("signs");
    let status = match state {
        SignState::Read => "Satisfied",
        SignState::Ready => "Ready to read",
        SignState::Unmet => "Not yet",
    };
    let mut tip = format!("Sign\n{}\n{status}", sign_need(context, &SignRule::from(sign)));
    if status_sign {
        if let Some(t) = sign.tower {
            let tower = &progress.towers[t];
            let activated = if tower.active { " · activated" } else { "" };
            let name = if context.model.tower_hidden[t] { "A tower under fog".to_string() } else { tower_label(tower) };
            tip = format!("Tower sign\n{name}\n{} / {} solved{activated}", tower.solved_normal, tower.req);
            panel = Some(PanelKey::Tower(t));
            find_kind = None;
        }
    }
    MapOverlay {
        id: format!("s{sign_index}"),
        panel,
        merge: None,
        kind: "signs",
        find_kind,
        label: None,
        place: None,
        state: status.to_string(),
        done: state == SignState::Read,
        req: true,
        layer: fog_layer(sign.l),
        position: sign.p,
        icon: Icon::Sign,
        holds: None,
        accent: if state == SignState::Ready { Accent::Ready } else { Accent::None },
        dim_until_done: false,
        tip,
    }
}

fn pad_overlay(context: &ViewContext, teleporter: usize, kind: &'static str, discovered: bool) -> MapOverlay {
    let pad = &context.game.prog.teleporters[teleporter];
    let status = if discovered { "Discovered" } else { "Not discovered" };
    let disabled = if context.model.progress.tst[teleporter].en { "" } else { " · disabled" };
    let (id, icon, title) = if kind == "minorPads" { (format!("q{teleporter}"), Icon::Pad, "Warp pad") } else { (format!("p{teleporter}"), Icon::Teleporter, "Teleporter") };
    MapOverlay {
        id,
        panel: None,
        merge: None,
        kind,
        find_kind: Some(kind),
        label: None,
        place: None,
        state: status.to_string(),
        done: discovered,
        req: true,
        layer: fog_layer(pad.l),
        position: pad.p,
        icon,
        holds: None,
        accent: Accent::None,
        dim_until_done: true,
        tip: format!("{title}\n{status}{disabled}"),
    }
}

fn gold_room_overlay(context: &ViewContext, room: &sinking_star_tracker_core::data::GoldRoom) -> MapOverlay {
    let progress = &context.model.progress;
    let endpoint = &context.game.prog.teleporters[room.endpoint];
    let tower = progress.towers.get(room.tower);
    let states = &progress.tst;
    let visited = states[room.endpoint].disc;
    let label = if visited {
        "Visited"
    } else if tower.is_some_and(|t| t.active) || states.get(room.pad).is_some_and(|s| s.en) || states[room.endpoint].en {
        "Open, not visited"
    } else {
        "Locked"
    };
    let mut tower_line = String::new();
    let mut place = "Antipode".to_string();
    let mut panel = None;
    if let Some(t) = tower {
        let activated = if t.active { " · activated" } else { "" };
        let name = if context.model.tower_hidden[room.tower] { "A tower under fog".to_string() } else { tower_label(t) };
        tower_line = format!("\n{name}{activated}");
        place = tower_label(t);
        if !context.model.tower_hidden[room.tower] {
            panel = Some(PanelKey::Tower(room.tower));
        }
    }
    MapOverlay {
        id: format!("r{}", room.endpoint),
        panel,
        merge: None,
        kind: "gold",
        find_kind: Some("towerPads"),
        label: None,
        place: Some(place),
        state: label.to_string(),
        done: visited,
        req: true,
        layer: fog_layer(endpoint.l),
        position: endpoint.p,
        icon: Icon::GoldRoom,
        holds: None,
        accent: if visited { Accent::Gold } else { Accent::None },
        dim_until_done: false,
        tip: format!("Antipode teleporter\n{label}{tower_line}"),
    }
}

fn voice_log_overlay(context: &ViewContext, index: usize) -> MapOverlay {
    let log = &context.game.prog.voice_logs[index];
    let heard = context.model.totals.heard[index];
    let status = if heard { "Heard" } else { "Not heard" };
    let name = voice_log_name(context.model.hide, heard, &log.name);
    MapOverlay {
        id: format!("l{}", log.pid),
        panel: None,
        merge: None,
        kind: "logs",
        find_kind: Some("logs"),
        label: Some(name.clone()),
        place: None,
        state: status.to_string(),
        done: heard,
        req: true,
        layer: fog_layer(log.l),
        position: log.p,
        icon: Icon::VoiceLog,
        holds: None,
        accent: Accent::None,
        dim_until_done: false,
        tip: format!("{name}\n{status}"),
    }
}

fn map_scroll_overlay(context: &ViewContext, index: usize) -> MapOverlay {
    let giver = &context.game.prog.view_givers[index];
    let taken = context.model.totals.taken[index];
    let status = if taken { "Taken" } else { "Not taken" };
    let layer = fog_layer(giver.l);
    MapOverlay {
        id: format!("m{}", giver.pid),
        panel: None,
        merge: None,
        kind: "maps",
        find_kind: Some("maps"),
        label: None,
        place: None,
        state: status.to_string(),
        done: taken,
        req: true,
        layer: layer.clone(),
        position: giver.p,
        icon: Icon::MapScroll,
        holds: None,
        accent: Accent::None,
        dim_until_done: false,
        tip: format!("Map scroll\n{} · {status}", layer.as_deref().map(layer_name).unwrap_or_default()),
    }
}

fn area_pin_overlay(context: &ViewContext, (pid, x, y, z): (u32, i32, i32, i32)) -> MapOverlay {
    let activated = context.model.pin_on(pid);
    let status = if activated { "Activated" } else { "Not activated" };
    let areas = &context.game.prog.areas;
    let place = areas.iter().position(|a| a.pin == pid).filter(|&i| context.model.area_shown(i)).map(|i| area_name(&areas[i]));
    let place_line = place.as_ref().map(|p| format!("{p} · ")).unwrap_or_default();
    let position = [x as f64, y as f64, z as f64];
    MapOverlay {
        id: format!("a{pid}"),
        panel: None,
        merge: None,
        kind: "pins",
        find_kind: Some("pins"),
        label: None,
        place,
        state: status.to_string(),
        done: activated,
        req: true,
        layer: Some(context.game.map_layer_of(z as f64).to_string()),
        position,
        icon: Icon::AreaPin,
        holds: None,
        accent: Accent::None,
        dim_until_done: false,
        tip: format!("Area pin\n{place_line}{status}"),
    }
}

fn treasure_overlay(context: &ViewContext, plinth: &sinking_star_tracker_core::data::TreasureDisplay, acquired: usize) -> MapOverlay {
    let got = acquired > plinth.i;
    let (status, icon) = if got { ("Acquired", Icon::TreasureTaken) } else { ("Empty", Icon::Treasure) };
    MapOverlay {
        id: format!("t{}", plinth.i),
        panel: None,
        merge: None,
        kind: "treasures",
        find_kind: Some("treasures"),
        label: None,
        place: None,
        state: status.to_string(),
        done: got,
        req: true,
        layer: Some(context.game.map_layer_of(plinth.p[2]).to_string()),
        position: plinth.p,
        icon,
        holds: None,
        accent: Accent::None,
        dim_until_done: false,
        tip: format!("Treasure {}\n{status}", plinth.i + 1),
    }
}

pub fn overlays_of(context: &ViewContext) -> Vec<MapOverlay> {
    let model = &context.model;
    let totals = &model.totals;
    let mut out = Vec::new();
    out.extend(totals.gates.iter().map(|&g| gate_overlay(context, g)));
    out.extend(model.signs.iter().map(|&s| sign_overlay(context, s)));
    out.extend(totals.pads.iter().map(|&p| pad_overlay(context, p, "tps", model.pad_disc(p))));
    out.extend(totals.minor_pads.iter().map(|&p| pad_overlay(context, p, "minorPads", model.progress.tst[p].disc)));
    out.extend(totals.rooms.iter().map(|room| gold_room_overlay(context, room)));
    out.extend(totals.logs.iter().map(|&l| voice_log_overlay(context, l)));
    out.extend(totals.maps.iter().map(|&m| map_scroll_overlay(context, m)));
    out.extend(totals.pins.iter().map(|&pin| area_pin_overlay(context, pin)));
    out.extend(totals.treasures.plinths.iter().map(|plinth| treasure_overlay(context, plinth, totals.treasures.got)));
    out
}

// ---- Find on the map items ----

#[derive(Debug, Clone)]
pub struct FindItem {
    pub id: String,
    pub label: Option<String>,
    pub icon: Icon,
    pub place: String,
    pub area_near: bool,
    pub near_level: Option<usize>,
    pub state: String,
    pub done: bool,
    pub layer: Option<String>,
    pub x: f64,
    pub y: f64,
    pub panel: Option<PanelKey>,
}

fn place_of(context: &ViewContext, overlay: &MapOverlay) -> String {
    if let Some(place) = &overlay.place {
        return place.clone();
    }
    if let Some(area) = context.model.area_at(&overlay.position) {
        return area;
    }
    if overlay.layer.is_none() {
        return "Fast-travel screen".to_string();
    }
    String::new()
}

fn overlay_item(context: &ViewContext, overlay: &MapOverlay) -> FindItem {
    let mut near_level = None;
    if !matches!(overlay.panel, Some(PanelKey::Tower(_))) {
        if let Some(layer) = &overlay.layer {
            near_level = context.model.nearest_shown_level(overlay.x(), overlay.y(), layer);
        }
    }
    let mut place = place_of(context, overlay);
    let mut area_near = false;
    if place.is_empty() {
        if let Some(near) = near_level {
            if let Some(area) = context.area_of(near) {
                place = area_name(&context.game.prog.areas[area]);
                area_near = true;
            }
        }
    }
    FindItem { id: overlay.id.clone(), label: overlay.label.clone(), icon: overlay.icon.clone(), place, area_near, near_level, state: overlay.state.clone(), done: overlay.done, layer: overlay.layer.clone(), x: overlay.x(), y: overlay.y(), panel: overlay.panel }
}

fn tower_pad_item(context: &ViewContext, tower: &MapTower) -> FindItem {
    FindItem {
        id: format!("w{}", tower.tower_index),
        label: None,
        icon: Icon::GoldRoom,
        place: tower_label(&context.model.progress.towers[tower.tower_index]),
        area_near: false,
        near_level: None,
        state: if tower.pad_found { "Discovered" } else { "Not discovered" }.to_string(),
        done: tower.pad_found,
        layer: Some(context.game.map_layer_of(tower.position[2]).to_string()),
        x: tower.position[0],
        y: tower.position[1],
        panel: Some(PanelKey::Tower(tower.tower_index)),
    }
}

pub fn sort_items(context: &ViewContext, mut items: Vec<FindItem>) -> Vec<FindItem> {
    let rank = |layer: &Option<String>| -> i32 {
        match layer {
            Some(l) if context.map_layer.as_deref() == Some(l.as_str()) => -1,
            Some(l) => AREA_LAYERS.iter().position(|k| k == l).map(|p| p as i32).unwrap_or(99),
            None => 99,
        }
    };
    items.sort_by(|a, b| rank(&a.layer).cmp(&rank(&b.layer)).then_with(|| compare_text(&a.place, &b.place)));
    items
}

pub fn find_scope(context: &ViewContext) -> Option<String> {
    find_layer_of(&context.game, &context.model.goals.goals, context.goal.as_ref())
}

/// The marks of a kind that are not under fog.
pub fn find_items_of(context: &ViewContext, overlays: &[MapOverlay], towers: &[MapTower], kind: &str) -> Vec<FindItem> {
    let scope = find_scope(context);
    let mut items: Vec<FindItem> = overlays.iter().filter(|o| o.find_kind == Some(kind) && in_find_layer(scope.as_deref(), o.layer.as_deref())).map(|o| overlay_item(context, o)).collect();
    if kind == "towerPads" {
        items.extend(towers.iter().filter(|t| t.on_pad && in_find_layer(scope.as_deref(), Some(context.game.map_layer_of(t.position[2])))).map(|t| tower_pad_item(context, t)));
    }
    sort_items(context, items)
}

pub fn find_item_of(context: &ViewContext, overlays: &[MapOverlay], towers: &[MapTower], kind: &str, id: &str) -> Option<FindItem> {
    if let Some(o) = overlays.iter().find(|o| o.find_kind == Some(kind) && o.id == id) {
        return Some(overlay_item(context, o));
    }
    if kind == "towerPads" {
        if let Some(t) = towers.iter().find(|t| t.on_pad && format!("w{}", t.tower_index) == id) {
            return Some(tower_pad_item(context, t));
        }
    }
    None
}

pub fn cage_item_of(context: &ViewContext, overlays: &[MapOverlay], towers: &[MapTower], id: &str) -> Option<FindItem> {
    find_item_of(context, overlays, towers, "pods", id).or_else(|| find_item_of(context, overlays, towers, "doorways", id))
}

/// The item a list row opens by id, in the list's mode (the goal's list holds cages).
pub fn item_for(context: &ViewContext, overlays: &[MapOverlay], towers: &[MapTower], id: &str) -> Option<FindItem> {
    let kind = context.filters.find.as_str();
    if kind.is_empty() {
        return cage_item_of(context, overlays, towers, id);
    }
    if kind == CREDITS_ENTRY {
        return None;
    }
    find_item_of(context, overlays, towers, kind, id)
}

fn sign_place(context: &ViewContext, sign: usize) -> String {
    let p = &context.game.prog.signs[sign].p;
    if let Some(area) = context.model.area_at(p) {
        return area;
    }
    match context.model.nearest_shown_level(p[0], p[1], context.game.map_layer_of(p[2])) {
        Some(nearest) => format!("near {}", level_name_text_of(context, nearest)),
        None => String::new(),
    }
}

/// The cages the rank opens, for the ending being worked toward, each with a note; empty where there are none.
pub fn rank_cage_items(context: &ViewContext, overlays: &[MapOverlay], towers: &[MapTower]) -> Vec<(FindItem, String)> {
    let Some(goal) = &context.goal else { return Vec::new() };
    if goal.kind != sinking_star_tracker_core::model::goals::GoalKind::Ending || !goal.active || goal.done {
        return Vec::new();
    }
    let gate_shown = |g: usize| context.gate_shown(g);
    let sign_shown = |s: usize| context.sign_on(s);
    let cages = rank_cages(&context.game, context.model.status().rank, &context.model.progress.gate_open, &gate_shown, &sign_shown);
    let mut lift = Vec::new();
    let mut others = Vec::new();
    let mut notes: Vec<(String, String)> = Vec::new();
    for cage in cages {
        let kind = if is_doorway(&context.game, cage.gate) { "doorways" } else { "pods" };
        let Some(item) = find_item_of(context, overlays, towers, kind, &format!("g{}", cage.gate)) else { continue };
        if !context.model.progress.sign_read(context.game.prog.signs[cage.sign].pid) {
            let place = sign_place(context, cage.sign);
            let mut note = "read its Sign".to_string();
            if !place.is_empty() && place != item.place {
                note.push_str(&format!(" · {place}"));
            }
            notes.push((item.id.clone(), note));
        }
        if cage.lift_piece {
            lift.push(item);
        } else {
            others.push(item);
        }
    }
    let mut items = sort_items(context, lift);
    items.extend(sort_items(context, others));
    items.into_iter().map(|item| {
        let note = notes.iter().find(|(id, _)| *id == item.id).map(|(_, n)| n.clone()).unwrap_or_default();
        (item, note)
    }).collect()
}
