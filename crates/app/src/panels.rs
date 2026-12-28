//! The panels of a level, a tower, a Freezer and a sign: their text as a PanelDoc and what the map highlights for them
//!.

use std::collections::HashSet;

use sinking_star_tracker_core::data::{Position, ProgressLevel, RouteNeed};
use sinking_star_tracker_core::model::achievements::achievement_name;
use sinking_star_tracker_core::model::goal_roles::role_for;
use sinking_star_tracker_core::model::names::{capitalized, freezer_noun, freezers_noun};
use sinking_star_tracker_core::model::need_chain::ChainTarget;
use sinking_star_tracker_core::model::progress::state_label;
use sinking_star_tracker_core::model::requirements::StepKind;
use sinking_star_tracker_core::model::towers::{tower_level_count, TowerProgress};
use sinking_star_tracker_core::model::unlocking::{LevelState, SignRule, SignState};
use sinking_star_tracker_core::model::{unlock_plan, PlanRoot};

use crate::chips::*;
use crate::context::ViewContext;
use crate::doc::{unique_links, Block, Chip, Inline, LinkEnd, LinkKind, MapLink, PanelDoc, PanelHead, Selection, Tone};
use crate::icons::Icon;
use crate::state::PanelKey;

pub struct PanelOutput {
    pub doc: PanelDoc,
    pub selection: Selection,
    /// The points the panel's chain frames, per layer note.
    pub chain_points: Vec<Position>,
}

pub fn build_panel(context: &ViewContext, key: PanelKey) -> Option<PanelOutput> {
    match key {
        PanelKey::Level(i) => (i < context.game.prog.levels.len()).then(|| level_panel(context, i)),
        PanelKey::Tower(i) => (i < context.model.progress.towers.len()).then(|| tower_panel(context, i)),
        PanelKey::Gate(i) => (i < context.game.prog.freezers.len()).then(|| gate_panel(context, i)),
        PanelKey::Sign(i) => (i < context.game.prog.signs.len()).then(|| sign_panel(context, i)),
    }
}

fn link(from: LinkEnd, to: LinkEnd, kind: LinkKind) -> MapLink {
    MapLink { from, to, kind }
}

fn gating_levels(level: &ProgressLevel) -> Vec<usize> {
    if level.en.unwrap_or(0) != 0 {
        return Vec::new();
    }
    level.req.clone()
}

fn state_chips(context: &ViewContext, level: usize) -> Block {
    let data = &context.game.prog.levels[level];
    let state = context.state(level);
    let mut chips = Vec::new();
    let mut chip = Chip::text(state_label(context.model.progress.reach_known, state));
    if state == LevelState::Blocked {
        chip = chip.tip(APPROX_TIP);
    }
    if state == LevelState::Solved {
        chip = chip.tone(Tone::Done);
    }
    chips.push(Inline::Chip(chip));
    if state != LevelState::Solved {
        if let Some(role) = role_chip(context, list_role(context, 'l', level)) {
            chips.push(Inline::Chip(role));
        }
    }
    if let Some(a) = &data.a {
        chips.push(Inline::Chip(Chip::text(achievement_name(a))));
    }
    Block::Line(chips)
}

fn freezer_blocks(context: &ViewContext, ice: usize) -> Vec<Block> {
    let freezer = &context.game.prog.freezers[ice];
    let noun = freezer_noun(&context.game, ice);
    let mut blocks = vec![Block::Head(format!("In a {noun}")), Block::Line(vec![Inline::Chip(gate_chip(context, ice, true))])];
    if context.model.progress.gate_open[ice] {
        blocks.push(Block::Muted(format!("{} open", capitalized(noun))));
        return blocks;
    }
    let mode = gate_mode(freezer);
    let with_mode = if mode.is_empty() { String::new() } else { format!(" {mode}") };
    blocks.push(Block::SubHead(format!("Opens with{with_mode}")));
    blocks.push(Block::Line(opens_chips(context, freezer).into_iter().map(Inline::Chip).collect()));
    blocks
}

