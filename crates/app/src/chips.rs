//! The chips of the panels and the list (levels, Freezers, signs, towers, plan steps), an unlock plan as panel text and
//! as a chain on the map, why a level is not reachable, and the route section.

use std::collections::{HashMap, HashSet};

use sinking_star_tracker_core::data::{Freezer, Position, RouteNeed};
use sinking_star_tracker_core::model::achievements::{achievement_name, rank_achievement};
use sinking_star_tracker_core::model::areas::area_name;
use sinking_star_tracker_core::model::goal_roles::{role_for, Role};
use sinking_star_tracker_core::model::layers::{layer_name, way_to};
use sinking_star_tracker_core::model::names::{capitalized, freezer_noun, freezers_noun, is_doorway, level_name_text};
use sinking_star_tracker_core::model::need_chain::{need_chain, ChainEnd, ChainStop, ChainTarget, ChainWorld, NeedChain};
use sinking_star_tracker_core::model::progress::{state_label, RANKS};
use sinking_star_tracker_core::model::requirements::{PlanStep, StepKind};
use sinking_star_tracker_core::model::route_needs::NeedsView;
use sinking_star_tracker_core::model::towers::{tower_name, unnamed_way_name, TowerProgress};
use sinking_star_tracker_core::model::unlocking::{freezer_option_count, LevelState, SignRule, SignState};
use sinking_star_tracker_core::model::UnlockPlan;

use crate::context::ViewContext;
use crate::doc::{Block, Chip, Inline, LinkEnd, LinkKind, MapLink, MapStep, StepRow, Tone};
use crate::icons::{tower_letters, Icon, PadState};
use crate::state::{Action, PanelKey};

pub const APPROX_TIP: &str = "Approximate: the level table may leave out ways in";
pub const FOG_CHIP: &str = "Level under fog";
pub const HIDDEN_NAME: &str = "Level";
/// In front of an area's name where the thing is outside every area box and named by the nearest area.
pub const NEAR: &str = "~ ";

/// A level's entry pad icon and whether it is dimmed (open but not reachable yet).
pub fn level_pad(context: &ViewContext, level: usize) -> (Icon, bool) {
    let data = &context.game.prog.levels[level];
    let tower = data.tower.unwrap_or(0) != 0;
    match context.state(level) {
        LevelState::Solved => (Icon::Level { tower, state: PadState::Solved }, false),
        LevelState::Locked => (Icon::Level { tower, state: PadState::Locked }, false),
        LevelState::Blocked => (Icon::Level { tower, state: PadState::Available(data.glow) }, true),
        _ => (Icon::Level { tower, state: PadState::Available(data.glow) }, false),
    }
}

pub fn tower_emblem(tower: &TowerProgress) -> Icon {
    Icon::TowerBadge { letters: tower_letters(tower.t), gold: tower.gold }
}

pub fn tower_label(tower: &TowerProgress) -> String {
    tower_name(tower.t)
}

/// A level's name in a heading or a line; a hidden name is a click-to-reveal word in its place.
pub fn level_name_inline(context: &ViewContext, level: usize) -> Inline {
    if context.name_hidden(level) {
        return Inline::Chip(Chip::text(HIDDEN_NAME).action(Action::Reveal(level)).tip("Click to reveal").spoiler());
    }
    Inline::Text(context.game.prog.levels[level].n.clone())
}

pub fn level_chip(context: &ViewContext, level: usize) -> Chip {
    if context.hidden(level) {
        return Chip::text(FOG_CHIP).action(Action::Reveal(level)).tip("Click to reveal").spoiler();
    }
    let state = context.state(level);
    let tone = match state {
        LevelState::Solved => Tone::Done,
        LevelState::Unlocked | LevelState::Visited | LevelState::Partial => Tone::Open,
        _ => Tone::Plain,
    };
    let (pad, _blocked) = level_pad(context, level);
    if context.name_hidden(level) {
        return Chip::text(HIDDEN_NAME).icon(pad).tone(tone).action(Action::Reveal(level)).tip("Click to reveal").spoiler();
    }
    let title = state_label(context.model.progress.reach_known, state);
    Chip::text(&context.game.prog.levels[level].n).icon(pad).tone(tone).action(Action::GoTo(level)).tip(title)
}

