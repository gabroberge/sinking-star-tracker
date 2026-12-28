//! The way into a level its needs do not reach: the closed Freezers it sits behind from the start, less those it is
//! behind only through itself.

use std::collections::{HashMap, HashSet};

use indexmap::IndexSet;

use crate::data::Freezer;

use super::game::Game;
use super::level_freezers::{direct_gates_of, gates_behind_of, BehindState, FreezerWorld};
use super::unlocking::{freezer_option_count, gate_option_met, levels_needing_level, LevelFlags, LevelState};

/// The strongly connected components of a graph (nodes 0..n-1, edges[x]: the nodes x points to), Tarjan's
/// algorithm without recursion: per node its component's index.
pub fn components(node_count: usize, edges: &[Vec<usize>]) -> Vec<i32> {
    let mut index = vec![-1i32; node_count];
    let mut low = vec![0i32; node_count];
    let mut component = vec![-1i32; node_count];
    let mut on_stack = vec![false; node_count];
    let mut stack: Vec<usize> = Vec::new();
    let mut counter = 0i32;
    let mut count = 0i32;

    for root in 0..node_count {
        if index[root] >= 0 {
            continue;
        }
        let mut walk: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = counter;
        low[root] = counter;
        counter += 1;
        stack.push(root);
        on_stack[root] = true;

        while let Some(top) = walk.last_mut() {
            let node = top.0;
            if top.1 < edges[node].len() {
                let next = edges[node][top.1];
                top.1 += 1;
                if index[next] < 0 {
                    index[next] = counter;
                    low[next] = counter;
                    counter += 1;
                    stack.push(next);
                    on_stack[next] = true;
                    walk.push((next, 0));
                } else if on_stack[next] {
                    low[node] = low[node].min(index[next]);
                }
                continue;
            }
            walk.pop();
            if let Some(parent) = walk.last() {
                let parent = parent.0;
                low[parent] = low[parent].min(low[node]);
            }
            if low[node] != index[node] {
                continue;
            }
            loop {
                let member = stack.pop().unwrap();
                on_stack[member] = false;
                component[member] = count;
                if member == node {
                    break;
                }
            }
            count += 1;
        }
    }
    component
}

/// The closed gates that are no way in: their requirements can be met only from behind the gate itself, through any
/// chain of gates and levels.
pub fn gates_behind_themselves(
    game: &Game,
    state: &[LevelState],
    way_in: &[Option<Vec<usize>>],
    ice: &[Option<usize>],
    gate_open: &[bool],
    met: &dyn Fn(&Freezer, usize) -> bool,
) -> HashSet<usize> {
    let levels = &game.prog.levels;
    let freezers = &game.prog.freezers;
    let node_count = levels.len() + freezers.len();
    let mut any: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut all: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let gate_node = |fi: usize| levels.len() + fi;

    for (i, level) in levels.iter().enumerate() {
        if state[i] == LevelState::Blocked {
            all[i] = way_in[i].as_deref().unwrap_or(&[]).iter().map(|&fi| gate_node(fi)).collect();
            continue;
        }
        if state[i] != LevelState::Locked {
            continue;
        }
        let todo: Vec<usize> = level.req.iter().copied().filter(|&j| state[j] != LevelState::Solved).collect();
        if level.is_or() && level.req.len() > 1 {
            all[i] = todo;
        } else {
            any[i] = todo;
        }
        if let Some(frozen_in) = ice[i] {
            any[i].push(gate_node(frozen_in));
        }
    }

    for (fi, freezer) in freezers.iter().enumerate() {
        if gate_open[fi] {
            continue;
        }
        let node = gate_node(fi);
        let todo: Vec<usize> = freezer.req.iter().copied().filter(|&j| !met(freezer, j)).collect();
        if freezer.is_or() && freezer_option_count(freezer) > 1 {
            if todo.len() == freezer.req.len() && freezer.signs.as_ref().map_or(true, Vec::is_empty) {
                all[node] = todo;
            }
            continue;
        }
        any[node] = todo;
    }

    let edges: Vec<Vec<usize>> = (0..node_count).map(|node| any[node].iter().chain(all[node].iter()).copied().collect()).collect();
    let component = components(node_count, &edges);
    let mut size = vec![0i32; node_count];
    for &c in &component {
        size[c as usize] += 1;
    }

    let mut needed_by: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for (node, needed) in edges.iter().enumerate() {
        for &other in needed {
            if component[other] == component[node] {
                needed_by[other].push(node);
            }
        }
    }

    // candidates in first-seen order
    let mut candidates: Vec<usize> = Vec::new();
    let mut candidate_set: HashSet<usize> = HashSet::new();
    for gates in way_in.iter().flatten() {
        for &fi in gates {
            if size[component[gate_node(fi)] as usize] > 1 && candidate_set.insert(fi) {
                candidates.push(fi);
            }
        }
    }

    let mut members_of: HashMap<i32, Vec<usize>> = HashMap::new();
    for &fi in &candidates {
        members_of.entry(component[gate_node(fi)]).or_default();
    }
    for node in 0..node_count {
        if let Some(members) = members_of.get_mut(&component[node]) {
            members.push(node);
        }
    }

    let mut behind = HashSet::new();
    let mut held = vec![false; node_count];
    let mut left = vec![0i32; node_count];

    for &fi in &candidates {
        let gate = gate_node(fi);
        let members = &members_of[&component[gate]];
        for &member in members {
            held[member] = false;
            let outside = all[member].iter().any(|&other| component[other] != component[gate]);
            left[member] = if !all[member].is_empty() && !outside { all[member].len() as i32 } else { -1 };
        }
        held[gate] = true;

        let mut queue = vec![gate];
        while let Some(node) = queue.pop() {
            for &user in &needed_by[node] {
                if held[user] {
                    continue;
                }
                if !any[user].contains(&node) {
                    if !all[user].contains(&node) {
                        continue;
                    }
                    left[user] -= 1;
                    if left[user] != 0 {
                        continue;
                    }
                }
                held[user] = true;
                queue.push(user);
            }
        }

        let any_held = any[gate].iter().any(|&other| other != gate && held[other]);
        let all_held = !all[gate].is_empty() && all[gate].iter().all(|&other| held[other]);
        if any_held || all_held {
            behind.insert(fi);
        }
    }
    behind
}