fn behind_gates_blocks(context: &ViewContext, behind: &[usize], gate_ids: &[usize]) -> Vec<Block> {
    if gate_ids.is_empty() {
        return Vec::new();
    }
    let mut noun = freezer_noun(&context.game, gate_ids[0]).to_string();
    if gate_ids.len() > 1 {
        noun = format!("{} (any one)", freezers_noun(&context.game, gate_ids));
    }
    let lead = if behind.len() > gate_ids.len() { "Or behind" } else { "Behind" };
    let mut blocks = vec![Block::Head(format!("{lead} {noun}"))];
    for &g in gate_ids {
        let freezer = &context.game.prog.freezers[g];
        let mode = gate_mode(freezer);
        let label = format!("{}{}", capitalized(freezer_noun(&context.game, g)), gate_place_suffix(context, g));
        let mut line = vec![Inline::Link(label, crate::state::Action::Open(PanelKey::Gate(g)))];
        if !mode.is_empty() {
            line.push(Inline::muted(format!(" · {mode}")));
        }
        blocks.push(Block::Line(line));
        blocks.push(Block::Line(opens_chips(context, freezer).into_iter().map(Inline::Chip).collect()));
    }
    blocks
}

fn why_block(context: &ViewContext, level: usize, behind: &[usize], ice: Option<usize>) -> Option<Block> {
    let held_by_gate = ice.is_some_and(|ice| context.model.progress.behind[level].contains(&ice));
    if !behind.is_empty() || held_by_gate {
        return None;
    }
    let text = why_text(context, level);
    if text.is_empty() {
        return None;
    }
    Some(Block::Muted(capitalized(&text)))
}

struct TowerSection {
    blocks: Vec<Block>,
    tower_index: Option<usize>,
    tower: Option<TowerProgress>,
}

fn tower_section(context: &ViewContext, level: usize) -> TowerSection {
    let progress = &context.model.progress;
    let tower_index = context.tower_of(level);
    let tower = tower_index.filter(|&t| !context.model.tower_hidden[t]).map(|t| progress.towers[t].clone());
    let mut blocks = Vec::new();
    if let (Some(t), Some(index)) = (&tower, tower_index) {
        let shown = t.normal.iter().filter(|&&l| !context.hidden(l)).count();
        let count = if t.active { "activated".to_string() } else { tower_level_count(t, shown) };
        let mut head = "Tower".to_string();
        if context.game.prog.levels[level].d.unwrap_or(0) != 0 {
            head.push_str(" · dropdown");
        }
        blocks.push(Block::Head(head));
        blocks.push(Block::Line(vec![Inline::Chip(Chip::text(tower_label(t)).icon(tower_emblem(t)).note(format!(" · {count}")).opens(PanelKey::Tower(index)))]));
    }
    // the other towers this level brings closer to done
    let mut counts: Vec<(usize, usize)> = progress.needed[level].as_ref().map(|n| n.towers.clone()).unwrap_or_default().into_iter().filter(|(t, _)| Some(*t) != tower_index && !context.model.tower_hidden[*t]).collect();
    counts.sort_by_key(|(_, left)| *left);
    if !counts.is_empty() {
        blocks.push(Block::Head("Counts toward".to_string()));
        let chips = counts
            .iter()
            .map(|&(t, left)| {
                let counted = &progress.towers[t];
                Inline::Chip(Chip::text(tower_label(counted)).icon(tower_emblem(counted)).note(format!(" · {left} to go")).opens(PanelKey::Tower(t)))
            })
            .collect();
        blocks.push(Block::Line(chips));
    }
    TowerSection { blocks, tower_index, tower }
}

fn requires_blocks(context: &ViewContext, level: &ProgressLevel) -> Vec<Block> {
    let required = gating_levels(level);
    if required.is_empty() {
        return Vec::new();
    }
    let any_of = if level.or.unwrap_or(0) != 0 && required.len() > 1 { " any of" } else { "" };
    vec![Block::Head(format!("Requires{any_of}")), Block::Line(pick(context, &required).into_iter().map(Inline::Chip).collect())]
}