/// A level chip that opens the level's panel in place (data-pick).
pub fn pick_chip(context: &ViewContext, level: usize) -> Chip {
    let mut chip = level_chip(context, level);
    if !chip.spoiler {
        chip.action = Some(Action::Open(PanelKey::Level(level)));
    }
    chip
}

pub fn pick(context: &ViewContext, levels: &[usize]) -> Vec<Chip> {
    levels.iter().map(|&level| pick_chip(context, level)).collect()
}

fn tower_name_text(context: &ViewContext, tower: usize) -> String {
    if context.model.tower_hidden[tower] {
        return "A tower under fog".to_string();
    }
    tower_label(&context.model.progress.towers[tower])
}

/// What a sign asks for: a rank, a tower activated or a count of gold rooms visited.
pub fn sign_need(context: &ViewContext, rule: &SignRule) -> String {
    if let Some(rank) = rule.rank {
        if rank == 255 {
            return "Any rank".to_string();
        }
        if let Some(achievement) = rank_achievement(rank as u8) {
            if context.model.achievement_hidden(achievement) {
                return "A higher rank".to_string();
            }
        }
        let name = RANKS.get(rank as usize).map(|s| s.to_string()).unwrap_or_else(|| rank.to_string());
        return format!("Rank {name} or higher");
    }
    if let Some(tower) = rule.tower {
        if tower < context.model.progress.towers.len() {
            return format!("{} activated", tower_name_text(context, tower));
        }
    }
    if let Some(gold) = rule.gold {
        if gold > 0 {
            return format!("{} / {} Antipode teleporters visited", context.model.progress.gold_found, gold);
        }
    }
    "Sign".to_string()
}

pub fn sign_state_of(context: &ViewContext, pid: u32, rule: &SignRule) -> SignState {
    let progress = &context.model.progress;
    if progress.sign_read(pid) {
        return SignState::Read;
    }
    if progress.sign_ok(rule) {
        return SignState::Ready;
    }
    SignState::Unmet
}

/// What a sign asks for, marked when it is read and led by "Read the sign" when its rule holds but it is not read.
pub fn sign_text(context: &ViewContext, pid: u32, rule: &SignRule) -> String {
    let need = sign_need(context, rule);
    match sign_state_of(context, pid, rule) {
        SignState::Read => format!("✓ {need}"),
        SignState::Ready => format!("Read the sign · {need}"),
        SignState::Unmet => need,
    }
}

/// How a Freezer with several options opens: with any of them or all of them.
pub fn gate_mode(freezer: &Freezer) -> &'static str {
    if freezer_option_count(freezer) <= 1 {
        return "";
    }
    if freezer.or.unwrap_or(0) != 0 {
        "any of"
    } else {
        "all of"
    }
}

pub fn role_chip(context: &ViewContext, role: Option<Role>) -> Option<Chip> {
    let role = role?;
    let goal = context.goal.as_ref()?;
    Some(Chip::text(format!("{} for {}", crate::icons::role_label(role), goal.label)).icon(Icon::RoleBadge(role)))
}

/// A sign rule's chip: it opens the sign's panel while the sign is shown and opens gates.
pub fn sign_chip(context: &ViewContext, pid: u32, rule: &SignRule) -> Chip {
    let sign_index = context.game.sign_index.get(&pid).copied();
    let opens = match sign_index {
        Some(i) => context.sign_on(i) && context.game.prog.signs[i].status.unwrap_or(0) == 0,
        None => false,
    };
    let state = sign_state_of(context, pid, rule);
    let (tone, text) = match state {
        SignState::Read => (Tone::Good, sign_need(context, rule)),
        SignState::Ready => (Tone::Warn, sign_text(context, pid, rule)),
        SignState::Unmet => (Tone::Locked, sign_text(context, pid, rule)),
    };
    let mut chip = Chip::text(text).tone(tone);
    if state == SignState::Read {
        chip.icon = Some(Icon::Check);
    }
    if opens {
        if let Some(i) = sign_index {
            chip.action = Some(Action::Open(PanelKey::Sign(i)));
        }
    }
    chip
}

