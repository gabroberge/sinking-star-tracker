//! The progress model of a campaign: progress, fog, areas and the totals the viewer shows.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::data::Position;
use crate::save::{History, LatestValues, Status};

use super::achievements::{achievement_rules, ending_index, has_achievement, AchievementRule, ENDINGS};
use super::areas::{active_pins, area_name, hero_area_at, level_area_of};
use super::credits::{credits_of, CreditsView};
use super::fog::Fog;
use super::game::Game;
use super::goals_view::{GoalView, GoalsView};
use super::layers::{fog_layer_key, wrap_delta};
use super::names::level_name_text;
use super::progress::CampaignProgress;
use super::requirements::{PlanStep, StepKind};
use super::totals::{totals_of, Totals, TotalsInput};
use super::unlocking::LevelState;

/// How the Reachable overlay marks a level's cells: entered by the save, reachable, or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelReach {
    Entered,
    Reachable,
    None,
}

/// An ending in rank order: whether it is earned and whether the viewer shows it.
#[derive(Debug, Clone)]
pub struct EndingStatus {
    pub name: String,
    pub earned: bool,
    pub shown: bool,
}

// added to the distance to a level on another layer, so every level on the layer is nearer than any on another
const OTHER_LAYER_DISTANCE: f64 = 1e6;

/// The saves of one campaign, parsed.
#[derive(Clone)]
pub struct CampaignSaves {
    pub status: Arc<Status>,
    pub history: Option<Arc<History>>,
    pub latest: Option<Arc<LatestValues>>,
    pub intro_latest: Option<Arc<LatestValues>>,
    /// Whether this is the empty save the viewer shows before any save is loaded.
    pub demo: bool,
}

/// Everything the viewer's progress view reads for one campaign.
pub struct ProgressModel {
    pub game: Arc<Game>,
    pub saves: CampaignSaves,
    pub progress: Arc<CampaignProgress>,
    /// Per level, whether fog hides it (with spoilers hidden).
    pub hidden: Vec<bool>,
    /// Per level, whether its name is hidden.
    pub name_hidden: Vec<bool>,
    pub tower_hidden: Vec<bool>,
    pub fog: Fog,
    pub hide: bool,
    pub no_fog: bool,
    pub pins_on: HashSet<u32>,
    /// Per level, the area it is in while that area is named; None for none.
    pub level_area: Vec<Option<usize>>,
    pub level_reach: Vec<LevelReach>,
    /// The layers the fog has uncovered; None when nothing is hidden.
    pub known: Option<Vec<String>>,
    pub totals: Totals,
    pub credits: CreditsView,
    /// The signs shown: the ones that open gates and the tower status signs not under fog.
    pub signs: Vec<usize>,
    pub sign_set: HashSet<usize>,
    pub achievement_rules: IndexMap<String, AchievementRule>,
    next_ending: Option<usize>,
    pub endings: Vec<EndingStatus>,
    pub hero: Option<[f64; 3]>,
    pub in_level: Option<usize>,
    pub on_overworld: bool,
    pub hero_area: Option<usize>,
    pub goals: GoalsView,
}

