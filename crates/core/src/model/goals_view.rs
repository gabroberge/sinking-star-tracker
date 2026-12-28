//! The goals ladder as the viewer shows it, nothing under fog named or counted.

use std::collections::HashSet;

use crate::data::PadRoute;

use super::achievements::{achievement_name, has_achievement};
use super::areas::area_name;
use super::goal_roles::{goal_routes, role_for, GoalRoles, Role};
use super::goals::{GoalKind, LadderGoal};
use super::names::{freezer_noun, level_name_text};
use super::next_steps::{down_key_of, level_group, order_next_steps, static_role, LevelGroup, ShownForOrder};
use super::progress_model::ProgressModel;
use super::requirements::{RequirementKind, StepKind};
use super::towers::{tower_name, unnamed_way_name};
use super::unlocking::LevelState;

/// A goal as the viewer shows it.
#[derive(Debug, Clone)]
pub struct GoalView {
    pub key: String,
    pub kind: GoalKind,
    pub label: String,
    pub done: bool,
    pub active: bool,
    /// Found and total; None for an ending with no Antipode teleporter count.
    pub progress: Option<(usize, usize)>,
    /// What is still to do, in `unit`; None when the goal has no plan.
    pub left: Option<usize>,
    pub unit: &'static str,
    /// Whether more of it is under fog.
    pub fogged: bool,
    pub targets: Vec<usize>,
    pub roles: Option<GoalRoles>,
    pub tower: Option<usize>,
    pub name: Option<String>,
    pub ending: Option<usize>,
    /// The level a stage is named after.
    pub level: Option<usize>,
    pub children: Option<Vec<GoalView>>,
    /// The step onto an active ground tower's Antipode teleporter.
    pub next: Option<String>,
    /// Whether the first ending's child is on its cheapest plan: a ground tower's teleporter.
    pub on_plan: Option<bool>,
}

/// An unsolved level that serves a goal.
#[derive(Debug, Clone)]
pub struct GoalLevel {
    pub i: usize,
    pub group: LevelGroup,
    pub role: Option<Role>,
    pub leads_to: String,
    pub on_plan: bool,
}

/// The goals ladder as shown.
#[derive(Debug, Clone, Default)]
pub struct GoalsView {
    pub goals: Vec<GoalView>,
}

impl GoalsView {
    /// A goal by its key, a child of an ending or the achievements too; None when none has it.
    pub fn goal_by_key(&self, key: &str) -> Option<&GoalView> {
        for goal in &self.goals {
            if goal.key == key {
                return Some(goal);
            }
            if let Some(child) = goal.children.as_ref().and_then(|c| c.iter().find(|child| child.key == key)) {
                return Some(child);
            }
        }
        None
    }

    /// The goal the list and the map show: the one picked by key, else the active one, else the last.
    pub fn goal_for(&self, key: &str) -> Option<&GoalView> {
        self.goal_by_key(key).or_else(|| self.goals.iter().find(|goal| goal.active)).or_else(|| self.goals.last())
    }

    /// Every goal with its children, as the viewer lists them.
    pub fn flat(&self) -> Vec<&GoalView> {
        let mut out = Vec::new();
        for goal in &self.goals {
            out.push(goal);
            if let Some(children) = &goal.children {
                out.extend(children.iter());
            }
        }
        out
    }
}

fn tower_left(m: &ProgressModel, tower: usize) -> usize {
    m.progress.towers[tower].left()
}

fn level_id(m: &ProgressModel, level: usize) -> Option<usize> {
    m.progress.plans.graph.id(&format!("l{level}"))
}

// the levels in a requirement's plan (just itself for a level with none)
fn plan_levels(m: &ProgressModel, id: Option<usize>, into: &mut Vec<usize>, seen: &mut HashSet<usize>) {
    let Some(id) = id else { return };
    let plans = &m.progress.plans;
    let graph = &plans.graph;
    let mut add = |level: usize| {
        if seen.insert(level) {
            into.push(level);
        }
    };
    if plans.settled[id] < 0 {
        if let Some(StepKind::Level(level)) = graph.node[id].as_ref().map(|n| &n.kind) {
            add(*level);
        }
        return;
    }
    for &step in plans.steps[id].as_ref().unwrap() {
        if let Some(StepKind::Level(level)) = graph.node[step].as_ref().map(|n| &n.kind) {
            add(*level);
        }
    }
}

