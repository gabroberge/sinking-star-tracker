//! The state of one drawn progress view, shared by its parts: the model, the goal the list and the map show with its
//! levels, the list filter and what it keeps.

use std::collections::HashMap;
use std::sync::Arc;

use sinking_star_tracker_core::data::{Position, FOG_LAYER_KEYS};
use sinking_star_tracker_core::model::goal_roles::Role;
use sinking_star_tracker_core::model::goals_view::GoalView;
use sinking_star_tracker_core::model::next_steps::LevelGroup;
use sinking_star_tracker_core::model::unlocking::LevelState;
use sinking_star_tracker_core::model::{Game, ProgressModel};

use crate::state::Filters;

/// A level of the goal as the list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListGroup {
    Playable,
    Blocked,
    Locked,
    Solved,
}

impl ListGroup {
    pub fn of(group: LevelGroup) -> ListGroup {
        match group {
            LevelGroup::Playable => ListGroup::Playable,
            LevelGroup::Blocked => ListGroup::Blocked,
            LevelGroup::Locked => ListGroup::Locked,
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            ListGroup::Playable => "Play now",
            ListGroup::Blocked => "Not reachable yet",
            ListGroup::Locked => "Locked",
            ListGroup::Solved => "Solved",
        }
    }
}

pub const GROUP_ORDER: [ListGroup; 4] = [ListGroup::Playable, ListGroup::Blocked, ListGroup::Locked, ListGroup::Solved];

#[derive(Debug, Clone)]
pub struct ListedLevel {
    pub group: ListGroup,
    pub role: Option<Role>,
    pub leads_to: String,
    pub on_plan: bool,
}

fn cell_key(p: &Position) -> (i64, i64, i64) {
    (p[0].round() as i64, p[1].round() as i64, p[2].round() as i64)
}

/// Text comparison for sorting: case-insensitive, with numbers in order.
pub fn compare_text(a: &str, b: &str) -> std::cmp::Ordering {
    let la = a.to_lowercase();
    let lb = b.to_lowercase();
    let mut ia = la.chars().peekable();
    let mut ib = lb.chars().peekable();
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut na = String::new();
                    while let Some(c) = ia.peek().copied().filter(|c| c.is_ascii_digit()) {
                        na.push(c);
                        ia.next();
                    }
                    let mut nb = String::new();
                    while let Some(c) = ib.peek().copied().filter(|c| c.is_ascii_digit()) {
                        nb.push(c);
                        ib.next();
                    }
                    let va: u64 = na.parse().unwrap_or(0);
                    let vb: u64 = nb.parse().unwrap_or(0);
                    if va != vb {
                        return va.cmp(&vb);
                    }
                } else {
                    if ca != cb {
                        return ca.cmp(&cb);
                    }
                    ia.next();
                    ib.next();
                }
            }
        }
    }
}

pub struct ViewContext {
    pub model: Arc<ProgressModel>,
    pub game: Arc<Game>,
    pub filters: Filters,
    /// Per level, the Freezer on its entrance cell; per such Freezer, its level.
    pub ice_of: Vec<Option<usize>>,
    pub ice_level: HashMap<usize, usize>,
    /// Per tower name, its first tower.
    pub tower_at: HashMap<u32, usize>,
    pub low_names: Vec<String>,
    /// The goal the list and the map show, and its levels.
    pub goal: Option<GoalView>,
    pub entries: HashMap<usize, ListedLevel>,
    pub goal_ids: Vec<usize>,
    pub matches: Vec<bool>,
    /// The levels the filter keeps, on every layer: the ones the list shows.
    pub list: Vec<usize>,
    /// The layer the map shows.
    pub map_layer: Option<String>,
    pub selected: Option<usize>,
    pub full_chain: bool,
}

impl ViewContext {
    pub fn new(model: Arc<ProgressModel>, filters: Filters, map_layer: Option<String>, selected: Option<usize>, full_chain: bool) -> ViewContext {
        let game = model.game.clone();
        let mut gate_at_cell = HashMap::new();
        for &freezer in &model.totals.gates {
            gate_at_cell.insert(cell_key(&game.prog.freezers[freezer].p), freezer);
        }
        let ice_of: Vec<Option<usize>> = game.prog.levels.iter().map(|level| gate_at_cell.get(&cell_key(&level.p)).copied()).collect();
        let mut ice_level = HashMap::new();
        for (level, freezer) in ice_of.iter().enumerate() {
            if let Some(freezer) = freezer {
                ice_level.insert(*freezer, level);
            }
        }
        let mut tower_at = HashMap::new();
        for (i, tower) in model.progress.towers.iter().enumerate() {
            tower_at.entry(tower.t).or_insert(i);
        }
        let low_names = game.prog.levels.iter().map(|level| level.n.to_lowercase()).collect();
        let mut context = ViewContext {
            model,
            game,
            filters,
            ice_of,
            ice_level,
            tower_at,
            low_names,
            goal: None,
            entries: HashMap::new(),
            goal_ids: Vec::new(),
            matches: Vec::new(),
            list: Vec::new(),
            map_layer,
            selected,
            full_chain,
        };
        context.apply();
        context
    }

