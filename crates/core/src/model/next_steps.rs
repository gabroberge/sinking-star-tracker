//! Next steps: the levels playable now that open what is still to do, and the order of a goal's list.

use indexmap::IndexSet;

use super::achievements::{has_achievement, ENDINGS};
use super::game::Game;
use super::goal_roles::{role_for, GoalRoles, Role};
use super::plans::Plans;
use super::progress::BaseProgress;
use super::requirements::StepKind;
use super::unlocking::LevelState;

/// What a level playable now brings closer: the towers (with the levels each has left), the level and gate keys that
/// come after it in the plans ("l3", "g12"), and the index in ENDINGS of the next ending when it leads there.
#[derive(Debug, Clone, Default)]
pub struct NextStep {
    pub towers: Vec<(usize, usize)>,
    pub down: IndexSet<String>,
    pub ending: Option<usize>,
}

/// The kind ('l' or 'g') and index a key of `NextStep::down` names.
pub fn down_key_of(key: &str) -> (char, usize) {
    let kind = if key.starts_with('l') { 'l' } else { 'g' };
    (kind, key[1..].parse().unwrap_or(0))
}

/// Next steps: per level, the towers its plans bring closer and the level and gate keys after it in the plans of
/// anything still to do.
pub fn next_steps(game: &Game, progress: &BaseProgress, plans: &Plans, achievements: i64) -> Vec<Option<NextStep>> {
    let levels = &game.prog.levels;
    let graph = &plans.graph;
    let mut needed: Vec<Option<NextStep>> = vec![None; levels.len()];

    let planned = |key: &str| -> Option<usize> {
        let id = graph.id(key)?;
        if plans.settled[id] < 0 || graph.met[id] {
            return None;
        }
        Some(id)
    };

    let mut in_goals: IndexSet<usize> = IndexSet::new();
    let mut tower_steps: Vec<(usize, usize, IndexSet<usize>)> = Vec::new();

    for (ti, tower) in progress.towers.iter().enumerate() {
        if tower.active {
            continue;
        }
        let mut tower_plan: IndexSet<usize> = IndexSet::new();
        for &level in &tower.normal {
            if let Some(id) = planned(&format!("l{level}")) {
                tower_plan.extend(plans.steps[id].as_ref().unwrap().iter().copied());
            }
        }
        in_goals.extend(tower_plan.iter().copied());
        tower_steps.push((ti, tower.req.saturating_sub(tower.solved_normal), tower_plan));
    }

    for (i, level) in levels.iter().enumerate() {
        if progress.state[i] == LevelState::Solved {
            continue;
        }
        let to_earn = level.a.as_deref().is_some_and(|a| !has_achievement(achievements, a));
        let is_goal = to_earn || matches!(progress.state[i], LevelState::Locked | LevelState::Blocked);
        if is_goal {
            if let Some(id) = planned(&format!("l{i}")) {
                in_goals.extend(plans.steps[id].as_ref().unwrap().iter().copied());
            }
        }
    }

    for (fi, freezer) in game.prog.freezers.iter().enumerate() {
        if progress.gate_open[fi] || freezer.is_judge() {
            continue;
        }
        if let Some(id) = planned(&format!("g{fi}")) {
            in_goals.extend(plans.steps[id].as_ref().unwrap().iter().copied());
        }
    }

    let listed_level_of = |id: usize| -> Option<usize> {
        let node = graph.node[id].as_ref()?;
        let StepKind::Level(level) = node.kind else { return None };
        if node.front || progress.state[level] == LevelState::Blocked {
            return Some(level);
        }
        None
    };

    fn entry(needed: &mut [Option<NextStep>], level: usize) -> &mut NextStep {
        needed[level].get_or_insert_with(NextStep::default)
    }

    for &goal_step in &in_goals {
        let node = graph.node[goal_step].as_ref().unwrap();
        if let Some(goal_level) = listed_level_of(goal_step) {
            entry(&mut needed, goal_level);
        }
        if !matches!(node.kind, StepKind::Level(_) | StepKind::Gate(_)) {
            continue;
        }
        for &step in plans.steps[goal_step].as_ref().unwrap() {
            if step == goal_step {
                continue;
            }
            if let Some(step_level) = listed_level_of(step) {
                entry(&mut needed, step_level).down.insert(graph.keys[goal_step].clone());
            }
        }
    }

    for (ti, left, tower_plan) in &tower_steps {
        for &step in tower_plan {
            if let Some(step_level) = listed_level_of(step) {
                entry(&mut needed, step_level).towers.push((*ti, *left));
            }
        }
    }

    let next = ENDINGS.iter().position(|(_, name)| !has_achievement(achievements, name));
    if let Some(next) = next {
        let ending_level = levels.iter().position(|level| level.a.as_deref() == Some(ENDINGS[next].1));
        if let Some(id) = ending_level.and_then(|l| planned(&format!("l{l}"))) {
            for &step in plans.steps[id].as_ref().unwrap() {
                if let Some(step_level) = listed_level_of(step) {
                    entry(&mut needed, step_level).ending = Some(next);
                }
            }
        }
    }

    needed
}

