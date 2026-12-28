//! The goals ladder.

use crate::data::EndingStageDone;

use super::achievements::{achievement_names, achievement_rules, has_achievement, ENDINGS};
use super::game::Game;
use super::goal_roles::{goal_roles, route_graph, GoalRoles};
use super::plans::Plans;
use super::progress::BaseProgress;
use super::unlocking::LevelState;

/// The kinds of goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalKind {
    Ending,
    Stage,
    Tower,
    Antipode,
    Achievement,
    Achievements,
    Completionist,
}

impl GoalKind {
    pub fn key(self) -> &'static str {
        match self {
            GoalKind::Ending => "ending",
            GoalKind::Stage => "stage",
            GoalKind::Tower => "tower",
            GoalKind::Antipode => "antipode",
            GoalKind::Achievement => "achievement",
            GoalKind::Achievements => "achievements",
            GoalKind::Completionist => "completionist",
        }
    }
}

/// A goal of the ladder or a child of one.
#[derive(Debug, Clone)]
pub struct LadderGoal {
    pub key: String,
    pub kind: GoalKind,
    pub done: bool,
    /// The requirement ids it asks for; none once done.
    pub targets: Vec<usize>,
    /// The first goal of its list that is not done.
    pub active: bool,
    pub roles: Option<GoalRoles>,
    /// An ending: its index in ENDINGS and its achievement's name.
    pub ending: Option<usize>,
    pub name: Option<String>,
    /// A tower or antipode goal: the tower.
    pub tower: Option<usize>,
    /// An antipode goal: the gold room.
    pub room: Option<usize>,
    /// A stage: what names it.
    pub area: Option<usize>,
    pub level: Option<usize>,
    pub route: Option<usize>,
    pub seen: Vec<usize>,
    pub parts: Option<(usize, usize)>,
    pub children: Option<Vec<LadderGoal>>,
}

impl LadderGoal {
    fn new(key: String, kind: GoalKind, done: bool) -> LadderGoal {
        LadderGoal {
            key,
            kind,
            done,
            targets: Vec::new(),
            active: false,
            roles: None,
            ending: None,
            name: None,
            tower: None,
            room: None,
            area: None,
            level: None,
            route: None,
            seen: Vec::new(),
            parts: None,
            children: None,
        }
    }
}

fn all_open(progress: &BaseProgress, freezers: &[usize]) -> bool {
    freezers.iter().all(|&f| progress.gate_open[f])
}

fn closed_keys(progress: &BaseProgress, freezers: &[usize]) -> Vec<String> {
    freezers.iter().filter(|&&f| !progress.gate_open[f]).map(|f| format!("g{f}")).collect()
}

/// Whether a stage of an ending is done.
pub fn stage_done(progress: &BaseProgress, achievements: i64, done: &EndingStageDone) -> bool {
    match done {
        EndingStageDone::Achievement { name } => has_achievement(achievements, name),
        EndingStageDone::Tower { tower } => progress.towers[*tower].active,
        EndingStageDone::Freezers { freezers } => all_open(progress, freezers),
        EndingStageDone::Solved { level } => progress.state[*level] == LevelState::Solved,
        EndingStageDone::All { all } => all.iter().all(|part| stage_done(progress, achievements, part)),
        EndingStageDone::Pads { pads } => pads.iter().any(|&pad| progress.tst[pad].disc),
    }
}

fn stage_target_keys(progress: &BaseProgress, done: &EndingStageDone) -> Vec<String> {
    match done {
        EndingStageDone::Achievement { name } => vec![format!("e:{name}")],
        EndingStageDone::Tower { tower } => vec![format!("t{tower}")],
        EndingStageDone::Freezers { freezers } => closed_keys(progress, freezers),
        EndingStageDone::Solved { level } => vec![format!("l{level}")],
        EndingStageDone::All { all } => all.iter().flat_map(|part| stage_target_keys(progress, part)).collect(),
        EndingStageDone::Pads { .. } => Vec::new(),
    }
}