/// Per level, the closed Freezer it is frozen in.
pub fn frozen_in_of(game: &Game, gate_open: &[bool]) -> Vec<Option<usize>> {
    game.ice.iter().map(|ice| ice.filter(|&fi| !gate_open[fi])).collect()
}

fn freezer_world(game: &Game) -> FreezerWorld<'_> {
    FreezerWorld { levels: &game.prog.levels, freezers: &game.prog.freezers, grid_size: Some(game.grid_size()) }
}

/// Per level whose door the hero cannot reach, the closed Freezers the hero can act on next to get nearer to it.
pub fn gates_behind(game: &Game, state: &BehindState) -> Vec<Vec<usize>> {
    gates_behind_of(&freezer_world(game), &game.need_freezers, state)
}

/// Per closed Freezer, the levels whose door the hero cannot reach that have an unmet need standing for it.
pub fn leads_of(game: &Game, state: &BehindState) -> Vec<Vec<usize>> {
    let direct = direct_gates_of(&freezer_world(game), &game.need_freezers, state);
    let mut leads = vec![Vec::new(); game.prog.freezers.len()];
    for (level, gates) in direct.iter().enumerate() {
        for &fi in gates {
            leads[fi].push(level);
        }
    }
    leads
}

/// The way-in gates of the levels their needs do not reach, and the endgame table's extra gates.
pub struct WayIn {
    pub way_in: Vec<Option<Vec<usize>>>,
    pub way_in_all: HashMap<usize, Vec<usize>>,
}

/// Per level its needs do not reach, its way-in gates under the static roles.
pub fn way_in_of(
    game: &Game,
    flags: &LevelFlags,
    solved: &[bool],
    state: &[LevelState],
    behind: &[Vec<usize>],
    gate_open: &[bool],
    ice: &[Option<usize>],
) -> WayIn {
    let levels = &game.prog.levels;
    let freezers = &game.prog.freezers;

    let needs_only = |fi: usize, within: &dyn Fn(usize) -> bool| -> bool {
        let freezer = &freezers[fi];
        let todo: Vec<usize> = freezer.req.iter().copied().filter(|&j| !gate_option_met(freezer, j, flags)).collect();
        if freezer.is_or() && freezer_option_count(freezer) > 1 {
            return freezer.signs.as_ref().map_or(true, Vec::is_empty) && !todo.is_empty() && todo.iter().all(|&j| within(j));
        }
        todo.iter().any(|&j| within(j))
    };

    let endgame: HashMap<usize, (&Vec<usize>, u8)> = game.prog.endgame_way_ins.iter().map(|(level, gates, replace)| (*level, (gates, *replace))).collect();

    let mut way_in_all = HashMap::new();
    let mut way_in: Vec<Option<Vec<usize>>> = Vec::with_capacity(levels.len());
    for i in 0..levels.len() {
        if state[i] != LevelState::Blocked {
            way_in.push(None);
            continue;
        }
        let table = endgame.get(&i);
        let table_gates: Vec<usize> = table.map(|(gates, _)| gates.iter().copied().filter(|&fi| !gate_open[fi]).collect()).unwrap_or_default();
        if table.is_some_and(|(_, replace)| *replace != 0) {
            way_in.push(Some(table_gates));
            continue;
        }
        if !table_gates.is_empty() {
            way_in_all.insert(i, table_gates.clone());
        }
        let needing = levels_needing_level(levels, &game.unlocks, solved, i);
        let gates: Vec<usize> = behind[i].iter().copied().filter(|&fi| !needs_only(fi, &|j| j == i || needing.contains(&j))).collect();
        way_in.push(Some(if gates.is_empty() { table_gates } else { gates }));
    }

    let met = |freezer: &Freezer, level: usize| gate_option_met(freezer, level, flags);
    let behind_themselves = gates_behind_themselves(game, state, &way_in, ice, gate_open, &met);
    if !behind_themselves.is_empty() {
        for gates in way_in.iter_mut().flatten() {
            gates.retain(|fi| !behind_themselves.contains(fi));
        }
    }
    WayIn { way_in, way_in_all }
}