fn tower_levels(m: &ProgressModel, tower: usize, into: &mut Vec<usize>, seen: &mut HashSet<usize>) {
    for &level in &m.progress.towers[tower].normal {
        if m.progress.state[level] == LevelState::Solved {
            continue;
        }
        if seen.insert(level) {
            into.push(level);
        }
        plan_levels(m, level_id(m, level), into, seen);
    }
}

// the levels that serve a goal, in first-seen order
fn levels_of(m: &ProgressModel, goal: &GoalView, into: &mut Vec<usize>, seen: &mut HashSet<usize>) {
    let graph = &m.progress.plans.graph;
    let level_count = m.game.prog.levels.len();
    match goal.kind {
        GoalKind::Ending => {
            if let Some(roles) = &goal.roles {
                for i in 0..level_count {
                    if roles.l[i] != 0 && seen.insert(i) {
                        into.push(i);
                    }
                }
            }
        }
        GoalKind::Tower | GoalKind::Antipode => {
            tower_levels(m, goal.tower.unwrap(), into, seen);
            if goal.kind == GoalKind::Tower {
                for &id in &goal.targets {
                    plan_levels(m, Some(id), into, seen);
                }
            }
        }
        GoalKind::Achievement => {
            for &id in &goal.targets {
                if let Some(StepKind::Tower(tower)) = graph.node[id].as_ref().map(|n| &n.kind) {
                    tower_levels(m, *tower, into, seen);
                } else {
                    plan_levels(m, Some(id), into, seen);
                }
            }
        }
        GoalKind::Completionist => {
            for level in 0..level_count {
                if seen.insert(level) {
                    into.push(level);
                }
            }
        }
        GoalKind::Stage => {
            for &id in &goal.targets {
                plan_levels(m, Some(id), into, seen);
            }
        }
        GoalKind::Achievements => {
            for child in goal.children.as_deref().unwrap_or(&[]) {
                if child.done {
                    continue;
                }
                levels_of(m, child, into, seen);
            }
        }
    }
}

// what a requirement on a goal's chain says a level leads to, None when it says nothing or is under fog
fn describe(m: &ProgressModel, id: usize, below: usize) -> Option<String> {
    let graph = &m.progress.plans.graph;
    let node = graph.node[id].as_ref()?;
    match &node.kind {
        StepKind::Tower(tower) => {
            if !m.tower_shown(*tower) {
                return None;
            }
            Some(format!("{} · {} to go", tower_name(m.progress.towers[*tower].t), tower_left(m, *tower)))
        }
        StepKind::Gate(gate) => {
            if !m.gate_shown(*gate) {
                return None;
            }
            let place = m.gate_place(*gate);
            if place.is_empty() {
                return Some(format!("opens {}", freezer_noun(&m.game, *gate)));
            }
            Some(format!("opens {} {}", freezer_noun(&m.game, *gate), place))
        }
        StepKind::Level(level) => {
            if m.hidden[*level] {
                return None;
            }
            let unlocked = matches!(graph.node[below].as_ref().map(|n| &n.kind), Some(StepKind::Level(b)) if m.game.prog.levels[*level].req.contains(b));
            let name = level_name_text(&m.name_hidden, &m.game, *level);
            if unlocked {
                return Some(format!("unlocks {name}"));
            }
            Some(format!("opens the way to {name}"))
        }
        StepKind::Marker(name) => {
            if m.achievement_hidden(name) {
                return None;
            }
            Some(achievement_name(name))
        }
        _ => None,
    }
}

// " · one of 3 routes" for a level on some routes only, counting the routes not under fog
fn routes_text(m: &ProgressModel, goal: &GoalView, id: usize) -> String {
    let plans = &m.progress.plans;
    let graph = &plans.graph;
    let junction = goal.roles.as_ref().unwrap().weak_at[id];
    if junction < 0 || graph.kind[junction as usize] != RequirementKind::Or {
        return String::new();
    }
    let routes = goal_routes(plans, junction as usize);
    let shown = routes.iter().filter(|&&route| graph.node[route].as_ref().is_none_or(|node| m.step_shown(node))).count();
    if shown >= 2 {
        return format!(" · one of {shown} routes");
    }
    if routes.len() >= 2 {
        return " · one of several routes".to_string();
    }
    String::new()
}

