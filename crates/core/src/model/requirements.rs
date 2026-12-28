//! The requirement graph the plans are worked out over.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use serde::Serialize;

use crate::data::{FreezerSign, RouteNeed};

use super::achievements::{ENDINGS, MARKER_RANKS};
use super::game::Game;
use super::progress::BaseProgress;
use super::route_needs::need_met;
use super::unlocking::{sign_gate_met, SignRule};

/// How a requirement is met: all of its parts, the cheapest one of them, or the cheapest `k` of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RequirementKind {
    And,
    Or,
    K,
}

/// What a plan step stands for: a level (l), Freezer (g), tower (t), gold room (p), the way onto a layer (a), a
/// rank marker (e), a sign rule (s) or a known sky Way (w).
#[derive(Debug, Clone, PartialEq)]
pub enum StepKind {
    Level(usize),
    Gate(usize),
    Tower(usize),
    Room(usize),
    Access(String),
    Marker(String),
    /// A sign rule: the sign's index when the sign is in `signs`, and its rule (with the rule's pid).
    Sign { sign: Option<usize>, pid: u32, rule: SignRule },
    /// A known sky Way: its area's index and the index of the sky tower whose Sign it leads to.
    Way { area: usize, tower: usize },
}

/// A step of a plan; `front` marks a level playable now, `alt` the options an OR requirement still has.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanStep {
    pub kind: StepKind,
    pub front: bool,
    pub alt: Option<usize>,
}

impl PlanStep {
    fn new(kind: StepKind) -> PlanStep {
        PlanStep { kind, front: false, alt: None }
    }

    /// The one-letter type tag of the dump.
    pub fn t(&self) -> &'static str {
        match self.kind {
            StepKind::Level(_) => "l",
            StepKind::Gate(_) => "g",
            StepKind::Tower(_) => "t",
            StepKind::Room(_) => "p",
            StepKind::Access(_) => "a",
            StepKind::Marker(_) => "e",
            StepKind::Sign { .. } => "s",
            StepKind::Way { .. } => "w",
        }
    }
}

/// A requirement is met (nothing to do), a step with parts, or a part with no step of its own.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub keys: Vec<String>,
    pub index: HashMap<String, usize>,
    pub node: Vec<Option<PlanStep>>,
    pub kind: Vec<RequirementKind>,
    pub k: Vec<usize>,
    pub parts: Vec<Vec<usize>>,
    pub met: Vec<bool>,
    /// A step of its own once nothing else gives it a plan.
    pub fallback: Vec<bool>,
}

impl Graph {
    pub fn add(&mut self, key: &str, node: Option<PlanStep>, kind: RequirementKind, parts: Vec<usize>, needed: usize) -> usize {
        let id = self.keys.len();
        self.keys.push(key.to_string());
        self.index.insert(key.to_string(), id);
        self.node.push(node);
        self.kind.push(kind);
        self.k.push(needed);
        self.parts.push(parts);
        self.met.push(false);
        self.fallback.push(false);
        id
    }

    fn step(&mut self, key: &str, kind: StepKind) -> usize {
        self.add(key, Some(PlanStep::new(kind)), RequirementKind::And, Vec::new(), 0)
    }

    pub fn id(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }
}

