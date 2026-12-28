//! Completion progress of a campaign from its saves: level states, towers, Freezers, the levels the level table
//! reaches, the ways into the others and the plans built on them.

use std::collections::{HashMap, HashSet};

use indexmap::IndexSet;
use std::sync::Arc;

use crate::save::{latest_flag, History, LatestValues, Status};

use super::game::Game;
use super::goals::{goal_ladder, LadderGoal};
use super::level_freezers::BehindState;
use super::next_steps::{next_steps, NextStep};
use super::plans::{plan_all, Plans};
use super::route_needs::{needs_reach, NeedsView};
use super::teleporters::{teleporter_states_of, TeleporterState};
use super::towers::{tower_progress, TowerProgress};
use super::unlocking::{freezers_open, is_solved, level_flags_of, level_states, sign_rule_met, LevelFlags, LevelState, SignRule, SignState};
use super::way_in::{access_of, frozen_in_of, gates_behind, layers_reached_of, leads_of, sign_access_of, sign_way_in_of, signs_faced_of, way_in_of};

pub const RANKS: [&str; 6] = ["Visitor", "Egressant", "Pusher", "Arranger", "Intrepid", "Sokoban"];

/// Completion progress of a campaign, before the plans built on it.
#[derive(Debug, Clone)]
pub struct BaseProgress {
    pub state: Vec<LevelState>,
    pub level_flags: LevelFlags,
    pub towers: Vec<TowerProgress>,
    /// Per Freezer, whether it is open.
    pub gate_open: Vec<bool>,
    /// Per teleporter, its state.
    pub tst: Vec<TeleporterState>,
    /// The gold rooms found.
    pub gold_found: usize,
    /// The rank of the status, which the sign rules read.
    pub rank: u8,
    /// What the save says about the things a level need or pad route can ask for: solved levels and read Signs.
    pub needs_view: NeedsView,
    /// Per Sign, whether a hero can face it: every Freezer it sits behind from the start is open.
    pub sign_faced: Vec<bool>,
    /// Per Sign, the layer with no reached level that a hero must get onto to read it; None for the others.
    pub sign_access: Vec<Option<String>>,
    /// Per Sign the hero cannot face yet, the closed Freezers it sits behind.
    pub sign_way_in: Vec<Vec<usize>>,
    /// Whether the save has a history to say which levels are reached.
    pub reach_known: bool,
    /// Per level, whether the hero can walk up to its door.
    pub door_reached: Vec<bool>,
    /// The map layers that hold a reached level.
    pub layers_reached: IndexSet<String>,
    /// Per level its needs do not reach, the closed Freezers it sits behind from the start.
    pub behind: Vec<Vec<usize>>,
    /// Per Freezer, the levels its needs do not reach that sit behind it while it is closed.
    pub leads: Vec<Vec<usize>>,
    /// Per level its needs do not reach, its way-in gates; None for the others.
    pub way_in: Vec<Option<Vec<usize>>>,
    /// Per level its needs do not reach, the closed gates the endgame table asks for besides its way in.
    pub way_in_all: HashMap<usize, Vec<usize>>,
    /// Per level its needs do not reach, the layer it needs a way onto; None for the others.
    pub access: Vec<Option<String>>,
    /// Per level, the closed Freezer it is frozen in.
    pub ice: Vec<Option<usize>>,
    /// The latest values of the history; None without one.
    pub lt: Option<Arc<LatestValues>>,
    /// The levels solved.
    pub solved: usize,
}

impl BaseProgress {
    /// Whether a Sign's rule holds.
    pub fn sign_ok(&self, rule: &SignRule) -> bool {
        sign_rule_met(rule, self.rank, &self.towers, self.gold_found)
    }

    /// Whether the hero has read a Sign (by pid); the Freezers it opens open only then.
    pub fn sign_read(&self, pid: u32) -> bool {
        self.needs_view.sign_read.contains(&pid)
    }

    /// How far a Sign has come: read, its rule holding but not read yet, or its rule not holding.
    pub fn sign_state(&self, sign: &crate::data::Sign) -> SignState {
        if self.sign_read(sign.pid) {
            return SignState::Read;
        }
        if self.sign_ok(&SignRule::from(sign)) {
            return SignState::Ready;
        }
        SignState::Unmet
    }