fn leads_to(m: &ProgressModel, goal: &GoalView, level: usize) -> String {
    if goal.kind == GoalKind::Completionist {
        return goal_of(m, level);
    }
    let id = level_id(m, level).unwrap();
    let roles = goal.roles.as_ref().unwrap();
    if roles.need[id] == 0 {
        return String::new();
    }
    let graph = &m.progress.plans.graph;
    let mut below = id;
    let mut chain = roles.from[id];
    while chain >= 0 {
        let c = chain as usize;
        if let Some(text) = describe(m, c, below) {
            return text + &routes_text(m, goal, id);
        }
        if graph.node[c].is_some() {
            below = c;
        }
        chain = roles.from[c];
    }
    goal.label.clone() + &routes_text(m, goal, id)
}

fn on_plan_levels(m: &ProgressModel, goal: &GoalView) -> Option<HashSet<usize>> {
    if goal.kind == GoalKind::Completionist {
        return None;
    }
    let mut into = Vec::new();
    let mut seen = HashSet::new();
    for &id in &goal.targets {
        plan_levels(m, Some(id), &mut into, &mut seen);
    }
    Some(seen)
}

fn required_shown(m: &ProgressModel, kind: char, id: usize) -> bool {
    let shown = if kind == 'l' { !m.hidden[id] } else { m.gate_shown(id) };
    shown && static_role(&m.game, kind, id) == Some(Role::Req)
}

// why a Next steps level is next, as the goals it leads to (none under fog)
fn goal_of(m: &ProgressModel, level: usize) -> String {
    let Some(step) = m.progress.needed[level].as_ref() else { return String::new() };
    let levels = &m.game.prog.levels;
    let mut ending = String::new();
    if let Some(e) = step.ending {
        if m.endings[e].shown {
            ending = format!("Toward {}", achievement_name(&m.endings[e].name));
        }
    }
    let mut shown_towers: Vec<(usize, usize)> = step.towers.iter().copied().filter(|(tower, _)| m.tower_shown(*tower)).collect();
    shown_towers.sort_by_key(|(_, left)| *left);
    let mut tower_text = String::new();
    if let Some((tower, left)) = shown_towers.first() {
        tower_text = format!("{} · {} to go", tower_name(m.progress.towers[*tower].t), left);
    }
    if !ending.is_empty() && !tower_text.is_empty() {
        return format!("{ending} · {tower_text}");
    }
    if !ending.is_empty() {
        return ending;
    }
    if !tower_text.is_empty() {
        return tower_text;
    }
    let down: Vec<(char, usize)> = step.down.iter().map(|key| down_key_of(key)).collect();
    let down_levels = down.iter().filter(|(kind, _)| *kind == 'l').map(|(_, l)| *l);
    let achievement_level = std::iter::once(level).chain(down_levels).find(|&candidate| levels[candidate].a.as_deref().is_some_and(|a| !m.hidden[candidate] && !has_achievement(m.status().achievements, a)));
    if let Some(candidate) = achievement_level {
        return achievement_name(levels[candidate].a.as_deref().unwrap());
    }
    let required: Vec<(char, usize)> = down.iter().copied().filter(|(kind, id)| required_shown(m, *kind, *id)).collect();
    if let Some((kind, id)) = required.first() {
        let more = if required.len() > 1 { format!(" +{}", required.len() - 1) } else { String::new() };
        if *kind == 'l' {
            if m.name_hidden[*id] {
                return format!("Required level{more}");
            }
            return format!("Required {}{more}", levels[*id].n);
        }
        let place = m.gate_place(*id);
        let place_note = if place.is_empty() { String::new() } else { format!(" · {place}") };
        return format!("Required {}{place_note}{more}", freezer_noun(&m.game, *id));
    }
    if static_role(&m.game, 'l', level) == Some(Role::Req) {
        return "Required level".to_string();
    }
    String::new()
}

fn steps_left(m: &ProgressModel, goal: &LadderGoal) -> (Option<usize>, bool) {
    if goal.done {
        return (Some(0), false);
    }
    let plans = &m.progress.plans;
    let Some(&id) = goal.targets.first() else { return (None, false) };
    if plans.settled[id] < 0 {
        return (None, false);
    }
    let mut left = 0;
    let mut fogged = false;
    for &step in plans.steps[id].as_ref().unwrap() {
        if m.step_shown(plans.graph.node[step].as_ref().unwrap()) {
            left += 1;
        } else {
            fogged = true;
        }
    }
    (Some(left), fogged)
}

