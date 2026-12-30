//! Save files: `Status.sokoban_status`, `<level>.history` and the latest entity values a history
//! holds. The files are only ever read.

pub mod history;
pub mod latest;
pub mod status;

pub use history::{parse_history, History, HistoryError, OceanChange, UndoAction};
pub use latest::{latest_any_nonzero, latest_f32, latest_flag, LatestValues, FOG_TYPE, LATEST_TYPES};
pub use status::{apollo_seconds, apollo_unix_millis, duration_text, parse_status, Status, StatusError, StatusLevel};

use crate::data::Progress;

/// The fog region states of a new campaign, per fog entity pid: the regions the game shows from the
/// start cleared, the rest hidden. A save's history only holds the regions cleared since, so these
/// are its starting point too.
pub fn start_fog_states(progress: &Progress) -> std::collections::HashMap<u32, Vec<u8>> {
    let fog = &progress.fog;
    let [columns, rows] = fog.grid.count;
    let region_count = columns * rows;
    let mut states_by_pid = std::collections::HashMap::new();
    for (pid, regions) in &fog.start.regions {
        let pid: u32 = match pid.parse() {
            Ok(pid) => pid,
            Err(_) => continue,
        };
        let size = if fog.primary.iter().any(|primary| primary.pid == pid) { region_count } else { 1 };
        let mut states = vec![0u8; size];
        for &region in regions {
            if region < states.len() {
                states[region] = 2;
            }
        }
        states_by_pid.insert(pid, states);
    }
    states_by_pid
}

/// The history of the empty save the viewer shows before any save is loaded: no actions, and the fog
/// and hero of a new campaign.
pub fn demo_history(progress: &Progress) -> History {
    let fog = &progress.fog;
    let mut history = History { hero_key: -1, demo: true, ..Default::default() };
    history.hero = Some([fog.start.hero[0] as i32, fog.start.hero[1] as i32, fog.start.hero[2] as i32]);
    history.pins_on = fog.start.pins.clone();
    history.fog_states = start_fog_states(progress);
    history
}