impl ProgressModel {
    /// The progress model of one campaign; `revealed`: the fogged levels the viewer clicked open.
    pub fn new(game: Arc<Game>, saves: CampaignSaves, progress: Arc<CampaignProgress>, hide: bool, revealed: &HashSet<usize>) -> ProgressModel {
        let prog = &game.prog;
        let levels = &prog.levels;
        let status = &saves.status;
        let history = saves.history.as_deref();
        let latest = saves.latest.as_deref();

        let fog_data = history.map(|h| Fog::of(prog, h, crate::schema::Schema::embedded()));
        let no_fog = fog_data.is_none();
        let fog = fog_data.unwrap_or_else(|| Fog::none(prog));

        let on_overworld = !saves.demo && status.current_level == "overworld";
        let in_level = if saves.demo { None } else { levels.iter().position(|level| level.n == status.current_level) };

        let hidden: Vec<bool> = levels
            .iter()
            .enumerate()
            .map(|(i, level)| {
                if !hide || Some(i) == in_level || revealed.contains(&i) || progress.state[i] == LevelState::Solved {
                    return false;
                }
                if !no_fog {
                    return fog.level_hidden(&level.n, Some(&level.p));
                }
                !progress.state[i].is_entered()
            })
            .collect();
        let name_hidden: Vec<bool> = (0..levels.len()).map(|i| hide && !revealed.contains(&i) && progress.state[i] != LevelState::Solved).collect();
        let tower_hidden: Vec<bool> = progress.towers.iter().map(|tower| hide && !tower.active && fog.at(game.map_layer_of(tower.p[2]), tower.p[0], tower.p[1], tower.p[2])).collect();

        let pins_on = active_pins(&game, history, latest);
        let level_area: Vec<Option<usize>> = levels.iter().map(|level| level_area_of(&game, level, &pins_on)).collect();
        let known: Option<Vec<String>> = if hide { Some(fog.known_layers()) } else { None };

        let shown_at = |key: Option<&str>, p: &Position| -> bool {
            match key {
                Some(key) => !(hide && fog.at(key, p[0], p[1], p[2])),
                None => false,
            }
        };
        let totals = totals_of(
            &game,
            &TotalsInput { treasure_flags: status.treasure_flags, progress: &progress.base, hide, shown_at: &shown_at, known: known.as_deref(), tower_hidden: &tower_hidden, pins_on: &pins_on },
        );
        let credits = credits_of(&game, status, saves.intro_latest.as_deref(), hide);

        let mut signs = Vec::new();
        for (i, sign) in prog.signs.iter().enumerate() {
            if !shown_at(fog_layer_key(sign.l), &sign.p) {
                continue;
            }
            if sign.is_status() && sign.tower.is_some_and(|t| tower_hidden[t]) {
                continue;
            }
            signs.push(i);
        }
        let sign_set: HashSet<usize> = signs.iter().copied().collect();

        let achievement_rules = achievement_rules(&game, &progress.towers);
        let next_ending = ENDINGS.iter().position(|(_, name)| !has_achievement(status.achievements, name));

        let level_reach = progress
            .state
            .iter()
            .enumerate()
            .map(|(i, state)| {
                if state.is_entered() {
                    LevelReach::Entered
                } else if progress.door_reached[i] {
                    LevelReach::Reachable
                } else {
                    LevelReach::None
                }
            })
            .collect();

        let hero = history.and_then(|h| h.hero).map(|h| [h[0] as f64, h[1] as f64, h[2] as f64]);
        let mut hero_area = None;
        if on_overworld {
            let pin_area = if status.current_area_pin != 0 { prog.areas.iter().position(|area| area.pin == status.current_area_pin) } else { None };
            hero_area = pin_area.or_else(|| hero_area_at(&game, hero, &pins_on));
        }

        let mut model = ProgressModel {
            game: game.clone(),
            saves,
            progress,
            hidden,
            name_hidden,
            tower_hidden,
            fog,
            hide,
            no_fog,
            pins_on,
            level_area,
            level_reach,
            known,
            totals,
            credits,
            signs,
            sign_set,
            achievement_rules,
            next_ending,
            endings: Vec::new(),
            hero,
            in_level,
            on_overworld,
            hero_area,
            goals: GoalsView::default(),
        };
        model.endings = ENDINGS.iter().map(|(_, name)| EndingStatus { name: name.to_string(), earned: has_achievement(model.saves.status.achievements, name), shown: !model.achievement_hidden(name) }).collect();
        model.goals = GoalsView::build(&model);
        model
    }

    pub fn status(&self) -> &Status {
        &self.saves.status
    }

    pub fn demo(&self) -> bool {
        self.saves.demo
    }

    pub fn hidden_level_count(&self) -> usize {
        self.hidden.iter().filter(|h| **h).count()
    }

    pub fn shown_level_count(&self) -> usize {
        self.game.prog.levels.len() - self.hidden_level_count()
    }

    /// Whether the game names an area yet.
    pub fn area_shown(&self, area: usize) -> bool {
        !self.hide || self.pins_on.contains(&self.game.prog.areas[area].pin)
    }

    /// Whether a thing at a position on a layer (None for none) is not under fog.
    pub fn shown_at(&self, key: Option<&str>, p: &Position) -> bool {
        match key {
            Some(key) => !(self.hide && self.fog.at(key, p[0], p[1], p[2])),
            None => false,
        }
    }

    pub fn pin_on(&self, pid: u32) -> bool {
        self.pins_on.contains(&pid)
    }

    pub fn pad_disc(&self, teleporter: usize) -> bool {
        self.totals.pad_disc[teleporter]
    }

    /// With fogged things hidden, an unearned achievement is hidden while what earns it is.
    pub fn achievement_hidden(&self, name: &str) -> bool {
        if !self.hide || has_achievement(self.saves.status.achievements, name) {
            return false;
        }
        if let Some(ending) = ending_index(name) {
            return match self.next_ending {
                Some(next) => ending > next,
                None => false,
            };
        }
        let Some(rule) = self.achievement_rules.get(name) else { return false };
        if let Some(levels) = &rule.levels {
            if levels.iter().all(|&i| self.hidden[i]) {
                return true;
            }
        }
        if let Some(tower) = rule.tower {
            if self.tower_hidden[tower] {
                return true;
            }
        }
        match rule.layer {
            Some(layer) => !self.known.as_ref().is_some_and(|known| known.iter().any(|k| k == layer)),
            None => false,
        }
    }

