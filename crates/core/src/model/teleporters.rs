//! Teleporter states from the save.

use serde::Serialize;

use crate::save::{latest_f32, latest_flag, LatestValues};

use super::game::Game;

/// A teleporter's state: enabled, and discovered.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct TeleporterState {
    pub en: bool,
    pub disc: bool,
}

/// Per teleporter, its latest state, else its level-data one.
pub fn teleporter_states_of(game: &Game, latest: Option<&LatestValues>) -> Vec<TeleporterState> {
    game.prog
        .teleporters
        .iter()
        .map(|teleporter| TeleporterState {
            en: latest_f32(latest, teleporter.pid, "enabled_t_target", teleporter.en as f32) > 0.0,
            disc: latest_flag(latest, teleporter.pid, "discovered", teleporter.default_discovered()),
        })
        .collect()
}