/// What opens a Freezer: its levels and sign rules.
pub fn opens_chips(context: &ViewContext, freezer: &Freezer) -> Vec<Chip> {
    let mut chips = pick(context, &freezer.req);
    for sign in freezer.signs.as_deref().unwrap_or(&[]) {
        chips.push(sign_chip(context, sign.pid, &SignRule::from(sign)));
    }
    chips
}

pub fn gate_place_suffix(context: &ViewContext, freezer: usize) -> String {
    let place = context.model.gate_place(freezer);
    if place.is_empty() {
        return String::new();
    }
    format!(" · {place}")
}

pub fn freezer_icon(context: &ViewContext, freezer: usize) -> Icon {
    if is_doorway(&context.game, freezer) {
        Icon::IceGate
    } else {
        Icon::IceCage
    }
}

fn level_name_plain(context: &ViewContext, level: usize) -> String {
    if context.name_hidden(level) {
        return HIDDEN_NAME.to_string();
    }
    context.game.prog.levels[level].n.clone()
}

fn gate_chip_place(context: &ViewContext, freezer: usize) -> String {
    if let Some(&held) = context.ice_level.get(&freezer) {
        if !context.hidden(held) {
            return format!(" · {}", level_name_plain(context, held));
        }
    }
    let p = &context.game.prog.freezers[freezer].p;
    if let Some(nearest) = context.model.nearest_shown_level(p[0], p[1], context.game.map_layer_of(p[2])) {
        return format!(" · near {}", level_name_plain(context, nearest));
    }
    gate_place_suffix(context, freezer)
}

/// A Freezer's chip, named by the level it holds or is near; `by_place` names it by its place.
pub fn gate_chip(context: &ViewContext, freezer: usize, by_place: bool) -> Chip {
    let open = context.model.progress.gate_open[freezer];
    let mut label = capitalized(freezer_noun(&context.game, freezer));
    if open {
        label.push_str(" (open)");
    }
    let place = if by_place { gate_place_suffix(context, freezer) } else { gate_chip_place(context, freezer) };
    label.push_str(&place);
    let tone = if open { Tone::Good } else { Tone::Plain };
    Chip::text(label).icon(freezer_icon(context, freezer)).tone(tone).opens(PanelKey::Gate(freezer))
}

fn room_pad(context: &ViewContext, room: usize) -> Position {
    let endpoint = context.game.prog.gold_rooms[room].endpoint;
    context.game.prog.teleporters[endpoint].p
}

fn room_shown(context: &ViewContext, room: usize) -> bool {
    let target = &context.game.prog.gold_rooms[room];
    context.model.totals.rooms.iter().any(|r| r.tower == target.tower && r.pad == target.pad && r.endpoint == target.endpoint)
}

fn other_step_text(context: &ViewContext, step: &PlanStep) -> String {
    match &step.kind {
        StepKind::Room(room) => {
            let tower = context.game.prog.gold_rooms[*room].tower;
            format!("Antipode teleporter · {}", tower_name(context.model.progress.towers[tower].t))
        }
        StepKind::Access(layer) => capitalized(&way_to(layer)),
        StepKind::Marker(name) => achievement_name(name),
        _ => String::new(),
    }
}

fn way_chip(context: &ViewContext, area: usize, tower: usize) -> Chip {
    if !context.model.area_shown(area) {
        return Chip::text(unnamed_way_name(context.model.progress.towers[tower].t));
    }
    Chip::text(area_name(&context.game.prog.areas[area])).action(Action::FitArea(area))
}

pub fn node_chip(context: &ViewContext, step: &PlanStep) -> Chip {
    match &step.kind {
        StepKind::Way { area, tower } => way_chip(context, *area, *tower),
        StepKind::Level(level) => pick_chip(context, *level),
        StepKind::Gate(gate) => gate_chip(context, *gate, false),
        StepKind::Tower(tower) => {
            let t = &context.model.progress.towers[*tower];
            Chip::text(tower_label(t)).icon(tower_emblem(t)).opens(PanelKey::Tower(*tower))
        }
        StepKind::Sign { pid, rule, .. } => sign_chip(context, *pid, rule),
        _ => Chip::text(other_step_text(context, step)),
    }
}