    /// The goal, the matches and the list follow the filters.
    pub fn apply(&mut self) {
        self.load_goal();
        self.matches = (0..self.game.prog.levels.len()).map(|i| self.match_now(i)).collect();
        self.list = self.listed_levels();
    }

    pub fn state(&self, level: usize) -> LevelState {
        self.model.progress.state[level]
    }

    pub fn hidden(&self, level: usize) -> bool {
        self.model.hidden[level]
    }

    pub fn name_hidden(&self, level: usize) -> bool {
        self.model.name_hidden[level]
    }

    /// A level names its area only while that area is shown.
    pub fn area_of(&self, level: usize) -> Option<usize> {
        let area = self.model.level_area[level]?;
        if !self.model.area_shown(area) {
            return None;
        }
        Some(area)
    }

    pub fn gate_shown(&self, freezer: usize) -> bool {
        let f = &self.game.prog.freezers[freezer];
        self.model.shown_at(FOG_LAYER_KEYS.get(f.l as usize).copied(), &f.p)
    }

    pub fn sign_on(&self, sign: usize) -> bool {
        self.model.sign_set.contains(&sign)
    }

    pub fn layer_of(&self, level: usize) -> &str {
        &self.game.level_layers[level]
    }

    pub fn in_view(&self, level: usize) -> bool {
        match &self.map_layer {
            None => true,
            Some(layer) => self.layer_of(level) == layer,
        }
    }

    fn load_goal(&mut self) {
        self.goal = self.model.goal_for(&self.filters.goal).cloned();
        self.entries.clear();
        if let Some(goal) = &self.goal {
            if !self.filters.shows_all() {
                for entry in self.model.goal_levels(goal) {
                    self.entries.insert(entry.i, ListedLevel { group: ListGroup::of(entry.group), role: entry.role, leads_to: entry.leads_to, on_plan: entry.on_plan });
                }
                for solved in self.model.goal_solved(goal) {
                    self.entries.insert(solved, ListedLevel { group: ListGroup::Solved, role: None, leads_to: String::new(), on_plan: true });
                }
            }
        }
        // the entries keep the model's order: goal_levels then goal_solved
        let mut ids: Vec<usize> = Vec::new();
        if let Some(goal) = &self.goal {
            if !self.filters.shows_all() {
                for entry in self.model.goal_levels(goal) {
                    if !ids.contains(&entry.i) {
                        ids.push(entry.i);
                    }
                }
                for solved in self.model.goal_solved(goal) {
                    if !ids.contains(&solved) {
                        ids.push(solved);
                    }
                }
            }
        }
        self.goal_ids = ids;
    }

    fn match_now(&self, level: usize) -> bool {
        if self.model.hidden[level] {
            return false;
        }
        if !self.filters.q.is_empty() {
            return self.low_names[level].contains(&self.filters.q);
        }
        if !self.filters.shows_all() && !self.entries.contains_key(&level) {
            return false;
        }
        let data = &self.game.prog.levels[level];
        if let Some(tower) = self.filters.tower {
            if data.t != self.model.progress.towers.get(tower).map(|t| t.t) {
                return false;
            }
        }
        if let Some(area) = self.filters.area {
            if self.model.level_area[level] != Some(area) {
                return false;
            }
        }
        if self.filters.shows_all() {
            return true;
        }
        (self.state(level) == LevelState::Solved) == (self.filters.show == crate::state::Show::Solved)
    }

    pub fn matches(&self, level: usize) -> bool {
        self.matches.get(level).copied().unwrap_or(false)
    }

    fn listed_levels(&self) -> Vec<usize> {
        if !self.filters.lists_by_name() {
            return self.goal_ids.iter().copied().filter(|&i| self.matches(i)).collect();
        }
        let mut named: Vec<usize> = Vec::new();
        let mut unnamed: Vec<usize> = Vec::new();
        for i in 0..self.game.prog.levels.len() {
            if !self.matches(i) {
                continue;
            }
            if self.model.name_hidden[i] {
                unnamed.push(i);
            } else {
                named.push(i);
            }
        }
        named.sort_by(|&a, &b| compare_text(&self.game.prog.levels[a].n, &self.game.prog.levels[b].n));
        named.extend(unnamed);
        named
    }

    pub fn is_off_plan(&self, level: usize) -> bool {
        match self.entries.get(&level) {
            Some(entry) => entry.role == Some(Role::One) && !entry.on_plan,
            None => false,
        }
    }

    pub fn tower_of(&self, level: usize) -> Option<usize> {
        let name = self.game.prog.levels[level].t?;
        self.tower_at.get(&name).copied()
    }

    pub fn tower_shown(&self, level: usize) -> bool {
        match self.tower_of(level) {
            Some(tower) => !self.model.tower_hidden[tower],
            None => false,
        }
    }

    pub fn goal_roles(&self) -> Option<&sinking_star_tracker_core::model::goal_roles::GoalRoles> {
        self.goal.as_ref().and_then(|goal| goal.roles.as_ref())
    }
}