/// The group of an unsolved level in the lists: playable now, not reachable or locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelGroup {
    Playable,
    Blocked,
    Locked,
}

impl LevelGroup {
    pub fn key(self) -> &'static str {
        match self {
            LevelGroup::Playable => "playable",
            LevelGroup::Blocked => "blocked",
            LevelGroup::Locked => "locked",
        }
    }

    fn order(self) -> i64 {
        match self {
            LevelGroup::Playable => 0,
            LevelGroup::Blocked => 1,
            LevelGroup::Locked => 2,
        }
    }
}

pub fn level_group(state: LevelState) -> LevelGroup {
    match state {
        LevelState::Locked => LevelGroup::Locked,
        LevelState::Blocked => LevelGroup::Blocked,
        _ => LevelGroup::Playable,
    }
}

/// A level's or Freezer's static role: Required when the walk found it needed, else Optional; None without roles.
pub fn static_role(game: &Game, kind: char, index: usize) -> Option<Role> {
    let roles = game.roles.as_ref()?;
    let need = if kind == 'l' { roles.need_l[index] } else { roles.need_g[index] };
    Some(if need != 0 { Role::Req } else { Role::Optional })
}

/// A level's or Freezer's role in a goal's list: the goal's role, else the static one.
pub fn list_role(game: &Game, goal_roles: Option<&GoalRoles>, kind: char, id: usize) -> Option<Role> {
    role_for(goal_roles, kind, id).or_else(|| static_role(game, kind, id))
}

/// What `order_next_steps` leaves out: whether a level, Freezer or tower is shown, and a level's distance.
pub struct ShownForOrder<'a> {
    pub level: &'a dyn Fn(usize) -> bool,
    pub gate: &'a dyn Fn(usize) -> bool,
    pub tower: &'a dyn Fn(usize) -> bool,
    pub dist: &'a dyn Fn(usize) -> f64,
}

/// The order of a goal's list: the playable ones, then the unreachable ones, then the locked ones; within each, the
/// steps toward the next ending first, then by the tower a level brings closest to done, then by the levels and gates
/// after it that the goal needs, then by distance.
pub fn order_next_steps(game: &Game, needed: &[Option<NextStep>], state: &[LevelState], ids: &[usize], shown: &ShownForOrder, goal_roles: Option<&GoalRoles>) -> Vec<usize> {
    let required = |kind: char, id: usize| -> bool {
        let visible = if kind == 'l' { (shown.level)(id) } else { (shown.gate)(id) };
        if !visible {
            return false;
        }
        matches!(list_role(game, goal_roles, kind, id), Some(Role::Req) | Some(Role::One))
    };
    let empty = NextStep::default();
    let mut keyed: Vec<(usize, [f64; 5])> = ids
        .iter()
        .map(|&level| {
            let step = needed[level].as_ref().unwrap_or(&empty);
            let mut closest = f64::INFINITY;
            for &(tower, left) in &step.towers {
                if (shown.tower)(tower) && (left as f64) < closest {
                    closest = left as f64;
                }
            }
            let after = step.down.iter().filter(|key| {
                let (kind, id) = down_key_of(key);
                required(kind, id)
            }).count();
            let group = level_group(state[level]).order() as f64;
            let toward_ending = if step.ending.is_none() { 1.0 } else { 0.0 };
            (level, [group, toward_ending, closest, -(after as f64), (shown.dist)(level)])
        })
        .collect();
    keyed.sort_by(|a, b| {
        for part in 0..5 {
            match a.1[part].partial_cmp(&b.1[part]) {
                Some(std::cmp::Ordering::Equal) | None => continue,
                Some(order) => return order,
            }
        }
        std::cmp::Ordering::Equal
    });
    keyed.into_iter().map(|(level, _)| level).collect()
}