    fn gate_pins(&self) -> HashSet<u32> {
        if self.hide {
            self.pins_on.clone()
        } else {
            self.game.prog.areas.iter().map(|area| area.pin).collect()
        }
    }

    /// The index of the area a position is in while that area is shown; None for none.
    pub fn area_index_at(&self, p: &Position) -> Option<usize> {
        hero_area_at(&self.game, Some(*p), &self.gate_pins())
    }

    /// The name of the area a position is in while that area is shown; None for none.
    pub fn area_at(&self, p: &Position) -> Option<String> {
        self.area_index_at(p).map(|area| area_name(&self.game.prog.areas[area]))
    }

    pub fn gate_area(&self, freezer: usize) -> Option<String> {
        self.area_at(&self.game.prog.freezers[freezer].p)
    }

    pub fn gate_shown(&self, freezer: usize) -> bool {
        let f = &self.game.prog.freezers[freezer];
        self.shown_at(fog_layer_key(f.l), &f.p)
    }

    pub fn tower_shown(&self, tower: usize) -> bool {
        !self.tower_hidden[tower]
    }

    /// A plan step as the player sees it: levels, gates, towers and signs under fog are left out.
    pub fn step_shown(&self, step: &PlanStep) -> bool {
        match &step.kind {
            StepKind::Level(level) => !self.hidden[*level],
            StepKind::Gate(gate) => self.gate_shown(*gate),
            StepKind::Tower(tower) => !self.tower_hidden[*tower],
            StepKind::Room(room) => {
                let target = &self.game.prog.gold_rooms[*room];
                self.totals.rooms.iter().any(|r| r.tower == target.tower && r.pad == target.pad && r.endpoint == target.endpoint)
            }
            StepKind::Access(layer) => !self.hide || self.known.as_ref().is_some_and(|known| known.iter().any(|k| k == layer)),
            StepKind::Marker(name) => !self.achievement_hidden(name),
            StepKind::Way { tower, .. } => !self.tower_hidden[*tower],
            StepKind::Sign { sign: Some(sign), .. } => self.sign_set.contains(sign),
            StepKind::Sign { sign: None, .. } => true,
        }
    }

    /// Whether the way onto a layer is shown.
    pub fn layer_shown(&self, key: &str) -> bool {
        !self.hide || self.known.as_ref().is_some_and(|known| known.iter().any(|k| k == key))
    }

    fn offset_to_level(&self, x: f64, y: f64, level: usize) -> (f64, f64) {
        let size = self.game.grid_size();
        let p = self.game.prog.levels[level].p;
        (wrap_delta(p[0] - x, size[0]), wrap_delta(p[1] - y, size[1]))
    }

    /// The distance from the hero to a level, the levels on the hero's layer first.
    pub fn hero_dist(&self, level: usize) -> f64 {
        let Some(hero) = self.hero else { return 0.0 };
        let (dx, dy) = self.offset_to_level(hero[0], hero[1], level);
        let distance = crate::gamedata::mathutil::js_hypot(dx, dy);
        if self.game.level_layers[level] == self.game.map_layer_of(hero[2]) {
            return distance;
        }
        distance + OTHER_LAYER_DISTANCE
    }

    /// The closest level not under fog to a point on a layer, those on the layer first; None when every level is
    /// under fog.
    pub fn nearest_shown_level(&self, x: f64, y: f64, layer_key: &str) -> Option<usize> {
        let mut nearest = None;
        let mut nearest_squared = f64::INFINITY;
        for level in 0..self.game.prog.levels.len() {
            if self.hidden[level] {
                continue;
            }
            let (dx, dy) = self.offset_to_level(x, y, level);
            let mut squared = dx * dx + dy * dy;
            if self.game.level_layers[level] != layer_key {
                squared += OTHER_LAYER_DISTANCE * OTHER_LAYER_DISTANCE;
            }
            if squared < nearest_squared {
                nearest = Some(level);
                nearest_squared = squared;
            }
        }
        nearest
    }

    /// A place-like name for a Freezer: its area while shown, else "near" the closest level not under fog; empty
    /// for none.
    pub fn gate_place(&self, freezer: usize) -> String {
        if let Some(area) = self.gate_area(freezer) {
            return area;
        }
        let p = self.game.prog.freezers[freezer].p;
        match self.nearest_shown_level(p[0], p[1], self.game.map_layer_of(p[2])) {
            Some(nearest) => format!("near {}", level_name_text(&self.name_hidden, &self.game, nearest)),
            None => String::new(),
        }
    }

    pub fn goal_by_key(&self, key: &str) -> Option<&GoalView> {
        self.goals.goal_by_key(key)
    }

    /// The goal the list and the map show: the one picked by key, else the active one, else the last.
    pub fn goal_for(&self, key: &str) -> Option<&GoalView> {
        self.goals.goal_for(key)
    }
}