/// An area's emblem and name, the place line of a panel; empty for none.
pub fn area_place(context: &ViewContext, area: Option<usize>, near: bool) -> Vec<Inline> {
    let Some(area) = area else { return Vec::new() };
    let data = &context.game.prog.areas[area];
    let mut out = Vec::new();
    if near {
        out.push(Inline::Muted(NEAR.to_string()));
    }
    out.push(Inline::Icon(crate::icons::area_emblem(data)));
    out.push(Inline::text(area_name(data)));
    out
}

/// The positions of the levels not under fog.
pub fn points_of(context: &ViewContext, levels: &[usize]) -> Vec<Position> {
    levels.iter().filter(|&&l| !context.hidden(l)).map(|&l| context.game.prog.levels[l].p).collect()
}

/// A plan's steps as the player sees them: steps under fog are left out and the numbers close up.
pub struct PlanSteps {
    pub num: HashMap<String, usize>,
}

pub fn steps_of(context: &ViewContext, plan: &UnlockPlan) -> PlanSteps {
    let mut before: HashMap<&str, Vec<&str>> = plan.nodes.keys().map(|k| (k.as_str(), Vec::new())).collect();
    for (from, to) in &plan.edges {
        if let Some(list) = before.get_mut(to.as_str()) {
            list.push(from.as_str());
        }
    }
    fn number_of<'a>(key: &'a str, plan: &'a UnlockPlan, before: &HashMap<&'a str, Vec<&'a str>>, numbered: &mut HashMap<&'a str, usize>, stack: &mut HashSet<&'a str>, shown: &dyn Fn(&PlanStep) -> bool) -> usize {
        if let Some(&known) = numbered.get(key) {
            return known;
        }
        if stack.contains(key) {
            return 0;
        }
        stack.insert(key);
        let mut highest = 0;
        if let Some(earlier) = before.get(key) {
            for &e in earlier {
                highest = highest.max(number_of(e, plan, before, numbered, stack, shown));
            }
        }
        stack.remove(key);
        let mut number = highest;
        if key != plan.root_key {
            if let Some(node) = plan.nodes.get(key) {
                if shown(node) {
                    number = highest + 1;
                }
            }
        }
        numbered.insert(key, number);
        number
    }
    let shown = |step: &PlanStep| context.model.step_shown(step);
    let mut numbered: HashMap<&str, usize> = HashMap::new();
    let mut num = HashMap::new();
    for (key, node) in &plan.nodes {
        if *key == plan.root_key {
            continue;
        }
        if shown(node) {
            let mut stack = HashSet::new();
            let n = number_of(key.as_str(), plan, &before, &mut numbered, &mut stack, &shown);
            num.insert(key.clone(), n);
        }
    }
    PlanSteps { num }
}

/// The unlock chain as panel text: what to solve first, then the steps in order.
pub fn path_blocks(context: &ViewContext, plan: Option<&UnlockPlan>, always: bool, steps: Option<&PlanSteps>) -> Vec<Block> {
    let (Some(plan), Some(steps)) = (plan, steps) else { return Vec::new() };
    if plan.steps < 1 {
        return Vec::new();
    }
    let mut rows: Vec<Vec<&PlanStep>> = Vec::new();
    for (key, node) in &plan.nodes {
        let Some(&n) = steps.num.get(key) else { continue };
        if n == 0 {
            continue;
        }
        while rows.len() < n {
            rows.push(Vec::new());
        }
        rows[n - 1].push(node);
    }
    if rows.is_empty() || (!always && rows.len() < 2) {
        return Vec::new();
    }
    let line = |nodes: &[&PlanStep], number: usize, caption: &str| -> Option<StepRow> {
        if nodes.is_empty() {
            return None;
        }
        Some(StepRow { number, caption: caption.to_string(), chips: nodes.iter().map(|n| node_chip(context, n)).collect() })
    };
    let first = &rows[0];
    let solve_first: Vec<&PlanStep> = first.iter().copied().filter(|n| n.front).collect();
    let not_reachable: Vec<&PlanStep> = first.iter().copied().filter(|n| matches!(n.kind, StepKind::Level(_)) && !n.front).collect();
    let needs: Vec<&PlanStep> = first.iter().copied().filter(|n| !matches!(n.kind, StepKind::Level(_))).collect();
    let mut step_rows = Vec::new();
    step_rows.extend(line(&solve_first, 1, ""));
    step_rows.extend(line(&not_reachable, 1, "Not reachable yet"));
    step_rows.extend(line(&needs, 1, ""));
    for (index, row) in rows.iter().enumerate().skip(1) {
        step_rows.extend(line(row, index + 1, ""));
    }
    let mut blocks = vec![Block::Head("Path".to_string()), Block::Steps(step_rows)];
    for (key, node) in &plan.nodes {
        if !steps.num.contains_key(key) {
            continue;
        }
        if let Some(alt) = node.alt {
            if alt > 1 {
                blocks.push(Block::Line(vec![Inline::muted(format!("1 of {alt} options for")), Inline::Chip(node_chip(context, node))]));
            }
        }
    }
    blocks
}

