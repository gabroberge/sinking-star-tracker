//! Level_Entry unlocking: which levels and Freezers are open, and what waits on a level (rules in
//! `docs/ANALYSIS.md`).

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::data::{Freezer, FreezerSign, ProgressLevel};
use crate::save::Status;

use super::game::Game;
use super::towers::TowerProgress;

/// Per level, its flags in the status; None for a level not entered yet.
pub type LevelFlags = Vec<Option<u8>>;

/// The state of a level: how far the player is in it, or what keeps them from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LevelState {
    Solved,
    Partial,
    Visited,
    Unlocked,
    Blocked,
    Locked,
}

impl LevelState {
    /// Whether the state shows the save in the level: solved, partially solved or entered.
    pub fn is_entered(self) -> bool {
        matches!(self, LevelState::Solved | LevelState::Partial | LevelState::Visited)
    }

    pub fn key(self) -> &'static str {
        match self {
            LevelState::Solved => "solved",
            LevelState::Partial => "partial",
            LevelState::Visited => "visited",
            LevelState::Unlocked => "unlocked",
            LevelState::Blocked => "blocked",
            LevelState::Locked => "locked",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LevelState::Solved => "Solved",
            LevelState::Partial => "Partially solved",
            LevelState::Visited => "Entered",
            LevelState::Unlocked => "Reachable",
            LevelState::Blocked => "Blocked",
            LevelState::Locked => "Locked",
        }
    }
}

/// The flags of each level in the status's level table, by level name.
pub fn status_flags(status: &Status) -> HashMap<&str, u8> {
    status.flags_by_name()
}

/// Per level, its flags in the status; None for a level not entered yet.
pub fn level_flags_of(game: &Game, status: &Status) -> LevelFlags {
    let flags = status_flags(status);
    game.prog.levels.iter().map(|level| flags.get(level.n.as_str()).copied()).collect()
}

/// Whether a level's status flags say it is solved.
pub fn flags_solved(flags: Option<u8>) -> bool {
    flags.unwrap_or(0) & 1 == 1
}

pub fn is_solved(flags: &LevelFlags, level: usize) -> bool {
    flags_solved(flags[level])
}

pub fn is_partly_solved(flags: &LevelFlags, level: usize) -> bool {
    flags[level].unwrap_or(0) & 2 != 0
}

/// Whether a level counts toward a Freezer: solved, or partly solved for a Freezer that takes that.
pub fn gate_option_met(freezer: &Freezer, level: usize, flags: &LevelFlags) -> bool {
    if is_solved(flags, level) {
        return true;
    }
    freezer.is_partial() && is_partly_solved(flags, level)
}

/// What a Sign asks for: a rank, a tower activated or a number of gold rooms found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignRule {
    pub rank: Option<u32>,
    pub tower: Option<usize>,
    pub gold: Option<u32>,
}

impl SignRule {
    pub fn of_rank(rank: u32) -> SignRule {
        SignRule { rank: Some(rank), ..Default::default() }
    }

    /// The rank it asks for, when it asks for one (a rank of 0 asks for none).
    pub fn rank_asked(&self) -> Option<u32> {
        self.rank.filter(|rank| *rank != 0)
    }

    pub fn gold_asked(&self) -> Option<u32> {
        self.gold.filter(|gold| *gold != 0)
    }

    /// Whether it asks for nothing: no rank, tower or gold rooms.
    pub fn asks_nothing(&self) -> bool {
        self.rank_asked().is_none() && self.tower.is_none() && self.gold_asked().is_none()
    }
}

impl From<&FreezerSign> for SignRule {
    fn from(sign: &FreezerSign) -> SignRule {
        SignRule { rank: sign.rank, tower: sign.tower, gold: sign.gold }
    }
}

impl From<&crate::data::Sign> for SignRule {
    fn from(sign: &crate::data::Sign) -> SignRule {
        SignRule { rank: sign.rank, tower: sign.tower, gold: sign.gold }
    }
}

/// Whether a sign's rule holds: the rank reached (255: any), the tower active, or enough gold rooms found.
pub fn sign_rule_met(rule: &SignRule, rank: u8, towers: &[TowerProgress], gold_found: usize) -> bool {
    if let Some(asked) = rule.rank_asked() {
        return asked == 255 || asked <= rank as u32;
    }
    if let Some(tower) = rule.tower {
        return towers.get(tower).is_some_and(|tower| tower.active);
    }
    if let Some(gold) = rule.gold_asked() {
        return gold_found >= gold as usize;
    }
    false
}