fn stage_parts(progress: &BaseProgress, achievements: i64, done: &EndingStageDone) -> Option<(usize, usize)> {
    let EndingStageDone::All { all } = done else { return None };
    Some((all.iter().filter(|part| stage_done(progress, achievements, part)).count(), all.len()))
}

fn mark_active(goals: &mut [LadderGoal]) {
    if let Some(first) = goals.iter_mut().find(|goal| !goal.done) {
        first.active = true;
    }
}

/// The goals ladder, without fog: the three endings in rank order, the achievements, Completionist.
pub fn goal_ladder(game: &Game, progress: &BaseProgress, plans: &Plans, achievements: i64) -> Vec<LadderGoal> {
    let prog = &game.prog;
    let levels = &prog.levels;
    let rules = achievement_rules(game, &progress.towers);

    let ids_of = |keys: &[String]| -> Vec<usize> { keys.iter().filter_map(|key| plans.graph.id(key)).collect() };
    let unsolved = |level_ids: &[usize]| -> Vec<usize> { level_ids.iter().copied().filter(|&i| progress.state[i] != LevelState::Solved).collect() };
    let goal = |mut fields: LadderGoal, target_keys: Vec<String>| -> LadderGoal {
        fields.targets = if fields.done { Vec::new() } else { ids_of(&target_keys) };
        fields.active = false;
        fields
    };

    let mut endings: Vec<LadderGoal> = ENDINGS
        .iter()
        .enumerate()
        .map(|(ending, (_, name))| {
            let level = levels.iter().position(|candidate| candidate.a.as_deref() == Some(*name));
            let target_keys = level.map(|l| vec![format!("l{l}")]).unwrap_or_default();
            let mut fields = LadderGoal::new(format!("ending:{name}"), GoalKind::Ending, has_achievement(achievements, name));
            fields.ending = Some(ending);
            fields.name = Some(name.to_string());
            goal(fields, target_keys)
        })
        .collect();

    let mut tower_goals: Vec<LadderGoal> = progress
        .towers
        .iter()
        .enumerate()
        .map(|(ti, tower)| {
            let mut fields = LadderGoal::new(format!("tower:{ti}"), GoalKind::Tower, tower.active);
            fields.tower = Some(ti);
            goal(fields, vec![format!("t{ti}")])
        })
        .collect();

    let mut antipode_goals: Vec<LadderGoal> = Vec::new();
    for (room, gold_room) in prog.gold_rooms.iter().enumerate() {
        let tower = gold_room.tower;
        if tower >= progress.towers.len() {
            continue;
        }
        let visited = progress.tst[gold_room.endpoint].disc;
        let mut fields = LadderGoal::new(format!("tower:{tower}"), GoalKind::Antipode, visited);
        fields.tower = Some(tower);
        fields.room = Some(room);
        antipode_goals.push(goal(fields, vec![format!("p{room}")]));
    }
    antipode_goals.sort_by_key(|g| g.tower);

    let mut stage_lists: Vec<Vec<LadderGoal>> = endings
        .iter()
        .map(|ending| {
            let name = ending.name.as_deref().unwrap();
            let Some(row) = prog.ending_stages.iter().find(|candidate| candidate.ending == name) else { return Vec::new() };
            row.stages
                .iter()
                .enumerate()
                .map(|(position, stage)| {
                    let done = stage_done(progress, achievements, &stage.done);
                    let target_keys = stage_target_keys(progress, &stage.done);
                    use crate::data::EndingStageName::*;
                    match &stage.name {
                        Tower { tower } => {
                            let mut fields = LadderGoal::new(format!("tower:{tower}"), GoalKind::Tower, done);
                            fields.tower = Some(*tower);
                            goal(fields, target_keys)
                        }
                        other => {
                            let mut fields = LadderGoal::new(format!("stage:{name}:{position}"), GoalKind::Stage, done);
                            fields.seen = stage.seen.clone();
                            fields.parts = stage_parts(progress, achievements, &stage.done);
                            match other {
                                Area { area } => fields.area = Some(*area),
                                Route { route } => fields.route = Some(*route),
                                Level { level } => fields.level = Some(*level),
                                Tower { .. } => unreachable!(),
                            }
                            goal(fields, target_keys)
                        }
                    }
                })
                .collect()
        })
        .collect();

    let achievement_keys = |name: &str| -> Vec<String> {
        let Some(rule) = rules.get(name) else { return Vec::new() };
        if let Some(tower) = rule.tower {
            return vec![format!("t{tower}")];
        }
        if let Some(levels) = &rule.levels {
            return unsolved(levels).iter().map(|i| format!("l{i}")).collect();
        }
        vec![format!("e:{name}")]
    };

    let mut achievement_goals: Vec<LadderGoal> = achievement_names()
        .into_iter()
        .filter(|name| name != "COMPLETIONIST")
        .map(|name| {
            let mut fields = LadderGoal::new(format!("achievement:{name}"), GoalKind::Achievement, has_achievement(achievements, &name));
            let keys = achievement_keys(&name);
            fields.name = Some(name);
            goal(fields, keys)
        })
        .collect();

    let graph = route_graph(plans);
    let roles_of = |targets: &[usize]| goal_roles(game, plans, &graph, targets);

    // roles of the towers, antipodes and stages first (the ladder goals' roles follow below)
    for g in tower_goals.iter_mut().chain(antipode_goals.iter_mut()).chain(stage_lists.iter_mut().flatten()) {
        g.roles = Some(roles_of(&g.targets));
    }

    // an ending not earned asks for its stages not done besides its own level, so its roles reach the levels that
    // lead into them
    for (position, ending) in endings.iter_mut().enumerate() {
        if stage_lists[position].is_empty() {
            continue;
        }
        if !ending.done {
            for stage in &stage_lists[position] {
                for &id in &stage.targets {
                    if !ending.targets.contains(&id) {
                        ending.targets.push(id);
                    }
                }
            }
        }
    }
    for ending in endings.iter_mut() {
        ending.roles = Some(roles_of(&ending.targets));
    }

    let mut achievements_goal = LadderGoal::new("achievements".into(), GoalKind::Achievements, achievement_goals.iter().all(|c| c.done));
    achievements_goal.targets = achievement_goals.iter().flat_map(|c| c.targets.iter().copied()).collect();
    achievements_goal.roles = Some(roles_of(&achievements_goal.targets));

    let levels_left = unsolved(&(0..levels.len()).collect::<Vec<_>>());
    let mut completionist = goal(
        LadderGoal::new("completionist".into(), GoalKind::Completionist, has_achievement(achievements, "COMPLETIONIST") || levels_left.is_empty()),
        levels_left.iter().map(|i| format!("l{i}")).collect(),
    );
    completionist.roles = Some(roles_of(&completionist.targets));

    // a tower's or an ending's achievement asks for the same as that goal
    for achievement_goal in achievement_goals.iter_mut() {
        let name = achievement_goal.name.as_deref().unwrap();
        let rule = rules.get(name);
        if let Some(tower) = rule.and_then(|rule| rule.tower) {
            achievement_goal.roles = tower_goals[tower].roles.clone();
        } else if let Some(ending) = endings.iter().find(|e| e.name.as_deref() == Some(name)) {
            achievement_goal.roles = ending.roles.clone();
        } else {
            achievement_goal.roles = Some(roles_of(&achievement_goal.targets));
        }
    }

    mark_active(&mut antipode_goals);
    for list in stage_lists.iter_mut() {
        mark_active(list);
    }
    mark_active(&mut achievement_goals);

    if !endings.is_empty() && !antipode_goals.is_empty() {
        endings[0].children = Some(antipode_goals);
    }
    for (position, list) in stage_lists.into_iter().enumerate() {
        if !list.is_empty() {
            endings[position].children = Some(list);
        }
    }
    achievements_goal.children = Some(achievement_goals);

    let mut goals = endings;
    goals.push(achievements_goal);
    goals.push(completionist);
    mark_active(&mut goals);
    goals
}

/// The goal the ladder starts at: the first one not done, else None.
pub fn active_goal(goals: &[LadderGoal]) -> Option<&LadderGoal> {
    goals.iter().find(|goal| goal.active)
}