/// A plan as the map draws it.
#[derive(Default, Clone)]
pub struct Chain {
    pub levels: HashSet<usize>,
    pub frontier: HashSet<usize>,
    pub overlays: HashSet<String>,
    pub points: Vec<Position>,
    pub links: Vec<MapLink>,
    pub steps: Vec<MapStep>,
    pub layers: Vec<(String, usize)>,
}

fn step_position(context: &ViewContext, step: &PlanStep) -> Option<Position> {
    match &step.kind {
        StepKind::Gate(gate) => {
            if !context.gate_shown(*gate) {
                return None;
            }
            Some(context.game.prog.freezers[*gate].p)
        }
        StepKind::Sign { sign: Some(sign), .. } => {
            if !context.sign_on(*sign) {
                return None;
            }
            Some(context.game.prog.signs[*sign].p)
        }
        StepKind::Room(room) => {
            if !room_shown(context, *room) {
                return None;
            }
            Some(room_pad(context, *room))
        }
        StepKind::Way { area, .. } => {
            if !context.model.area_shown(*area) {
                return None;
            }
            Some(context.game.prog.areas[*area].p)
        }
        StepKind::Tower(tower) => {
            if context.model.tower_hidden[*tower] {
                return None;
            }
            Some(context.model.progress.towers[*tower].p)
        }
        _ => None,
    }
}

fn step_end(context: &ViewContext, step: &PlanStep) -> Option<LinkEnd> {
    if let StepKind::Level(level) = step.kind {
        return Some(LinkEnd::Level(level));
    }
    step_position(context, step).map(LinkEnd::At)
}

fn step_z(context: &ViewContext, step: &PlanStep) -> Option<f64> {
    match &step.kind {
        StepKind::Level(level) => Some(context.game.prog.levels[*level].p[2]),
        StepKind::Gate(gate) => Some(context.game.prog.freezers[*gate].p[2]),
        StepKind::Tower(tower) => Some(context.model.progress.towers[*tower].p[2]),
        StepKind::Room(room) => Some(room_pad(context, *room)[2]),
        StepKind::Way { area, .. } => Some(context.game.prog.areas[*area].p[2]),
        StepKind::Sign { sign: Some(sign), .. } => Some(context.game.prog.signs[*sign].p[2]),
        _ => None,
    }
}

pub fn chain_of(context: &ViewContext, plan: Option<&UnlockPlan>, steps: Option<&PlanSteps>) -> Chain {
    let mut chain = Chain::default();
    let (Some(plan), Some(steps)) = (plan, steps) else { return chain };
    for node in plan.nodes.values() {
        match &node.kind {
            StepKind::Level(level) => {
                chain.levels.insert(*level);
                if node.front {
                    chain.frontier.insert(*level);
                }
            }
            StepKind::Gate(gate) if context.gate_shown(*gate) => {
                chain.overlays.insert(format!("g{gate}"));
            }
            StepKind::Sign { sign: Some(sign), .. } if context.sign_on(*sign) => {
                chain.overlays.insert(format!("s{sign}"));
            }
            _ => {}
        }
    }
    for node in plan.nodes.values() {
        if let StepKind::Level(level) = node.kind {
            if !context.hidden(level) {
                chain.points.push(context.game.prog.levels[level].p);
            }
            continue;
        }
        if let Some(p) = step_position(context, node) {
            chain.points.push(p);
        }
    }
    let end_of = |key: &str| plan.nodes.get(key).and_then(|node| step_end(context, node));
    for (from, to) in &plan.edges {
        if let (Some(f), Some(t)) = (end_of(from), end_of(to)) {
            chain.links.push(MapLink { from: f, to: t, kind: LinkKind::Req });
        }
    }
    let mut counts: Vec<(String, usize)> = Vec::new();
    for (key, node) in &plan.nodes {
        let Some(&n) = steps.num.get(key) else { continue };
        if let Some(end) = end_of(key) {
            chain.steps.push(MapStep { at: end, label: n.to_string() });
        }
        if let Some(z) = step_z(context, node) {
            let layer = context.game.map_layer_of(z).to_string();
            match counts.iter_mut().find(|(k, _)| *k == layer) {
                Some(entry) => entry.1 += 1,
                None => counts.push((layer, 1)),
            }
        }
    }
    chain.layers = counts;
    chain
}

