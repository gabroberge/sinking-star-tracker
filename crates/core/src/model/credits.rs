//! The Credits entry: the voice logs of the `intro` level and the levels only it opens.

use crate::save::{latest_flag, LatestValues, Status};

use super::achievements::has_achievement;
use super::game::Game;
use super::names::voice_log_name;
use super::unlocking::flags_solved;

/// What stands for a level's name while it is hidden.
pub const HIDDEN_CREDITS_LEVEL: &str = "Level";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditsStepStatus {
    Locked,
    Entered,
    Solved,
}

impl CreditsStepStatus {
    pub fn key(self) -> &'static str {
        match self {
            CreditsStepStatus::Locked => "locked",
            CreditsStepStatus::Entered => "entered",
            CreditsStepStatus::Solved => "solved",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CreditsStep {
    pub label: String,
    pub status: CreditsStepStatus,
}

#[derive(Debug, Clone)]
pub struct CreditsChain {
    pub steps: Vec<CreditsStep>,
    pub done: bool,
}

#[derive(Debug, Clone)]
pub struct CreditsLogView {
    pub label: String,
    pub heard: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CreditsView {
    pub logs: Vec<CreditsLogView>,
    pub chains: Vec<CreditsChain>,
    pub done: usize,
    pub total: usize,
}

/// The Credits list of a save (`intro`: the intro level history's latest values, None without one).
pub fn credits_of(game: &Game, status: &Status, intro: Option<&LatestValues>, hide: bool) -> CreditsView {
    let mut view = CreditsView::default();
    let flags_by_name = status.flags_by_name();
    let listed = |found: bool, ending: Option<&str>| -> bool {
        if !hide || found {
            return true;
        }
        ending.is_none_or(|e| has_achievement(status.achievements, e))
    };

    for log in &game.prog.credits.logs {
        let heard = latest_flag(intro, log.pid, "played", false);
        if !listed(heard, log.e.as_deref()) {
            continue;
        }
        view.total += 1;
        if heard {
            view.done += 1;
        }
        view.logs.push(CreditsLogView { label: voice_log_name(hide, heard, &log.name), heard });
    }

    for chain in &game.prog.credits.chains {
        let mut steps = Vec::new();
        let mut counted = 0;
        let mut solved_counted = 0;
        for level in chain {
            let flags = flags_by_name.get(level.n.as_str()).copied();
            let other = level.o == Some(1);
            if !other && !listed(flags.is_some(), level.e.as_deref()) {
                continue;
            }
            let solved = flags_solved(flags);
            let status = if solved {
                CreditsStepStatus::Solved
            } else if flags.is_some() {
                CreditsStepStatus::Entered
            } else {
                CreditsStepStatus::Locked
            };
            let label = if hide && !solved { HIDDEN_CREDITS_LEVEL.to_string() } else { level.n.clone() };
            steps.push(CreditsStep { label, status });
            if !other {
                counted += 1;
                if solved {
                    solved_counted += 1;
                }
            }
        }
        if counted == 0 {
            continue;
        }
        view.total += counted;
        view.done += solved_counted;
        view.chains.push(CreditsChain { steps, done: solved_counted == counted });
    }
    view
}
