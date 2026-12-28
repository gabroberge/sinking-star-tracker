//! Towers: their worlds, layers, names and progress.

use serde::Serialize;

use crate::data::{Position, Tower};

use super::game::Game;

/// A tower with its levels and how far it is: `normal` and `drop` are level indices, `active` is enough normal
/// levels solved, `gold` every dropdown solved.
#[derive(Debug, Clone, Serialize)]
pub struct TowerProgress {
    pub pid: u32,
    pub t: u32,
    pub req: usize,
    pub p: Position,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pad: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<usize>,
    pub normal: Vec<usize>,
    pub drop: Vec<usize>,
    #[serde(rename = "solvedNormal")]
    pub solved_normal: usize,
    pub active: bool,
    pub gold: bool,
}

impl TowerProgress {
    pub fn left(&self) -> usize {
        self.req.saturating_sub(self.solved_normal)
    }
}

/// The levels solved over the levels needed; while some of the tower's levels are under fog, over those shown and "+".
pub fn tower_level_count(tower: &TowerProgress, shown_levels: usize) -> String {
    if shown_levels < tower.normal.len() {
        return format!("{} / {}+", tower.solved_normal, shown_levels);
    }
    format!("{} / {}", tower.solved_normal, tower.req)
}

/// Bit, save enum letter, name, letter in tower pair names, name in the sky tower names.
pub const WORLDS: [(u32, &str, &str, &str, &str); 4] = [
    (1, "H", "Heroes", "H", "Heroes"),
    (2, "M", "Mirror Isles", "M", "Mirrors"),
    (4, "S", "Skipping Stones", "S", "Skipping Stones"),
    (8, "P", "Beamcasters", "B", "Beamcasters"),
];

/// A pair reads "HxM" and a single world (the sky towers) by its name.
pub fn tower_worlds(bits: u32) -> String {
    let worlds: Vec<_> = WORLDS.iter().filter(|(bit, ..)| bits & bit != 0).collect();
    if worlds.len() == 1 {
        return worlds[0].4.to_string();
    }
    worlds.iter().map(|w| w.3).collect::<Vec<_>>().join("x")
}

/// A tower by its Steam achievement's name ("Antipode HxM", "High Mirrors", "Low SxB").
pub fn tower_name(bits: u32) -> String {
    let worlds = tower_worlds(bits);
    if bits & 16 != 0 {
        return format!("High {worlds}");
    }
    if bits & 32 != 0 {
        return format!("Low {worlds}");
    }
    format!("Antipode {worlds}")
}

/// How the viewer names a sky Way while the game has not named its area: by the tower Sign it leads to.
pub fn unnamed_way_name(bits: u32) -> String {
    format!("Way to the {} sign", tower_name(bits))
}

/// The Steam API name of a tower's achievement ("TOWER_HM", "TOWER_H_SKY").
pub fn tower_achievement(bits: u32) -> String {
    let letters: String = WORLDS.iter().filter(|(bit, ..)| bits & bit != 0).map(|w| w.1).collect();
    let suffix = if bits & 16 != 0 {
        "_SKY"
    } else if bits & 32 != 0 {
        "_UNDERWORLD"
    } else {
        ""
    };
    format!("TOWER_{letters}{suffix}")
}

/// Per tower: its normal and dropdown levels, how many normal ones are solved, active and gold.
pub fn tower_progress(game: &Game, solved: &[bool]) -> Vec<TowerProgress> {
    let levels = &game.prog.levels;
    game.prog
        .towers
        .iter()
        .map(|tower: &Tower| {
            let members: Vec<usize> = (0..levels.len()).filter(|&i| levels[i].t == Some(tower.t)).collect();
            let normal: Vec<usize> = members.iter().copied().filter(|&i| !levels[i].is_dropdown()).collect();
            let drop: Vec<usize> = members.iter().copied().filter(|&i| levels[i].is_dropdown()).collect();
            let solved_normal = normal.iter().filter(|&&i| solved[i]).count();
            let solved_drop = drop.iter().filter(|&&i| solved[i]).count();
            TowerProgress {
                pid: tower.pid,
                t: tower.t,
                req: tower.req,
                p: tower.p,
                pad: tower.pad,
                hub: tower.hub,
                active: solved_normal >= tower.req,
                gold: solved_drop == drop.len(),
                normal,
                drop,
                solved_normal,
            }
        })
        .collect()
}
