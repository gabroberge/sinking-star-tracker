//! The kinds of mark the sidebar's Find on the map names and the cages rank
//! Signs open.

use std::collections::HashSet;

use super::achievements::ENDINGS;
use super::game::Game;
use super::goals_view::GoalView;
use super::names::{capitalized, model_noun};

/// The kinds in the sidebar's order, each with its plural label.
pub fn find_kinds() -> Vec<(&'static str, String)> {
    vec![
        ("pods", capitalized(model_noun(false))),
        ("doorways", capitalized(model_noun(true))),
        ("signs", "Signs".into()),
        ("tps", "Teleporters".into()),
        ("towerPads", "Antipode pads".into()),
        ("minorPads", "Warp pads".into()),
        ("logs", "Voice logs".into()),
        ("maps", "Map scrolls".into()),
        ("pins", "Area pins".into()),
        ("treasures", "Treasures".into()),
    ]
}

/// The Credits entry, listed beside the kinds of mark but on no map layer.
pub const CREDITS_ENTRY: &str = "credits";
pub const CREDITS_LABEL: &str = "Credits";

/// The layer Find on the map counts for the goal shown: for an ending and its stages, the layer of the level that
/// carries the ending's achievement; None (every layer) for the other goals.
pub fn find_layer_of(game: &Game, goals: &[GoalView], goal: Option<&GoalView>) -> Option<String> {
    let goal = goal?;
    let ending = goals.iter().find(|top| top.kind == super::goals::GoalKind::Ending && (top.key == goal.key || top.children.as_ref().is_some_and(|c| c.iter().any(|child| child.key == goal.key))))?;
    let achievement = ENDINGS[ending.ending?].1;
    let carrier = game.prog.levels.iter().find(|level| level.a.as_deref() == Some(achievement))?;
    Some(game.map_layer_of(carrier.p[2]).to_string())
}

/// Whether a mark on a layer (None: off the map layers) is in Find on the map's layer (None: every layer).
pub fn in_find_layer(scope: Option<&str>, layer: Option<&str>) -> bool {
    match scope {
        None => true,
        Some(scope) => layer == Some(scope),
    }
}

/// A closed cage whose rank Sign's rank is reached.
#[derive(Debug, Clone, Copy)]
pub struct RankCage {
    pub gate: usize,
    pub sign: usize,
    pub lift_piece: bool,
}

/// The Freezers whose cell is the position of a Promesst_Light or a Mirror.
pub fn lift_gates_of(game: &Game) -> HashSet<usize> {
    let corner = game.prog.world.grid.corner;
    let mut lift_keys: HashSet<(i64, i64, i64)> = HashSet::new();
    for movable in &game.prog.world.movables {
        if movable.kind == 1 || movable.kind == 2 {
            lift_keys.insert((movable.i as i64 + corner[0] as i64, movable.j as i64 + corner[1] as i64, movable.z as i64));
        }
    }
    let mut gates = HashSet::new();
    for (fi, freezer) in game.prog.freezers.iter().enumerate() {
        let p = freezer.p;
        if p.iter().all(|v| v.fract() == 0.0) && lift_keys.contains(&(p[0] as i64, p[1] as i64, p[2] as i64)) {
            gates.insert(fi);
        }
    }
    gates
}

/// The closed cages that a rank Sign lists, whose rank the save has reached and that fog does not hide: the cages that
/// hold a Promesst_Light or a Mirror first, each part in the order of the Signs.
pub fn rank_cages(game: &Game, rank: u8, gate_open: &[bool], gate_shown: &dyn Fn(usize) -> bool, sign_shown: &dyn Fn(usize) -> bool) -> Vec<RankCage> {
    let lift_gates = lift_gates_of(game);
    let mut lift_pieces = Vec::new();
    let mut others = Vec::new();
    let mut listed = HashSet::new();
    for (si, sign) in game.prog.signs.iter().enumerate() {
        let Some(sign_rank) = sign.rank.filter(|r| *r != 0) else { continue };
        if sign_rank == 255 || sign_rank > rank as u32 || !sign_shown(si) {
            continue;
        }
        for &gate in &sign.gates {
            if listed.contains(&gate) || gate_open[gate] || !gate_shown(gate) {
                continue;
            }
            listed.insert(gate);
            let lift_piece = lift_gates.contains(&gate);
            let cage = RankCage { gate, sign: si, lift_piece };
            if lift_piece {
                lift_pieces.push(cage);
            } else {
                others.push(cage);
            }
        }
    }
    lift_pieces.extend(others);
    lift_pieces
}