/// Whether a sign reads as satisfied to a Freezer: it is read, or it asks for nothing.
pub fn sign_gate_met(sign: &FreezerSign, sign_read: &HashSet<u32>) -> bool {
    if SignRule::from(sign).asks_nothing() {
        return true;
    }
    sign_read.contains(&sign.pid)
}

/// How far a sign has come: read, its rule holding but not read yet, or its rule not holding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SignState {
    Read,
    Ready,
    Unmet,
}

fn gate_satisfied(freezer: &Freezer, flags: &LevelFlags, sign_read: &HashSet<u32>) -> bool {
    let mut options_met: Vec<bool> = freezer.req.iter().map(|&level| gate_option_met(freezer, level, flags)).collect();
    if let Some(signs) = &freezer.signs {
        options_met.extend(signs.iter().map(|sign| sign_gate_met(sign, sign_read)));
    }
    if options_met.is_empty() {
        return false;
    }
    if freezer.is_or() {
        options_met.iter().any(|met| *met)
    } else {
        options_met.iter().all(|met| *met)
    }
}

/// Freezers: opened when listed in the status, or when their gate is satisfied now (re-evaluated at every
/// overworld load). A Sign counts once it is read; its rule holding is not enough.
pub fn freezers_open(game: &Game, opened_freezers: &[u32], flags: &LevelFlags, sign_read: &HashSet<u32>) -> Vec<bool> {
    let listed: HashSet<u32> = opened_freezers.iter().copied().collect();
    game.prog
        .freezers
        .iter()
        .map(|freezer| {
            if listed.contains(&freezer.pid) {
                return true;
            }
            if freezer.is_judge() {
                return false;
            }
            gate_satisfied(freezer, flags, sign_read)
        })
        .collect()
}

fn requirements_met(level: &ProgressLevel, flags: &LevelFlags) -> bool {
    if level.req.is_empty() {
        return true;
    }
    if level.is_or() {
        level.req.iter().any(|&required| is_solved(flags, required))
    } else {
        level.req.iter().all(|&required| is_solved(flags, required))
    }
}

fn level_state(level: &ProgressLevel, index: usize, flags: &LevelFlags, door_reached: Option<&[bool]>) -> LevelState {
    if is_solved(flags, index) {
        return LevelState::Solved;
    }
    if is_partly_solved(flags, index) {
        return LevelState::Partial;
    }
    if flags[index].is_some() {
        return LevelState::Visited;
    }
    if !level.is_enabled() && !requirements_met(level, flags) {
        return LevelState::Locked;
    }
    match door_reached {
        None => LevelState::Unlocked,
        Some(reached) if reached[index] => LevelState::Unlocked,
        Some(_) => LevelState::Blocked,
    }
}

/// Per level its state; `door_reached`: per level, whether the hero can reach its door, None when the save has
/// no history (an open level then counts as reachable).
pub fn level_states(game: &Game, flags: &LevelFlags, door_reached: Option<&[bool]>) -> Vec<LevelState> {
    game.prog.levels.iter().enumerate().map(|(index, level)| level_state(level, index, flags, door_reached)).collect()
}

/// Whether a level opens only once its requirements are met: not enabled from the start, and (for an OR level)
/// no option solved yet.
fn waits_for_requirements(level: &ProgressLevel, solved: &[bool]) -> bool {
    if level.is_enabled() || level.req.is_empty() {
        return false;
    }
    if level.is_or() && level.req.len() > 1 {
        return !level.req.iter().any(|&required| solved[required]);
    }
    true
}

/// The unsolved levels whose requirements need `level`: an AND level that requires it or such a level, an OR
/// level all of whose options are it or such levels.
pub fn levels_needing_level(levels: &[ProgressLevel], unlocks: &[Vec<usize>], solved: &[bool], level: usize) -> HashSet<usize> {
    let mut needing = HashSet::new();
    let mut options_left: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut queue = vec![level];
    while let Some(required) = queue.pop() {
        for &dependent in &unlocks[required] {
            if needing.contains(&dependent) || solved[dependent] || !waits_for_requirements(&levels[dependent], solved) {
                continue;
            }
            if levels[dependent].is_or() && levels[dependent].req.len() > 1 {
                let left = options_left.entry(dependent).or_insert_with(|| levels[dependent].req.iter().copied().collect());
                left.remove(&required);
                if !left.is_empty() {
                    continue;
                }
            }
            needing.insert(dependent);
            queue.push(dependent);
        }
    }
    needing
}

/// The options of a Freezer's requirements: its levels and signs.
pub fn freezer_option_count(freezer: &Freezer) -> usize {
    freezer.req.len() + freezer.signs.as_ref().map_or(0, Vec::len)
}