fn need_inline(context: &ViewContext, need: &RouteNeed) -> Inline {
    match need {
        RouteNeed::Level { level } => Inline::Chip(pick_chip(context, *level)),
        RouteNeed::Sign { sign } => {
            if !context.sign_on(*sign) {
                return Inline::muted("A Sign under fog");
            }
            let data = &context.game.prog.signs[*sign];
            Inline::Chip(sign_chip(context, data.pid, &SignRule::from(data)))
        }
    }
}

fn also_needs_blocks(context: &ViewContext, level: &ProgressLevel) -> Vec<Block> {
    let Some(needs) = &level.needs else { return Vec::new() };
    let required = gating_levels(level);
    let in_game_data = |need: &RouteNeed| matches!(need, RouteNeed::Level { level } if required.contains(level));
    let groups: Vec<&Vec<RouteNeed>> = needs.iter().filter(|group| !group.iter().all(in_game_data)).collect();
    if groups.is_empty() {
        return Vec::new();
    }
    let mut blocks = vec![Block::Head("Also needs".to_string())];
    for group in groups {
        let mut line = Vec::new();
        if group.len() > 1 {
            line.push(Inline::muted("any of "));
        }
        line.extend(group.iter().map(|need| need_inline(context, need)));
        blocks.push(Block::Line(line));
    }
    blocks
}

fn gates_unlocked_by(context: &ViewContext, level: usize) -> Vec<usize> {
    context.game.prog.freezers.iter().enumerate().filter(|(i, f)| f.req.contains(&level) && context.gate_shown(*i)).map(|(i, _)| i).collect()
}

fn level_head(context: &ViewContext, level: usize) -> PanelHead {
    let data = &context.game.prog.levels[level];
    let (pad, _) = level_pad(context, level);
    PanelHead { icon: pad, title: vec![level_name_inline(context, level)], place: area_place(context, context.area_of(level), data.area_near.unwrap_or(0) != 0) }
}