/// Builds the requirement graph of a campaign's progress.
pub fn requirement_graph(game: &Game, progress: &BaseProgress) -> Graph {
    let prog = &game.prog;
    let levels = &prog.levels;
    let freezers = &prog.freezers;
    let mut graph = Graph::default();

    let level_id: Vec<usize> = (0..levels.len()).map(|i| graph.step(&format!("l{i}"), StepKind::Level(i))).collect();
    let gate_id: Vec<usize> = (0..freezers.len()).map(|i| graph.step(&format!("g{i}"), StepKind::Gate(i))).collect();
    let tower_id: Vec<usize> = (0..progress.towers.len()).map(|i| graph.step(&format!("t{i}"), StepKind::Tower(i))).collect();
    let mut sign_ids: HashMap<String, usize> = HashMap::new();

    // the endings: a rank r is the cheapest of the ways to it or past it
    let mut rank_id: IndexMap<u32, usize> = IndexMap::new();
    let mut ranked: Vec<(u32, usize)> = Vec::new();
    let rank_reached = |rank: u32| progress.sign_ok(&SignRule::of_rank(rank));

    for (rank, name) in ENDINGS {
        if let Some(i) = levels.iter().position(|level| level.a.as_deref() == Some(name)) {
            ranked.push((rank as u32, level_id[i]));
        }
    }

    let mut ranks: Vec<u32> = vec![1, 3, 5];
    for freezer in freezers {
        for sign in freezer.signs.as_deref().unwrap_or(&[]) {
            ranks.push(sign.rank.unwrap_or(0));
        }
    }
    let mut seen_ranks = HashSet::new();
    for rank in ranks {
        if rank == 0 || rank == 255 || !seen_ranks.insert(rank) {
            continue;
        }
        let id = graph.add(&format!("r{rank}"), None, RequirementKind::Or, Vec::new(), 0);
        if rank_reached(rank) {
            graph.met[id] = true;
        }
        rank_id.insert(rank, id);
    }

    let mut access: IndexMap<&str, usize> = IndexMap::new();
    let sky = graph.add("a:sky", Some(PlanStep::new(StepKind::Access("sky".into()))), RequirementKind::And, vec![rank_id[&1]], 0);
    access.insert("sky", sky);
    let underworld = graph.add("a:underworld", Some(PlanStep::new(StepKind::Access("underworld".into()))), RequirementKind::And, vec![sky], 0);
    access.insert("underworld", underworld);
    for (layer, id) in &access {
        if progress.layers_reached.contains(*layer) {
            graph.met[*id] = true;
        }
    }

    for (name, rank, layer) in MARKER_RANKS {
        let id = graph.add(&format!("e:{name}"), Some(PlanStep::new(StepKind::Marker(name.into()))), RequirementKind::And, vec![access[layer]], 0);
        if rank_reached(rank as u32) {
            graph.met[id] = true;
        }
        ranked.push((rank as u32, id));
    }

    for (rank, id) in &rank_id {
        graph.parts[*id] = ranked.iter().filter(|(source_rank, _)| source_rank >= rank).map(|(_, source)| *source).collect();
    }

    // a gold room is found by stepping on its tower's MINOR pad once the tower is active
    let room_id: Vec<usize> = prog
        .gold_rooms
        .iter()
        .enumerate()
        .map(|(ri, room)| {
            let id = graph.step(&format!("p{ri}"), StepKind::Room(ri));
            if progress.tst.get(room.endpoint).is_some_and(|state| state.disc) {
                graph.met[id] = true;
            } else if room.tower < progress.towers.len() {
                graph.parts[id] = vec![tower_id[room.tower]];
            }
            id
        })
        .collect();

    // a sky Way is met once the tower's hub quarter is reached
    let mut way_of_tower: HashMap<usize, usize> = HashMap::new();
    let mut way_of_route: Vec<(usize, usize)> = Vec::new();
    for (ri, route) in prog.pad_routes.iter().enumerate() {
        let (Some(area), Some(tower)) = (route.area, route.tower) else { continue };
        let sign_index = prog.signs.iter().position(|sign| sign.tower == Some(tower) && !sign.is_status() && !sign.gates.is_empty());
        let hub = progress.towers.get(tower).and_then(|t| t.hub);
        let id = graph.step(&format!("w{area}"), StepKind::Way { area, tower });
        way_of_tower.insert(tower, id);
        way_of_route.push((ri, id));
        let read = sign_index.is_some_and(|si| progress.sign_read(prog.signs[si].pid));
        let faced = sign_index.is_some_and(|si| progress.sign_faced[si]);
        let pad_found = hub.is_some_and(|hub| progress.tst[hub].disc);
        if read || faced || pad_found {
            graph.met[id] = true;
        }
    }

    // the sign rules
    let sign_id = |graph: &mut Graph, sign_ids: &mut HashMap<String, usize>, rule: &FreezerSign, freezer_index: Option<usize>, position: usize| -> usize {
        let sign_index = game.sign_index.get(&rule.pid).copied();
        let key = match sign_index {
            Some(si) => format!("s{si}"),
            None => format!("x{}:{}", freezer_index.map(|f| f.to_string()).unwrap_or_else(|| "null".into()), position),
        };
        if let Some(&id) = sign_ids.get(&key) {
            return id;
        }
        let sign_rule = SignRule::from(rule);
        let id = graph.step(&key, StepKind::Sign { sign: sign_index, pid: rule.pid, rule: sign_rule.clone() });
        sign_ids.insert(key.clone(), id);

        let is_status = sign_index.is_some_and(|si| prog.signs[si].is_status());
        if is_status {
            if progress.sign_ok(&sign_rule) {
                graph.met[id] = true;
            }
        } else if sign_gate_met(rule, &progress.needs_view.sign_read) {
            graph.met[id] = true;
        }

        if !graph.met[id] && !progress.sign_ok(&sign_rule) {
            if let Some(tower) = rule.tower.filter(|&t| t < progress.towers.len()) {
                graph.parts[id] = vec![tower_id[tower]];
            } else if let Some(rank) = sign_rule.rank_asked().filter(|rank| rank_id.contains_key(rank)) {
                graph.parts[id] = vec![rank_id[&rank]];
            } else if let Some(gold) = sign_rule.gold_asked() {
                graph.kind[id] = RequirementKind::K;
                graph.k[id] = (gold as usize).saturating_sub(progress.gold_found);
                graph.parts[id] = room_id.iter().copied().filter(|&room| !graph.met[room]).collect();
            }
        }

        // a tower Sign in the sky hub stands in its own quarter, which the tower's Way leads to
        let sign_tower = sign_index.and_then(|si| prog.signs[si].tower);
        let way_to_sign = sign_tower.and_then(|t| way_of_tower.get(&t).copied());
        if let Some(way) = way_to_sign {
            if !graph.met[id] && !is_status && !graph.met[way] {
                graph.parts[id].push(way);
            }
        }

        let mut gates: Vec<usize> = Vec::new();
        let mut layer: Option<&str> = None;
        if !graph.met[id] && !is_status {
            if let Some(si) = sign_index {
                gates = progress.sign_way_in[si].clone();
                layer = progress.sign_access[si].as_deref();
            }
        }

        if !gates.is_empty() {
            if graph.kind[id] == RequirementKind::K {
                let parts = graph.parts[id].clone();
                let k = graph.k[id];
                let rooms = graph.add(&format!("k{key}"), None, RequirementKind::K, parts, k);
                graph.kind[id] = RequirementKind::And;
                graph.parts[id] = vec![rooms];
            }
            let gate_parts: Vec<usize> = gates.iter().map(|&gate| gate_id[gate]).collect();
            let way = graph.add(&format!("n{key}"), None, RequirementKind::Or, gate_parts, 0);
            graph.fallback[way] = true;
            graph.parts[id].push(way);
        } else if let Some(layer) = layer {
            if graph.kind[id] == RequirementKind::And {
                graph.parts[id].push(access[layer]);
            }
        }
        id
    };

    for (si, sign) in prog.signs.iter().enumerate() {
        let rule = FreezerSign { pid: sign.pid, rank: sign.rank, tower: sign.tower, gold: sign.gold };
        sign_id(&mut graph, &mut sign_ids, &rule, None, si);
    }

    // what needs still ask for: each group not met yet, the need itself or an OR of the group's
    let need_id = |need: &RouteNeed, sign_ids: &HashMap<String, usize>| -> usize {
        match need {
            RouteNeed::Level { level } => level_id[*level],
            RouteNeed::Sign { sign } => sign_ids[&format!("s{sign}")],
        }
    };
    let needs_parts = |graph: &mut Graph, key: &str, needs: &[Vec<RouteNeed>], sign_ids: &HashMap<String, usize>| -> Vec<usize> {
        let mut parts = Vec::new();
        for (gi, group) in needs.iter().enumerate() {
            if group.iter().any(|need| need_met(game, need, &progress.needs_view)) {
                continue;
            }
            let members: Vec<usize> = group.iter().map(|need| need_id(need, sign_ids)).collect();
            if members.is_empty() {
                continue;
            }
            if members.len() == 1 {
                parts.push(members[0]);
                continue;
            }
            parts.push(graph.add(&format!("ro{key}.{gi}"), None, RequirementKind::Or, members, 0));
        }
        parts
    };

    for (ri, way) in &way_of_route {
        if !graph.met[*way] {
            let route = &prog.pad_routes[*ri];
            graph.parts[*way] = needs_parts(&mut graph, &route.id, &route.needs, &sign_ids);
        }
    }

    for (i, level) in levels.iter().enumerate() {
        let id = level_id[i];
        let level_state = progress.state[i];
        use super::unlocking::LevelState::*;
        match level_state {
            Solved => {
                graph.met[id] = true;
                continue;
            }
            Visited | Partial | Unlocked => {
                graph.node[id].as_mut().unwrap().front = true;
                continue;
            }
            Locked => {
                let mut parts: Vec<usize>;
                if let Some(needs) = &level.needs {
                    parts = needs_parts(&mut graph, &format!("l{i}"), needs, &sign_ids);
                } else {
                    let todo: Vec<usize> = level.req.iter().copied().filter(|&r| progress.state[r] != Solved).map(|r| level_id[r]).collect();
                    parts = todo.clone();
                    if level.is_or() && level.req.len() > 1 {
                        graph.node[id].as_mut().unwrap().alt = Some(todo.len());
                        parts = vec![graph.add(&format!("o{i}"), None, RequirementKind::Or, todo, 0)];
                    }
                }
                if let Some(frozen_in) = progress.ice[i] {
                    parts.push(gate_id[frozen_in]);
                }
                graph.parts[id] = parts;
                continue;
            }
            Blocked => {}
        }

        graph.node[id].as_mut().unwrap().alt = Some(0);

        if let Some(needs) = &level.needs {
            let need_parts = needs_parts(&mut graph, &format!("l{i}"), needs, &sign_ids);
            if !need_parts.is_empty() {
                graph.kind[id] = RequirementKind::And;
                graph.parts[id] = need_parts;
                continue;
            }
        }

        let gate_indices = progress.way_in[i].as_deref().unwrap_or(&[]);
        graph.kind[id] = RequirementKind::Or;
        graph.parts[id] = gate_indices.iter().map(|&fi| gate_id[fi]).collect();

        if graph.parts[id].is_empty() {
            if let Some(layer) = progress.access[i].as_deref() {
                graph.kind[id] = RequirementKind::And;
                graph.parts[id] = vec![access[layer]];
                continue;
            }
            graph.fallback[id] = true;
            graph.kind[id] = RequirementKind::And;
        }
    }

    // a level that also asks for the gates of the endgame table (all of them together, besides its way in)
    let mut lifts: Vec<(&usize, &Vec<usize>)> = progress.way_in_all.iter().collect();
    lifts.sort_by_key(|(level, _)| **level);
    for (level, lift) in lifts {
        let id = level_id[*level];
        let lift_gates: Vec<usize> = lift.iter().map(|&fi| gate_id[fi]).collect();
        let lift_part = if lift_gates.len() > 1 { graph.add(&format!("wa{level}"), None, RequirementKind::And, lift_gates.clone(), 0) } else { lift_gates[0] };
        let rest: Vec<usize> = graph.parts[id].iter().copied().filter(|part| !lift_gates.contains(part)).collect();
        let rest_parts = if rest.len() > 1 && graph.kind[id] == RequirementKind::Or {
            vec![graph.add(&format!("wr{level}"), None, RequirementKind::Or, rest, 0)]
        } else {
            rest
        };
        graph.kind[id] = RequirementKind::And;
        let mut parts = vec![lift_part];
        parts.extend(rest_parts);
        graph.parts[id] = parts;
    }

    for (fi, freezer) in freezers.iter().enumerate() {
        let id = gate_id[fi];
        if progress.gate_open[fi] {
            graph.met[id] = true;
            continue;
        }
        let level_met = |required: usize| -> bool {
            use super::unlocking::LevelState::*;
            progress.state[required] == Solved || (freezer.is_partial() && progress.state[required] == Partial)
        };
        let mut items: Vec<(bool, usize)> = freezer.req.iter().map(|&r| (level_met(r), level_id[r])).collect();
        for (position, rule) in freezer.signs.as_deref().unwrap_or(&[]).iter().enumerate() {
            let met = sign_gate_met(rule, &progress.needs_view.sign_read);
            let sid = sign_id(&mut graph, &mut sign_ids, rule, Some(fi), position);
            items.push((met, sid));
        }
        let todo: Vec<usize> = items.iter().filter(|(met, _)| !met).map(|(_, id)| *id).collect();
        if freezer.is_or() && items.len() > 1 {
            if todo.len() < items.len() {
                continue;
            }
            graph.kind[id] = RequirementKind::Or;
            graph.node[id].as_mut().unwrap().alt = Some(todo.len());
        }
        graph.parts[id] = todo;
    }

    for (ti, tower) in progress.towers.iter().enumerate() {
        let id = tower_id[ti];
        if tower.active {
            graph.met[id] = true;
            continue;
        }
        graph.kind[id] = RequirementKind::K;
        graph.k[id] = tower.req.saturating_sub(tower.solved_normal);
        graph.parts[id] = tower.normal.iter().copied().filter(|&l| progress.state[l] != super::unlocking::LevelState::Solved).map(|l| level_id[l]).collect();
    }

    graph
}