fn base_goal(raw: &LadderGoal, label: String, progress: Option<(usize, usize)>, unit: &'static str, fogged: bool) -> GoalView {
    GoalView {
        key: raw.key.clone(),
        kind: raw.kind,
        label,
        done: raw.done,
        active: raw.active,
        progress,
        left: progress.map(|(found, total)| total.saturating_sub(found)),
        unit,
        fogged,
        targets: raw.targets.clone(),
        roles: raw.roles.clone(),
        tower: raw.tower,
        name: raw.name.clone(),
        ending: raw.ending,
        level: None,
        children: None,
        next: None,
        on_plan: None,
    }
}

fn antipode_goal(m: &ProgressModel, raw: &LadderGoal, ending_plan: Option<&[usize]>) -> GoalView {
    let tower = &m.progress.towers[raw.tower.unwrap()];
    let name = tower_name(tower.t);
    let mut goal = base_goal(raw, name.clone(), Some((tower.solved_normal.min(tower.req), tower.req)), "levels", false);
    goal.next = None;
    if tower.active && !raw.done {
        goal.next = Some(format!("Antipode teleporter · {name}"));
    }
    goal.on_plan = Some(raw.done || ending_plan.is_none_or(|plan| raw.targets.first().is_some_and(|t| plan.contains(t))));
    goal
}

fn teleporter_sign_of(m: &ProgressModel) -> (Option<usize>, usize) {
    let signs = &m.game.prog.signs;
    let index = signs.iter().position(|sign| sign.gold.is_some_and(|g| g != 0) && sign.tower.is_none());
    match index {
        Some(i) => (Some(i), signs[i].gold.unwrap_or(0) as usize),
        None => (None, 0),
    }
}

fn set_first_open_active(children: &mut [GoalView]) {
    let first = children.iter().position(|child| !child.done);
    for (i, child) in children.iter_mut().enumerate() {
        child.active = Some(i) == first;
    }
}

fn add_antipodes(m: &ProgressModel, goal: &mut GoalView, raw: &LadderGoal, raw_children: &[&LadderGoal]) {
    let plans = &m.progress.plans;
    let (sign_index, needed) = teleporter_sign_of(m);
    let visited = raw_children.iter().filter(|child| child.done).count();
    let sign_met = visited >= needed;
    let mut ending_plan: Option<&[usize]> = None;
    if let Some(&id) = raw.targets.first() {
        if plans.settled[id] >= 0 {
            ending_plan = plans.steps[id].as_deref();
        }
    }
    let teleporters_on_plan = raw_children.iter().any(|child| ending_plan.is_some_and(|plan| child.targets.first().is_some_and(|t| plan.contains(t))));
    if !sign_met && !teleporters_on_plan {
        ending_plan = None;
    }
    let shown: Vec<&LadderGoal> = raw_children.iter().copied().filter(|child| m.tower_shown(child.tower.unwrap())).collect();
    let children: Vec<GoalView> = shown.iter().map(|child| antipode_goal(m, child, ending_plan)).collect();
    let (mut on_plan, off_plan): (Vec<GoalView>, Vec<GoalView>) = children.into_iter().partition(|child| child.on_plan == Some(true));
    on_plan.extend(off_plan);
    set_first_open_active(&mut on_plan);
    goal.children = Some(on_plan);

    let sign_shown = sign_index.is_some_and(|si| m.sign_set.contains(&si));
    if raw.done || sign_met || !sign_shown {
        return;
    }
    goal.progress = Some((visited, needed));
    if shown.len() < raw_children.len() {
        goal.fogged = true;
    }
}

fn way_route(m: &ProgressModel, route: usize) -> (usize, usize) {
    let r: &PadRoute = &m.game.prog.pad_routes[route];
    (r.area.unwrap(), r.tower.unwrap())
}

fn stage_shown(m: &ProgressModel, child: &LadderGoal) -> bool {
    if child.kind == GoalKind::Tower {
        return m.tower_shown(child.tower.unwrap());
    }
    if let Some(route) = child.route {
        return m.tower_shown(way_route(m, route).1);
    }
    if child.seen.iter().any(|&pad| m.progress.tst[pad].disc) {
        return true;
    }
    if let Some(area) = child.area {
        return m.area_shown(area);
    }
    !m.hidden[child.level.unwrap()]
}