pub fn level_panel(context: &ViewContext, level: usize) -> PanelOutput {
    let game = &context.game;
    let progress = &context.model.progress;
    let data = &game.prog.levels[level];
    let state = context.state(level);
    let blocked = state == LevelState::Blocked;
    let mut blocks = vec![state_chips(context, level)];
    let ice = context.ice_of[level];
    if let Some(ice) = ice {
        blocks.extend(freezer_blocks(context, ice));
    }
    // the unlock path
    let plan = if state == LevelState::Locked || blocked { unlock_plan(&progress.plans, PlanRoot::Level, level) } else { None };
    let steps = plan.as_ref().map(|p| steps_of(context, p));
    let chain = chain_of(context, plan.as_ref(), steps.as_ref());
    blocks.extend(path_blocks(context, plan.as_ref(), true, steps.as_ref()));
    blocks.extend(layer_note(context, &chain, data.p[2]));
    let mut named = HashSet::new();
    if let (Some(plan), Some(steps)) = (&plan, &steps) {
        for (key, node) in &plan.nodes {
            if let StepKind::Gate(g) = node.kind {
                if steps.num.contains_key(key) {
                    named.insert(g);
                }
            }
        }
    }
    let behind: Vec<usize> = if blocked { way_in(context, level).into_iter().filter(|&g| Some(g) != ice).collect() } else { Vec::new() };
    let gate_ids: Vec<usize> = behind.iter().copied().filter(|g| !named.contains(g)).collect();
    blocks.extend(behind_gates_blocks(context, &behind, &gate_ids));
    if blocked {
        blocks.extend(why_block(context, level, &behind, ice));
    }
    blocks.extend(requires_blocks(context, data));
    blocks.extend(also_needs_blocks(context, data));
    let unlocked_gates = gates_unlocked_by(context, level);
    let unlocks = &game.unlocks[level];
    if !unlocks.is_empty() || !unlocked_gates.is_empty() {
        blocks.push(Block::Head("Unlocks".to_string()));
        let mut chips: Vec<Inline> = pick(context, unlocks).into_iter().map(Inline::Chip).collect();
        chips.extend(unlocked_gates.iter().map(|&g| Inline::Chip(gate_chip(context, g, false))));
        blocks.push(Block::Line(chips));
    }
    let tower = tower_section(context, level);
    blocks.extend(tower.blocks.clone());
    let route = route_section(context, data.p[2], &[ChainTarget::Level(level)], context.full_chain);
    blocks.extend(route.blocks.clone());
    if !context.name_hidden(level) {
        blocks.push(panel_foot(wiki_tactics_url(&data.n)));
    }
    let doc = PanelDoc { key: PanelKey::Level(level), head: level_head(context, level), blocks };

    let required = gating_levels(data);
    let gate_levels: Vec<usize> = gate_ids.iter().flat_map(|&g| game.prog.freezers[g].req.clone()).collect();
    let selection = if context.full_chain {
        let mut levels: HashSet<usize> = route.levels.iter().copied().collect();
        levels.insert(level);
        let mut points = vec![data.p];
        points.extend(route.points.iter().copied());
        Selection {
            levels,
            focus: Some(level),
            frontier: route.frontier.clone(),
            overlays: route.overlays.iter().cloned().collect(),
            tower: None,
            exact: false,
            z: Some(data.p[2]),
            points,
            links: unique_links(route.links.clone()),
            steps: route.steps.clone(),
        }
    } else {
        let mut links: Vec<MapLink> = route.links.clone();
        links.extend(required.iter().map(|&r| link(LinkEnd::Level(r), LinkEnd::Level(level), LinkKind::Req)));
        links.extend(unlocks.iter().map(|&u| link(LinkEnd::Level(level), LinkEnd::Level(u), LinkKind::Unl)));
        if let Some(t) = &tower.tower {
            links.push(link(LinkEnd::Level(level), LinkEnd::At(t.p), LinkKind::Unl));
        }
        links.extend(unlocked_gates.iter().map(|&g| link(LinkEnd::Level(level), LinkEnd::At(game.prog.freezers[g].p), LinkKind::Unl)));
        for &g in &gate_ids {
            let f = &game.prog.freezers[g];
            links.push(link(LinkEnd::At(f.p), LinkEnd::Level(level), LinkKind::Req));
            links.extend(f.req.iter().map(|&r| link(LinkEnd::Level(r), LinkEnd::At(f.p), LinkKind::Req)));
        }
        links.extend(chain.links.iter().copied());
        let mut levels: HashSet<usize> = HashSet::from([level]);
        levels.extend(required.iter().copied());
        levels.extend(unlocks.iter().copied());
        levels.extend(gate_levels.iter().copied());
        levels.extend(chain.levels.iter().copied());
        levels.extend(route.levels.iter().copied());
        let mut overlays: HashSet<String> = chain.overlays.clone();
        overlays.extend(route.overlays.iter().cloned());
        overlays.extend(unlocked_gates.iter().map(|g| format!("g{g}")));
        let mut points = vec![data.p];
        let mut framed = required.clone();
        framed.extend(unlocks.iter().copied());
        points.extend(points_of(context, &framed));
        if let Some(t) = &tower.tower {
            points.push(t.p);
        }
        points.extend(gate_ids.iter().map(|&g| game.prog.freezers[g].p));
        points.extend(unlocked_gates.iter().map(|&g| game.prog.freezers[g].p));
        points.extend(chain.points.iter().copied());
        let mut steps = chain.steps.clone();
        steps.extend(route.steps.clone());
        Selection {
            levels,
            focus: Some(level),
            frontier: chain.frontier.clone(),
            overlays,
            tower: tower.tower.as_ref().and(tower.tower_index),
            exact: false,
            z: Some(data.p[2]),
            points,
            links: unique_links(links),
            steps,
        }
    };
    PanelOutput { doc, selection, chain_points: chain.points }
}

fn column_block(context: &ViewContext, levels: &[usize], needed: usize) -> Block {
    let unsolved: Vec<usize> = levels.iter().copied().filter(|&l| context.state(l) != LevelState::Solved).collect();
    let solved: Vec<usize> = levels.iter().copied().filter(|&l| context.state(l) == LevelState::Solved).collect();
    let rows: Vec<usize> = unsolved.into_iter().chain(solved).collect();
    let line_at = (needed > 0 && needed <= rows.len()).then(|| rows.len() - needed);
    Block::Column { rows: rows.iter().map(|&l| pick_chip(context, l)).collect(), line_at }
}