/// Steps on a layer other than the selection's get no marker: a row switches to them.
pub fn layer_note(context: &ViewContext, chain: &Chain, z: f64) -> Vec<Block> {
    let own = context.game.map_layer_of(z);
    let map_layers: Vec<&str> = context.game.prog.map.layers.iter().map(|l| l.key.as_str()).collect();
    chain
        .layers
        .iter()
        .filter(|(key, _)| key != own && map_layers.contains(&key.as_str()))
        .map(|(key, count)| {
            let plural = if *count > 1 { "s" } else { "" };
            Block::Line(vec![Inline::Link(format!("{count} step{plural} on {}", layer_name(key)), Action::FitLayer(key.clone()))])
        })
        .collect()
}

// ---- why ----

/// A level's way-in gates that fog does not hide.
pub fn way_in(context: &ViewContext, level: usize) -> Vec<usize> {
    context.model.progress.way_in[level].as_deref().unwrap_or(&[]).iter().copied().filter(|&g| context.gate_shown(g)).collect()
}

fn gate_area_suffix(context: &ViewContext, freezer: usize) -> String {
    match context.model.gate_area(freezer) {
        Some(area) => format!(" · {area}"),
        None => String::new(),
    }
}

fn gate_text(context: &ViewContext, level: usize, gates: &[usize]) -> String {
    if gates.is_empty() {
        return String::new();
    }
    let game = &context.game;
    if let Some(ice) = context.ice_of[level] {
        if gates.contains(&ice) {
            return format!("in a {}{}", freezer_noun(game, ice), gate_area_suffix(context, ice));
        }
    }
    let empty = Vec::new();
    let needed = context.model.progress.way_in_all.get(&level).unwrap_or(&empty);
    if gates.len() > 1 && gates.iter().all(|g| needed.contains(g)) {
        return format!("behind all {} {}", gates.len(), freezers_noun(game, gates));
    }
    if gates.len() > 1 {
        return format!("behind one of {} {}", gates.len(), freezers_noun(game, gates));
    }
    format!("behind {}{}", freezer_noun(game, gates[0]), gate_area_suffix(context, gates[0]))
}

fn own_gates_text(context: &ViewContext, level: usize) -> String {
    let bumped = &context.model.progress.behind[level];
    let shown: Vec<usize> = bumped.iter().copied().filter(|&g| context.gate_shown(g)).collect();
    if shown.is_empty() || shown.len() < bumped.len() {
        return String::new();
    }
    if !shown.iter().all(|&g| context.game.prog.freezers[g].req.contains(&level)) {
        return String::new();
    }
    if shown.len() > 1 {
        return format!("only behind {} it unlocks", freezers_noun(&context.game, &shown));
    }
    format!("only behind a {} it unlocks{}", freezer_noun(&context.game, shown[0]), gate_area_suffix(context, shown[0]))
}

pub struct WhyParts {
    pub gate: String,
    pub layer: String,
    pub none: bool,
    pub sky_entry: bool,
    pub from_sky: bool,
    pub own_gates: String,
}

fn access_step(layer: &str) -> PlanStep {
    PlanStep { kind: StepKind::Access(layer.to_string()), front: false, alt: None }
}