    pub fn level_solved(&self, level: usize) -> bool {
        self.state[level] == LevelState::Solved
    }
}

/// Completion progress of a campaign, with the plans, the next steps and the goals ladder built on it.
#[derive(Debug, Clone)]
pub struct CampaignProgress {
    pub base: BaseProgress,
    pub plans: Plans,
    pub needed: Vec<Option<NextStep>>,
    pub goals: Vec<LadderGoal>,
}

impl std::ops::Deref for CampaignProgress {
    type Target = BaseProgress;
    fn deref(&self) -> &BaseProgress {
        &self.base
    }
}

/// The label of a level state; without a history an open level is only known to be not entered yet.
pub fn state_label(reach_known: bool, state: LevelState) -> &'static str {
    if state == LevelState::Unlocked && !reach_known {
        return "Not entered";
    }
    state.label()
}

/// The pids a save can have read: every Sign of the data and every Freezer's sign rule.
fn sign_pids(game: &Game) -> Vec<u32> {
    let mut pids: Vec<u32> = game.prog.signs.iter().map(|sign| sign.pid).collect();
    for freezer in &game.prog.freezers {
        for sign in freezer.signs.as_deref().unwrap_or(&[]) {
            pids.push(sign.pid);
        }
    }
    pids
}

/// The completion progress of a campaign from its status and history (`latest`: the history's latest values).
pub fn compute_progress(game: &Game, status: &Status, history: Option<&History>, latest: Option<Arc<LatestValues>>) -> CampaignProgress {
    let level_flags = level_flags_of(game, status);
    let solved: Vec<bool> = (0..game.prog.levels.len()).map(|i| is_solved(&level_flags, i)).collect();
    let towers = tower_progress(game, &solved);
    let latest_ref = latest.as_deref();
    let tst = teleporter_states_of(game, latest_ref);
    let gold_found = game.prog.teleporters.iter().enumerate().filter(|(i, t)| t.is_gold() && tst[*i].disc).count();
    let sign_read: HashSet<u32> = sign_pids(game).into_iter().filter(|&pid| latest_flag(latest_ref, pid, "rank_satisfied", false)).collect();
    let gate_open = freezers_open(game, &status.opened_freezers, &level_flags, &sign_read);
    let needs_view = NeedsView { level_solved: solved.clone(), sign_read };
    let entered: Vec<bool> = level_flags.iter().map(|flags| flags.is_some()).collect();
    let ice = frozen_in_of(game, &gate_open);
    let reach = needs_reach(game, &needs_view, &entered, &ice);
    let door_reached = reach.door_reached;
    let reach_known = history.is_some_and(|h| !h.demo);
    let known_reach: Option<&[bool]> = if reach_known { Some(&door_reached) } else { None };
    let state = level_states(game, &level_flags, known_reach);
    let behind_state = BehindState { door_reached: &door_reached, level_solved: &solved, gate_open: &gate_open };
    let behind = gates_behind(game, &behind_state);
    let layers_reached = layers_reached_of(game, known_reach);
    let sign_faced = signs_faced_of(game, &gate_open);
    let way_in = way_in_of(game, &level_flags, &solved, &state, &behind, &gate_open, &ice);
    let solved_count = state.iter().filter(|s| **s == LevelState::Solved).count();

    let base = BaseProgress {
        sign_access: sign_access_of(game, &sign_faced, &layers_reached),
        sign_way_in: sign_way_in_of(game, &sign_faced, &gate_open),
        leads: leads_of(game, &behind_state),
        access: access_of(game, &state, &layers_reached),
        state,
        level_flags,
        towers,
        gate_open,
        tst,
        gold_found,
        rank: status.rank,
        needs_view,
        sign_faced,
        reach_known,
        door_reached,
        layers_reached,
        behind,
        way_in: way_in.way_in,
        way_in_all: way_in.way_in_all,
        ice,
        lt: latest,
        solved: solved_count,
    };
    let plans = plan_all(game, &base);
    let needed = next_steps(game, &base, &plans, status.achievements);
    let goals = goal_ladder(game, &base, &plans, status.achievements);
    CampaignProgress { base, plans, needed, goals }
}