pub fn tower_panel(context: &ViewContext, tower_index: usize) -> PanelOutput {
    let progress = &context.model.progress;
    let tower = &progress.towers[tower_index];
    let shown_normal: Vec<usize> = tower.normal.iter().copied().filter(|&l| !context.hidden(l)).collect();
    let todo: Vec<usize> = shown_normal.iter().copied().filter(|&l| context.state(l) != LevelState::Solved).collect();
    let dropdowns: Vec<usize> = tower.drop.iter().copied().filter(|&l| !context.hidden(l)).collect();
    let unsolved_drop: Vec<usize> = dropdowns.iter().copied().filter(|&l| context.state(l) != LevelState::Solved).collect();
    let mut blocks = Vec::new();
    let total = if shown_normal.len() < tower.normal.len() { shown_normal.len() } else { tower.req };
    blocks.push(Block::Progress { done: tower.solved_normal, total, text: tower_level_count(tower, shown_normal.len()) });
    let mut chips = Vec::new();
    if tower.active {
        chips.push(Inline::Chip(Chip::text("Activated").tone(Tone::Good)));
    }
    if tower.gold {
        chips.push(Inline::Chip(Chip::text("Gold").tone(Tone::Warn)));
    }
    if !chips.is_empty() {
        blocks.push(Block::Line(chips));
    }
    let plan = if tower.active { None } else { unlock_plan(&progress.plans, PlanRoot::Tower, tower_index) };
    let steps = plan.as_ref().map(|p| steps_of(context, p));
    let chain = chain_of(context, plan.as_ref(), steps.as_ref());
    blocks.extend(path_blocks(context, plan.as_ref(), false, steps.as_ref()));
    blocks.extend(layer_note(context, &chain, tower.p[2]));
    blocks.push(Block::Head("Levels".to_string()));
    blocks.push(column_block(context, &shown_normal, tower.req));
    if !dropdowns.is_empty() {
        blocks.push(Block::Head("Dropdowns".to_string()));
        blocks.push(column_block(context, &dropdowns, 0));
    }
    let targets: Vec<ChainTarget> = todo.iter().map(|&l| ChainTarget::Level(l)).collect();
    let route = route_section(context, tower.p[2], &targets, false);
    blocks.extend(route.blocks.clone());
    blocks.push(panel_foot(None));
    let doc = PanelDoc { key: PanelKey::Tower(tower_index), head: PanelHead { icon: tower_emblem(tower), title: vec![Inline::text(tower_label(tower))], place: Vec::new() }, blocks };

    let mut links = route.links.clone();
    links.extend(todo.iter().map(|&l| link(LinkEnd::At(tower.p), LinkEnd::Level(l), LinkKind::Req)));
    links.extend(unsolved_drop.iter().map(|&l| link(LinkEnd::At(tower.p), LinkEnd::Level(l), LinkKind::Unl)));
    links.extend(chain.links.iter().copied().filter(|l| !matches!(l.to, LinkEnd::At(p) if p == tower.p)));
    let mut unsolved = todo.clone();
    unsolved.extend(unsolved_drop.iter().copied());
    let framed: Vec<usize> = if unsolved.is_empty() { shown_normal.iter().chain(dropdowns.iter()).copied().collect() } else { unsolved };
    let mut levels: HashSet<usize> = shown_normal.iter().chain(dropdowns.iter()).copied().collect();
    levels.extend(chain.levels.iter().copied());
    levels.extend(route.levels.iter().copied());
    let mut overlays = chain.overlays.clone();
    overlays.extend(route.overlays.iter().cloned());
    let mut points = vec![tower.p];
    points.extend(points_of(context, &framed));
    points.extend(chain.points.iter().copied());
    let mut steps = chain.steps.clone();
    steps.extend(route.steps.clone());
    let selection = Selection { levels, focus: None, frontier: chain.frontier.clone(), overlays, tower: Some(tower_index), exact: true, z: Some(tower.p[2]), points, links: unique_links(links), steps };
    PanelOutput { doc, selection, chain_points: chain.points }
}