pub fn why_parts(context: &ViewContext, level: usize) -> WhyParts {
    let progress = &context.model.progress;
    let layer = progress.access[level].as_deref();
    let mut layer_text = String::new();
    if let Some(layer) = layer {
        if context.model.step_shown(&access_step(layer)) {
            layer_text = format!("needs {}", way_to(layer));
        }
    }
    let sky_entry = context.game.prog.levels[level].drop.is_some();
    let from_sky = sky_entry && context.model.step_shown(&access_step("sky"));
    WhyParts {
        gate: gate_text(context, level, &way_in(context, level)),
        layer: layer_text,
        none: progress.way_in[level].as_ref().map_or(true, |g| g.is_empty()) && layer.is_none(),
        sky_entry,
        from_sky,
        own_gates: own_gates_text(context, level),
    }
}

/// Why the level table does not reach a level, in one line.
pub fn why_text(context: &ViewContext, level: usize) -> String {
    let parts = why_parts(context, level);
    let text: Vec<&str> = [parts.gate.as_str(), parts.layer.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    if !text.is_empty() {
        return text.join(" · ");
    }
    if !parts.none {
        return "not reachable from where you have been".to_string();
    }
    if parts.from_sky {
        return format!("from {}", layer_name("sky"));
    }
    if parts.sky_entry {
        return "not reachable from where you have been".to_string();
    }
    if !parts.own_gates.is_empty() {
        return parts.own_gates;
    }
    "no known route".to_string()
}

// ---- route ----

pub struct RouteSection {
    pub blocks: Vec<Block>,
    pub links: Vec<MapLink>,
    pub levels: Vec<usize>,
    pub overlays: Vec<String>,
    pub steps: Vec<MapStep>,
    pub frontier: HashSet<usize>,
    pub points: Vec<Position>,
}

pub fn layer_hubs() -> HashMap<String, Position> {
    HashMap::from([("ground".to_string(), [80.0, 71.0, 0.0]), ("sky".to_string(), [80.0, 72.0, 33.0]), ("underworld".to_string(), [80.0, 68.0, -21.0])])
}

fn need_shown(context: &ViewContext, need: &RouteNeed) -> bool {
    match need {
        RouteNeed::Level { level } => !context.hidden(*level),
        RouteNeed::Sign { sign } => context.sign_on(*sign),
    }
}

fn level_link(context: &ViewContext, level: usize) -> Inline {
    if context.name_hidden(level) {
        return level_name_inline(context, level);
    }
    Inline::Link(context.game.prog.levels[level].n.clone(), Action::Open(PanelKey::Level(level)))
}

fn stop_line(context: &ViewContext, stop: &ChainStop) -> Vec<Inline> {
    match stop {
        ChainStop::Unknown(level) => vec![Inline::text("Stops at "), level_link(context, *level), Inline::text(": unknown")],
        ChainStop::Cycle(level) => vec![Inline::text("Stops at "), level_link(context, *level), Inline::text(": it needs itself")],
        ChainStop::Sign(sign) => {
            let pid = context.game.prog.signs[*sign].pid;
            vec![Inline::text("Stops at "), Inline::Link(format!("Sign {pid}"), Action::Open(PanelKey::Sign(*sign)))]
        }
        ChainStop::Freezer(freezer) => {
            let label = capitalized(freezer_noun(&context.game, *freezer));
            let pid = context.game.prog.freezers[*freezer].pid;
            vec![Inline::text("Stops at "), Inline::Link(format!("{label} {pid}"), Action::Open(PanelKey::Gate(*freezer))), Inline::text(": nothing opens it")]
        }
    }
}

fn end_position(context: &ViewContext, end: &ChainEnd) -> Position {
    match end {
        ChainEnd::Level(level) => context.game.prog.levels[*level].p,
        ChainEnd::At(p) => *p,
    }
}

fn end_link(end: &ChainEnd) -> LinkEnd {
    match end {
        ChainEnd::Level(level) => LinkEnd::Level(*level),
        ChainEnd::At(p) => LinkEnd::At(*p),
    }
}

fn other_layers(context: &ViewContext, chain: &NeedChain, points: &[Position], z: f64) -> Vec<Block> {
    let own = context.game.map_layer_of(z);
    let mut blocks = Vec::new();
    for layer in ["ground", "sky", "underworld"] {
        let on_layer = points.iter().any(|p| context.game.map_layer_of(p[2]) == layer);
        let can_show = context.game.prog.map.layers.iter().any(|l| l.key == layer);
        if on_layer && can_show && layer != own {
            let lead = if chain.drops.iter().any(|at| context.game.map_layer_of(at[2]) == layer) { "Drop through a hole on " } else { "Route continues on " };
            blocks.push(Block::Line(vec![Inline::muted(lead), Inline::Link(layer_name(layer), Action::FitLayer(layer.to_string()))]));
        }
    }
    blocks
}

/// The route section of what a panel at height `z` asks for; `full` follows the whole chain behind the targets.
pub fn route_section(context: &ViewContext, z: f64, targets: &[ChainTarget], full: bool) -> RouteSection {
    let shown_fn = |need: &RouteNeed| need_shown(context, need);
    let all_fn = |_: &RouteNeed| true;
    let tower_fn = |tower: usize| !context.model.tower_hidden[tower];
    let tower_all = |_: usize| true;
    let drop_fn = |at: &Position| context.model.shown_at(Some(context.game.map_layer_of(at[2])), at);
    let drop_all = |_: &Position| true;
    let world = if full {
        ChainWorld { hubs: layer_hubs(), shown: &all_fn, tower_shown: &tower_all, drop_shown: &drop_all, all_options: true }
    } else {
        ChainWorld { hubs: layer_hubs(), shown: &shown_fn, tower_shown: &tower_fn, drop_shown: &drop_fn, all_options: false }
    };
    let nothing_met = NeedsView { level_solved: vec![false; context.game.prog.levels.len()], sign_read: HashSet::new() };
    let view = if full { &nothing_met } else { &context.model.progress.needs_view };
    let chain = need_chain(&context.game, &world, view, targets);
    section_of(context, z, chain)
}

fn section_of(context: &ViewContext, z: f64, chain: NeedChain) -> RouteSection {
    let mut blocks = Vec::new();
    if !chain.stops.is_empty() {
        let mut lines = vec![vec![Inline::text("Broken route.")]];
        for stop in &chain.stops {
            lines.push(stop_line(context, stop));
        }
        blocks.push(Block::Error(lines));
    }
    let mut points: Vec<Position> = chain.edges.iter().flat_map(|edge| [end_position(context, &edge.from), end_position(context, &edge.to)]).collect();
    points.extend(chain.drops.iter().copied());
    blocks.extend(other_layers(context, &chain, &points, z));
    let links = chain.edges.iter().map(|edge| MapLink { from: end_link(&edge.from), to: end_link(&edge.to), kind: if edge.met { LinkKind::Met } else { LinkKind::Req } }).collect();
    let mut overlays: Vec<String> = chain.freezers.iter().map(|f| format!("g{f}")).collect();
    overlays.extend(chain.signs.iter().map(|s| format!("s{s}")));
    let steps = chain.drops.iter().map(|at| MapStep { at: LinkEnd::At(*at), label: "v".to_string() }).collect();
    let mut frontier = HashSet::new();
    for stop in &chain.stops {
        match stop {
            ChainStop::Unknown(level) | ChainStop::Cycle(level) => {
                frontier.insert(*level);
            }
            _ => {}
        }
    }
    RouteSection { blocks, links, levels: chain.levels.clone(), overlays, steps, frontier, points }
}

/// The links at the foot of a panel.
pub fn panel_foot(wiki_url: Option<String>) -> Block {
    let mut links = Vec::new();
    if let Some(url) = wiki_url {
        links.push(("WikiTactics".to_string(), Action::OpenUrl(url)));
    }
    Block::Foot(links)
}

/// The WikiTactics page of a level, by its name.
pub fn wiki_tactics_url(level_name: &str) -> Option<String> {
    const LIST: &str = include_str!("../../../assets/wikitactics.txt");
    const SITE: &str = "https://sinkingstar.wikitactics.com/areas/";
    for line in LIST.lines() {
        let mut parts = line.trim().split(',');
        let (Some(level), Some(area), Some(anchor)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if level == level_name && !area.is_empty() && !anchor.is_empty() {
            return Some(format!("{SITE}{area}/#{anchor}"));
        }
    }
    None
}

/// A level's name as the tooltips and rows show it.
pub fn level_name_text_of(context: &ViewContext, level: usize) -> String {
    level_name_text(&context.model.name_hidden, &context.game, level)
}

pub fn list_role(context: &ViewContext, kind: char, id: usize) -> Option<Role> {
    role_for(context.goal_roles(), kind, id)
}