fn way_stage_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let (area, tower) = way_route(m, raw.route.unwrap());
    if m.area_shown(area) {
        return base_goal(raw, area_name(&m.game.prog.areas[area]), None, "levels", false);
    }
    base_goal(raw, unnamed_way_name(m.progress.towers[tower].t), None, "levels", false)
}

fn stage_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    if raw.route.is_some() {
        return way_stage_goal(m, raw);
    }
    if let Some(area) = raw.area {
        return base_goal(raw, area_name(&m.game.prog.areas[area]), raw.parts, "levels", false);
    }
    let level = raw.level.unwrap();
    let mut goal = base_goal(raw, level_name_text(&m.name_hidden, &m.game, level), None, "levels", false);
    goal.level = Some(level);
    goal
}

fn add_stages(m: &ProgressModel, goal: &mut GoalView, raw_children: &[&LadderGoal]) {
    let shown: Vec<&LadderGoal> = raw_children.iter().copied().filter(|child| stage_shown(m, child)).collect();
    let mut children: Vec<GoalView> = shown.iter().map(|child| if child.kind == GoalKind::Tower { tower_goal(m, child) } else { stage_goal(m, child) }).collect();
    set_first_open_active(&mut children);
    goal.children = Some(children);
    if shown.len() < raw_children.len() {
        goal.fogged = true;
    }
}

fn ending_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let mut goal = base_goal(raw, achievement_name(raw.name.as_deref().unwrap()), None, "steps", false);
    let (left, fogged) = steps_left(m, raw);
    goal.left = left;
    goal.fogged = fogged;
    let Some(children) = &raw.children else { return goal };
    let antipodes: Vec<&LadderGoal> = children.iter().filter(|c| c.kind == GoalKind::Antipode).collect();
    let stages: Vec<&LadderGoal> = children.iter().filter(|c| matches!(c.kind, GoalKind::Tower | GoalKind::Stage)).collect();
    if !antipodes.is_empty() {
        add_antipodes(m, &mut goal, raw, &antipodes);
    }
    if !stages.is_empty() {
        add_stages(m, &mut goal, &stages);
    }
    goal
}

fn tower_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let tower = &m.progress.towers[raw.tower.unwrap()];
    base_goal(raw, tower_name(tower.t), Some((tower.solved_normal.min(tower.req), tower.req)), "levels", false)
}

fn achievement_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let name = raw.name.as_deref().unwrap();
    let rule = m.achievement_rules.get(name);
    let mut progress: (usize, usize) = (if raw.done { 1 } else { 0 }, 1);
    let mut unit = "achievements";
    let mut tower = None;
    if let Some(t) = rule.and_then(|r| r.tower) {
        let tp = &m.progress.towers[t];
        progress = (tp.solved_normal.min(tp.req), tp.req);
        unit = "levels";
        tower = Some(t);
    } else if let Some(levels) = rule.and_then(|r| r.levels.as_ref()) {
        let solved = levels.iter().filter(|&&l| m.progress.state[l] == LevelState::Solved).count();
        progress = (solved, levels.len());
        unit = "levels";
    }
    if raw.done {
        progress = (progress.1, progress.1);
    }
    let mut goal = base_goal(raw, achievement_name(name), Some(progress), unit, false);
    goal.tower = tower;
    goal
}

fn achievements_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let raw_children = raw.children.as_deref().unwrap_or(&[]);
    let shown: Vec<&LadderGoal> = raw_children.iter().filter(|child| !m.achievement_hidden(child.name.as_deref().unwrap())).collect();
    let mut children: Vec<GoalView> = shown.iter().map(|child| achievement_goal(m, child)).collect();
    set_first_open_active(&mut children);
    let done = children.iter().filter(|c| c.done).count();
    let mut goal = base_goal(raw, "Achievements".into(), Some((done, children.len())), "achievements", shown.len() < raw_children.len());
    goal.children = Some(children);
    goal
}

fn completionist_goal(m: &ProgressModel, raw: &LadderGoal) -> GoalView {
    let levels = m.game.prog.levels.len();
    let shown = (0..levels).filter(|&i| !m.hidden[i]).count();
    base_goal(raw, achievement_name("COMPLETIONIST"), Some((m.progress.solved, shown)), "levels", shown < levels)
}

