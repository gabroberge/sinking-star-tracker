//! The loaded game data with the tables every model function reads: the progress data, `ICE`
//! (the Freezer each level is frozen in), `ROLE` (the static level roles), `SIGN_INDEX`
//! and the Freezers the level table's needs stand for.

use std::collections::HashMap;

use crate::data::*;
use crate::gamedata::mathutil::js_round;
use crate::gamedata::tables::WalkRoles;

use super::level_freezers::{need_freezers_of, FreezerWorld, NeedFreezers};

/// The static level roles of the embedded table (`assets/walk-roles.json`),
/// resolved to indices: need 2 Required, 1 Required as one of several, 0 Optional, per level and
/// Freezer; and the Freezers each Freezer and Sign sits behind (a Sign the walk never faces: None).
#[derive(Debug, Clone)]
pub struct StaticRoles {
    pub need_l: Vec<u8>,
    pub need_g: Vec<u8>,
    pub bg_g: Vec<Vec<usize>>,
    pub bg_s: Vec<Option<Vec<usize>>>,
    /// How many levels, Freezers and Signs of the loaded data the table has no entry for.
    pub unmatched: usize,
}

impl StaticRoles {
    pub fn resolve(roles: &WalkRoles, prog: &Progress) -> StaticRoles {
        let freezer_index: HashMap<u32, usize> = prog.freezers.iter().enumerate().map(|(i, f)| (f.pid, i)).collect();
        let mut unmatched = 0;
        let need_l = prog
            .levels
            .iter()
            .map(|level| match roles.need_l.get(&level.n) {
                Some(need) => *need,
                None => {
                    unmatched += 1;
                    0
                }
            })
            .collect();
        let need_g = prog
            .freezers
            .iter()
            .map(|freezer| match roles.need_g.get(&freezer.pid.to_string()) {
                Some(need) => *need,
                None => {
                    unmatched += 1;
                    0
                }
            })
            .collect();
        let indices = |pids: &[crate::gamedata::tables::PidText]| -> Vec<usize> {
            let mut out: Vec<usize> = pids.iter().filter_map(|pid| freezer_index.get(&pid.pid()).copied()).collect();
            out.sort_unstable();
            out
        };
        let bg_g = prog
            .freezers
            .iter()
            .map(|freezer| match roles.bg_g.get(&freezer.pid.to_string()) {
                Some(pids) => indices(pids),
                None => {
                    unmatched += 1;
                    Vec::new()
                }
            })
            .collect();
        let bg_s = prog
            .signs
            .iter()
            .map(|sign| match roles.bg_s.get(&sign.pid.to_string()) {
                Some(Some(pids)) => Some(indices(pids)),
                Some(None) => None,
                None => {
                    unmatched += 1;
                    None
                }
            })
            .collect();
        StaticRoles { need_l, need_g, bg_g, bg_s, unmatched }
    }
}

/// Everything the model reads about the game: the generated data and the tables derived from it once.
#[derive(Debug)]
pub struct Game {
    pub build: BuildInfo,
    pub prog: Progress,
    pub world: WorldLite,
    pub roles: Option<StaticRoles>,
    /// Per level, the Freezer whose cell holds its entrance (the level is frozen in it until it opens).
    pub ice: Vec<Option<usize>>,
    /// Per level, per group of its needs, per need, the Freezer the need stands for.
    pub need_freezers: NeedFreezers,
    /// Sign index by pid.
    pub sign_index: HashMap<u32, usize>,
    /// Per level, the levels that require it; a level enabled in the level data requires none.
    pub unlocks: Vec<Vec<usize>>,
    /// Per level, the key of the map layer it is on.
    pub level_layers: Vec<String>,
}

fn rounded_key(p: &Position) -> (i64, i64, i64) {
    (js_round(p[0]) as i64, js_round(p[1]) as i64, js_round(p[2]) as i64)
}

/// Per level, the index of the Freezer whose cell holds its entrance.
pub fn ice_of(prog: &Progress) -> Vec<Option<usize>> {
    let mut freezer_at: HashMap<(i64, i64, i64), usize> = HashMap::new();
    for (i, freezer) in prog.freezers.iter().enumerate() {
        freezer_at.insert(rounded_key(&freezer.p), i);
    }
    prog.levels.iter().map(|level| freezer_at.get(&rounded_key(&level.p)).copied()).collect()
}

/// Per level, the levels requiring it; a level enabled in the level data requires none.
pub fn unlocks_of(prog: &Progress) -> Vec<Vec<usize>> {
    let mut unlocks = vec![Vec::new(); prog.levels.len()];
    for (i, level) in prog.levels.iter().enumerate() {
        if level.is_enabled() {
            continue;
        }
        for &j in &level.req {
            unlocks[j].push(i);
        }
    }
    unlocks
}

impl Game {
    pub fn new(data: GameData) -> Game {
        let GameData { build, progress, world } = data;
        let roles = Some(StaticRoles::resolve(WalkRoles::embedded(), &progress));
        let ice = ice_of(&progress);
        let grid_size = Some(progress.world.grid.size).map(|s| [s[0] as f64, s[1] as f64]);
        let need_freezers = need_freezers_of(&FreezerWorld { levels: &progress.levels, freezers: &progress.freezers, grid_size });
        let sign_index = progress.signs.iter().enumerate().map(|(i, sign)| (sign.pid, i)).collect();
        let unlocks = unlocks_of(&progress);
        let level_layers = progress.levels.iter().map(|level| progress.map.layer_key_of(level.p[2]).to_string()).collect();
        Game { build, prog: progress, world, roles, ice, need_freezers, sign_index, unlocks, level_layers }
    }

    /// The map layer a height is on.
    pub fn map_layer_of(&self, z: f64) -> &str {
        self.prog.map.layer_key_of(z)
    }

    /// The wrap widths of the world in x and y.
    pub fn grid_size(&self) -> [f64; 2] {
        let size = self.prog.world.grid.size;
        [size[0] as f64, size[1] as f64]
    }

    pub fn tower_index_of_pid(&self, pid: u32) -> Option<usize> {
        self.prog.towers.iter().position(|tower| tower.pid == pid)
    }
}