/// The map layers that hold a level whose door the hero can reach; every layer without `door_reached`.
pub fn layers_reached_of(game: &Game, door_reached: Option<&[bool]>) -> IndexSet<String> {
    let mut layers = IndexSet::new();
    match door_reached {
        None => {
            for layer in &game.prog.map.layers {
                layers.insert(layer.key.clone());
            }
        }
        Some(reached) => {
            for (i, _) in game.prog.levels.iter().enumerate() {
                if reached[i] {
                    layers.insert(game.level_layers[i].clone());
                }
            }
        }
    }
    layers
}

/// Per level its needs do not reach on a layer where no level is reached (sky, underworld), that layer; else the sky
/// when no level there is reached and the level data enters the level from the sky.
pub fn access_of(game: &Game, state: &[LevelState], layers_reached: &IndexSet<String>) -> Vec<Option<String>> {
    state
        .iter()
        .enumerate()
        .map(|(i, level_state)| {
            if *level_state != LevelState::Blocked {
                return None;
            }
            let layer = game.level_layers[i].as_str();
            if layer != "ground" && !layers_reached.contains(layer) {
                return Some(layer.to_string());
            }
            if game.prog.levels[i].drop.is_some() && !layers_reached.contains("sky") {
                return Some("sky".to_string());
            }
            None
        })
        .collect()
}

/// Whether closed gate `freezer` waits on the Sign `pid`: it lists it and no other option opens the gate.
fn gate_needs_sign(freezer: &Freezer, pid: u32) -> bool {
    if freezer.is_or() && freezer_option_count(freezer) > 1 {
        return false;
    }
    freezer.signs.as_ref().is_some_and(|signs| signs.iter().any(|rule| rule.pid == pid))
}

/// Per Sign, whether a hero can face it: every Freezer it sits behind from the start is open. A Sign the static
/// roles never reach is not faced.
pub fn signs_faced_of(game: &Game, gate_open: &[bool]) -> Vec<bool> {
    (0..game.prog.signs.len())
        .map(|si| match game.roles.as_ref().and_then(|roles| roles.bg_s[si].as_ref()) {
            Some(behind) => behind.iter().all(|&fi| gate_open[fi]),
            None => false,
        })
        .collect()
}

/// Per Sign the hero cannot face yet, its way-in gates: the closed Freezers it sits behind, less the gates that wait
/// on the Sign itself.
pub fn sign_way_in_of(game: &Game, sign_faced: &[bool], gate_open: &[bool]) -> Vec<Vec<usize>> {
    game.prog
        .signs
        .iter()
        .enumerate()
        .map(|(si, sign)| {
            if sign_faced[si] {
                return Vec::new();
            }
            let behind: &[usize] = match game.roles.as_ref().and_then(|roles| roles.bg_s[si].as_deref()) {
                Some(behind) => behind,
                None => &[],
            };
            behind.iter().copied().filter(|&fi| !gate_open[fi] && !gate_needs_sign(&game.prog.freezers[fi], sign.pid)).collect()
        })
        .collect()
}

/// Per Sign the hero cannot face yet on a layer where no level is reached (sky, underworld), that layer.
pub fn sign_access_of(game: &Game, sign_faced: &[bool], layers_reached: &IndexSet<String>) -> Vec<Option<String>> {
    game.prog
        .signs
        .iter()
        .enumerate()
        .map(|(si, sign)| {
            if sign_faced[si] {
                return None;
            }
            let layer = game.map_layer_of(sign.p[2]);
            if layer == "ground" || layers_reached.contains(layer) {
                return None;
            }
            Some(layer.to_string())
        })
        .collect()
}