impl GoalsView {
    pub fn build(m: &ProgressModel) -> GoalsView {
        let goals = m
            .progress
            .goals
            .iter()
            .filter(|raw| raw.kind != GoalKind::Ending || m.endings[raw.ending.unwrap()].shown)
            .map(|raw| match raw.kind {
                GoalKind::Ending => ending_goal(m, raw),
                GoalKind::Achievements => achievements_goal(m, raw),
                _ => completionist_goal(m, raw),
            })
            .collect();
        GoalsView { goals }
    }
}

impl ProgressModel {
    /// The unsolved levels not under fog that serve the goal, in list order.
    pub fn goal_levels(&self, goal: &GoalView) -> Vec<GoalLevel> {
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        levels_of(self, goal, &mut all, &mut seen);
        let ids: Vec<usize> = all.into_iter().filter(|&level| self.progress.state[level] != LevelState::Solved && !self.hidden[level]).collect();
        let on_plan = on_plan_levels(self, goal);
        let level_shown = |level: usize| !self.hidden[level];
        let gate_shown = |gate: usize| self.gate_shown(gate);
        let tower_shown = |tower: usize| self.tower_shown(tower);
        let dist = |level: usize| self.hero_dist(level);
        let shown = ShownForOrder { level: &level_shown, gate: &gate_shown, tower: &tower_shown, dist: &dist };
        order_next_steps(&self.game, &self.progress.needed, &self.progress.state, &ids, &shown, goal.roles.as_ref())
            .into_iter()
            .map(|level| GoalLevel {
                i: level,
                group: level_group(self.progress.state[level]),
                role: role_for(goal.roles.as_ref(), 'l', level),
                leads_to: leads_to(self, goal, level),
                on_plan: on_plan.as_ref().is_none_or(|plan| plan.contains(&level)),
            })
            .collect()
    }

    /// Whether fog hides an unsolved level that serves the goal.
    pub fn goal_levels_fogged(&self, goal: &GoalView) -> bool {
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        levels_of(self, goal, &mut all, &mut seen);
        all.iter().any(|&level| self.progress.state[level] != LevelState::Solved && self.hidden[level])
    }

    fn solved_levels_of(&self, goal: &GoalView, into: &mut HashSet<usize>) {
        match goal.kind {
            GoalKind::Tower | GoalKind::Antipode => into.extend(self.progress.towers[goal.tower.unwrap()].normal.iter().copied()),
            GoalKind::Achievement => {
                if let Some(rule) = self.achievement_rules.get(goal.name.as_deref().unwrap()) {
                    if let Some(tower) = rule.tower {
                        into.extend(self.progress.towers[tower].normal.iter().copied());
                    } else if let Some(levels) = &rule.levels {
                        into.extend(levels.iter().copied());
                    }
                }
            }
            GoalKind::Achievements => {
                for child in goal.children.as_deref().unwrap_or(&[]) {
                    self.solved_levels_of(child, into);
                }
            }
            GoalKind::Stage => {
                if let Some(level) = goal.level {
                    into.insert(level);
                }
            }
            _ => into.extend(0..self.game.prog.levels.len()),
        }
    }

    /// The solved levels not under fog in a goal's scope, ascending.
    pub fn goal_solved(&self, goal: &GoalView) -> Vec<usize> {
        let mut into = HashSet::new();
        self.solved_levels_of(goal, &mut into);
        let mut out: Vec<usize> = into.into_iter().filter(|&level| self.progress.state[level] == LevelState::Solved && !self.hidden[level]).collect();
        out.sort_unstable();
        out
    }

    /// The list order of unsolved levels not under fog, for a goal (None: the static roles).
    pub fn order_levels(&self, ids: &[usize], goal: Option<&GoalView>) -> Vec<usize> {
        let level_shown = |level: usize| !self.hidden[level];
        let gate_shown = |gate: usize| self.gate_shown(gate);
        let tower_shown = |tower: usize| self.tower_shown(tower);
        let dist = |level: usize| self.hero_dist(level);
        let shown = ShownForOrder { level: &level_shown, gate: &gate_shown, tower: &tower_shown, dist: &dist };
        order_next_steps(&self.game, &self.progress.needed, &self.progress.state, ids, &shown, goal.and_then(|g| g.roles.as_ref()))
    }

    /// Why a Next steps level is next, as the goals it leads to.
    pub fn goal_text_of(&self, level: usize) -> String {
        goal_of(self, level)
    }
}
