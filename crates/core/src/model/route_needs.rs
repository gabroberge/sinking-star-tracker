//! Which level needs and pad routes a save has met the needs of.

use std::collections::HashSet;

use crate::data::RouteNeed;

use super::game::Game;

/// What a save says about the things a route can ask for: per level whether it is solved, and the pids of the
/// Signs the hero has read.
#[derive(Debug, Clone, Default)]
pub struct NeedsView {
    pub level_solved: Vec<bool>,
    pub sign_read: HashSet<u32>,
}

impl NeedsView {
    pub fn solved(&self, level: usize) -> bool {
        self.level_solved.get(level).copied().unwrap_or(false)
    }

    pub fn read(&self, pid: u32) -> bool {
        self.sign_read.contains(&pid)
    }
}

/// Whether a save meets one need.
pub fn need_met(game: &Game, need: &RouteNeed, view: &NeedsView) -> bool {
    match need {
        RouteNeed::Level { level } => view.solved(*level),
        RouteNeed::Sign { sign } => view.read(game.prog.signs[*sign].pid),
    }
}

/// Whether a save meets every group of needs, a group when one of its needs is met.
pub fn needs_met(game: &Game, needs: &[Vec<RouteNeed>], view: &NeedsView) -> bool {
    needs.iter().all(|group| group.iter().any(|need| need_met(game, need, view)))
}

/// The pad routes (indices) whose needs a save meets.
pub fn met_pad_routes(game: &Game, view: &NeedsView) -> Vec<usize> {
    (0..game.prog.pad_routes.len()).filter(|&i| needs_met(game, &game.prog.pad_routes[i].needs, view)).collect()
}

/// Per level, whether its needs hold; None for a level with no needs in the data.
pub fn level_needs_met(game: &Game, view: &NeedsView) -> Vec<Option<bool>> {
    game.prog.levels.iter().map(|level| level.needs.as_ref().map(|needs| needs_met(game, needs, view))).collect()
}

/// Per level, whether it is reached by what its data lists: when the save entered it, or its needs hold and it is
/// not frozen in a closed Freezer. None for a level with no needs in the data.
pub fn reached_by_needs(needs_hold: &[Option<bool>], entered: &[bool], frozen_in: &[Option<usize>]) -> Vec<Option<bool>> {
    (0..needs_hold.len())
        .map(|i| {
            let hold = needs_hold[i]?;
            if entered[i] {
                return Some(true);
            }
            Some(hold && frozen_in[i].is_none())
        })
        .collect()
}

/// Per level, the reach by its needs and the reach of its door.
#[derive(Debug, Clone)]
pub struct NeedsReach {
    /// Whether the save entered the level, or its needs hold and it is not frozen in a closed Freezer; true for a
    /// level with no needs in the data.
    pub reached: Vec<bool>,
    /// Whether the level is reached, or its needs hold with a need on a level of its own `req` counting once that
    /// level is reached.
    pub door_reached: Vec<bool>,
}

/// Per level, the reach by its needs and the reach of its door.
pub fn needs_reach(game: &Game, view: &NeedsView, entered: &[bool], frozen_in: &[Option<usize>]) -> NeedsReach {
    let table_reach = reached_by_needs(&level_needs_met(game, view), entered, frozen_in);
    let reached: Vec<bool> = table_reach.iter().map(|r| r.unwrap_or(true)).collect();
    let door_reached = game
        .prog
        .levels
        .iter()
        .enumerate()
        .map(|(i, level)| {
            if reached[i] {
                return true;
            }
            if frozen_in[i].is_some() || level.req.is_empty() {
                return false;
            }
            let groups = level.needs.as_deref().unwrap_or(&[]);
            groups.iter().all(|group| {
                group.iter().any(|need| {
                    if let RouteNeed::Level { level: needed } = need {
                        if level.req.contains(needed) && reached[*needed] {
                            return true;
                        }
                    }
                    need_met(game, need, view)
                })
            })
        })
        .collect();
    NeedsReach { reached, door_reached }
}