pub fn gate_panel(context: &ViewContext, freezer_index: usize) -> PanelOutput {
    let game = &context.game;
    let progress = &context.model.progress;
    let freezer = &game.prog.freezers[freezer_index];
    let is_open = progress.gate_open[freezer_index];
    let mode = gate_mode(freezer);
    let label = capitalized(freezer_noun(game, freezer_index));
    let mut place = area_place(context, context.model.area_index_at(&freezer.p), false);
    if place.is_empty() {
        let text = context.model.gate_place(freezer_index);
        if !text.is_empty() {
            place.push(Inline::text(text));
        }
    }
    let mut blocks = Vec::new();
    let mut chips = vec![Inline::Chip(Chip::text(if is_open { "Open" } else { "Closed" }).tone(if is_open { Tone::Good } else { Tone::Plain }))];
    if let Some(role) = role_chip(context, role_for(context.goal_roles(), 'g', freezer_index)) {
        chips.push(Inline::Chip(role));
    }
    blocks.push(Block::Line(chips));
    blocks.push(Block::Muted(format!("ID {}", freezer.pid)));
    let with_mode = if mode.is_empty() { String::new() } else { format!(" {mode}") };
    blocks.push(Block::Head(format!("Opens with{with_mode}")));
    blocks.push(Block::Line(opens_chips(context, freezer).into_iter().map(Inline::Chip).collect()));
    let leads_all: Vec<usize> = if is_open { Vec::new() } else { progress.leads[freezer_index].clone() };
    let leads: Vec<usize> = leads_all.iter().copied().filter(|&l| !context.hidden(l)).collect();
    let plan = if is_open { None } else { unlock_plan(&progress.plans, PlanRoot::Gate, freezer_index) };
    let steps = plan.as_ref().map(|p| steps_of(context, p));
    let chain = chain_of(context, plan.as_ref(), steps.as_ref());
    blocks.extend(path_blocks(context, plan.as_ref(), false, steps.as_ref()));
    blocks.extend(layer_note(context, &chain, freezer.p[2]));
    if !leads_all.is_empty() {
        blocks.push(Block::Head("Leads to".to_string()));
        if !leads.is_empty() {
            blocks.push(Block::Line(pick(context, &leads).into_iter().map(Inline::Chip).collect()));
        }
        if leads.len() < leads_all.len() {
            blocks.push(Block::Muted("and more under fog".to_string()));
        }
    }
    let route = route_section(context, freezer.p[2], &[ChainTarget::Freezer(freezer_index)], false);
    blocks.extend(route.blocks.clone());
    blocks.push(panel_foot(None));
    let doc = PanelDoc { key: PanelKey::Gate(freezer_index), head: PanelHead { icon: freezer_icon(context, freezer_index), title: vec![Inline::text(label)], place }, blocks };

    let signs_shown: Vec<usize> = freezer.signs.as_deref().unwrap_or(&[]).iter().filter_map(|s| game.sign_index.get(&s.pid).copied()).filter(|&s| context.sign_on(s)).collect();
    let mut links = route.links.clone();
    links.extend(freezer.req.iter().map(|&r| link(LinkEnd::Level(r), LinkEnd::At(freezer.p), LinkKind::Req)));
    links.extend(signs_shown.iter().map(|&s| link(LinkEnd::At(game.prog.signs[s].p), LinkEnd::At(freezer.p), LinkKind::Req)));
    links.extend(leads.iter().map(|&l| link(LinkEnd::At(freezer.p), LinkEnd::Level(l), LinkKind::Unl)));
    links.extend(chain.links.iter().copied());
    let mut levels: HashSet<usize> = freezer.req.iter().chain(leads.iter()).copied().collect();
    levels.extend(chain.levels.iter().copied());
    levels.extend(route.levels.iter().copied());
    let mut overlays: HashSet<String> = HashSet::from([format!("g{freezer_index}")]);
    overlays.extend(signs_shown.iter().map(|s| format!("s{s}")));
    overlays.extend(chain.overlays.iter().cloned());
    overlays.extend(route.overlays.iter().cloned());
    let mut points = vec![freezer.p];
    let mut framed = freezer.req.clone();
    framed.extend(leads.iter().copied());
    points.extend(points_of(context, &framed));
    points.extend(signs_shown.iter().map(|&s| game.prog.signs[s].p));
    points.extend(chain.points.iter().copied());
    let mut steps = chain.steps.clone();
    steps.extend(route.steps.clone());
    let selection = Selection { levels, focus: None, frontier: chain.frontier.clone(), overlays, tower: None, exact: false, z: Some(freezer.p[2]), points, links: unique_links(links), steps };
    PanelOutput { doc, selection, chain_points: chain.points }
}

pub fn sign_panel(context: &ViewContext, sign_index: usize) -> PanelOutput {
    let game = &context.game;
    let progress = &context.model.progress;
    let sign = &game.prog.signs[sign_index];
    let state = progress.sign_state(sign);
    let gate_ids: Vec<usize> = sign.gates.iter().copied().filter(|&g| context.gate_shown(g)).collect();
    let tower_index = sign.tower.filter(|&t| t < progress.towers.len() && !context.model.tower_hidden[t]);
    let place = area_place(context, context.model.area_index_at(&sign.p), false);
    let mut blocks = Vec::new();
    let (status, tone) = match state {
        SignState::Read => ("Read", Tone::Good),
        SignState::Ready => ("Ready to read", Tone::Warn),
        SignState::Unmet => ("Not yet", Tone::Plain),
    };
    blocks.push(Block::Line(vec![Inline::Chip(Chip::text(status).tone(tone))]));
    blocks.push(Block::Head("Needs".to_string()));
    blocks.push(Block::Line(vec![Inline::text(sign_need(context, &SignRule::from(sign)))]));
    if let Some(t) = tower_index {
        let tower = &progress.towers[t];
        blocks.push(Block::Line(vec![Inline::Chip(Chip::text(tower_label(tower)).icon(tower_emblem(tower)).opens(PanelKey::Tower(t)))]));
    }
    let plan = if state == SignState::Unmet { unlock_plan(&progress.plans, PlanRoot::Sign, sign_index) } else { None };
    let steps = plan.as_ref().map(|p| steps_of(context, p));
    let chain = chain_of(context, plan.as_ref(), steps.as_ref());
    blocks.extend(path_blocks(context, plan.as_ref(), false, steps.as_ref()));
    blocks.extend(layer_note(context, &chain, sign.p[2]));
    if !gate_ids.is_empty() {
        blocks.push(Block::Head("Opens".to_string()));
        blocks.push(Block::Line(gate_ids.iter().map(|&g| Inline::Chip(gate_chip(context, g, false))).collect()));
        if gate_ids.len() < sign.gates.len() {
            blocks.push(Block::Muted("and more under fog".to_string()));
        }
    }
    let route = route_section(context, sign.p[2], &[ChainTarget::Sign(sign_index)], false);
    blocks.extend(route.blocks.clone());
    blocks.push(panel_foot(None));
    let doc = PanelDoc { key: PanelKey::Sign(sign_index), head: PanelHead { icon: Icon::Sign, title: vec![Inline::text("Sign")], place }, blocks };

    let mut links = route.links.clone();
    links.extend(gate_ids.iter().map(|&g| link(LinkEnd::At(sign.p), LinkEnd::At(game.prog.freezers[g].p), LinkKind::Req)));
    links.extend(chain.links.iter().copied());
    let mut levels: HashSet<usize> = chain.levels.clone();
    levels.extend(route.levels.iter().copied());
    let mut overlays: HashSet<String> = HashSet::from([format!("s{sign_index}")]);
    overlays.extend(gate_ids.iter().map(|g| format!("g{g}")));
    overlays.extend(chain.overlays.iter().cloned());
    overlays.extend(route.overlays.iter().cloned());
    let mut points = vec![sign.p];
    points.extend(gate_ids.iter().map(|&g| game.prog.freezers[g].p));
    points.extend(chain.points.iter().copied());
    let mut steps = chain.steps.clone();
    steps.extend(route.steps.clone());
    let selection = Selection { levels, focus: None, frontier: chain.frontier.clone(), overlays, tower: None, exact: false, z: Some(sign.p[2]), points, links: unique_links(links), steps };
    PanelOutput { doc, selection, chain_points: chain.points }
}
