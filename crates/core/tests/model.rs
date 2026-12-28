//! Regression test of the progression model: the dump of the test saves against the expected dumps
//! (`ref-data/dump-default.json`, `dump-demo.json`).
//! Skipped without `ref-data/`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sinking_star_tracker_core::data::{BuildInfo, GameData, Progress, WorldLite};
use sinking_star_tracker_core::dump::{diff_values, dump_campaign, save_entry};
use sinking_star_tracker_core::model::{CampaignSaves, Game};
use sinking_star_tracker_core::save::{demo_history, parse_history, parse_status, LatestValues, Status};
use sinking_star_tracker_core::schema::Schema;

fn ref_dir() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ref-data");
    if dir.join("progress.json").exists() && dir.join("dump-default.json").exists() {
        Some(dir)
    } else {
        None
    }
}

fn load_game(dir: &Path) -> Arc<Game> {
    let progress: Progress = serde_json::from_slice(&std::fs::read(dir.join("progress.json")).unwrap()).unwrap();
    let data = GameData {
        build: BuildInfo { game_dir: String::new(), package_size: 0, package_modified_unix: 0, builder_version: "test".into(), built_at_unix: 0 },
        world: WorldLite { grid: progress.world.grid.clone(), layers: Vec::new(), level_cells: HashMap::new(), held_kinds: Vec::new() },
        progress,
    };
    Arc::new(Game::new(data))
}

fn compare(name: &str, expected: &Path, ours: &serde_json::Value) {
    let expected: serde_json::Value = serde_json::from_slice(&std::fs::read(expected).unwrap()).unwrap();
    let mut differences = Vec::new();
    let mut skipped = 0;
    diff_values(&expected, ours, name, &mut differences, &mut skipped);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../ref-data/{name}-ours.json"));
    std::fs::write(&out, serde_json::to_string_pretty(ours).unwrap()).unwrap();
    println!("{name}: {} differences, {skipped} expected keys not modelled", differences.len());
    for difference in differences.iter().take(60) {
        println!("  {}\n    ref:  {}\n    ours: {}", difference.path, difference.expected, difference.ours);
    }
    assert!(differences.is_empty(), "{name}: {} differences (see {})", differences.len(), out.display());
}

#[test]
fn default_save_matches_expected_dump() {
    let Some(dir) = ref_dir() else {
        eprintln!("ref-data missing: skipped");
        return;
    };
    let game = load_game(&dir);
    let schema = Schema::embedded();
    let folder = dir.join("saves/default");
    let status_bytes = std::fs::read(folder.join("Status.sokoban_status")).unwrap();
    let history_bytes = std::fs::read(folder.join("overworld.history")).unwrap();
    let intro_bytes = std::fs::read(folder.join("intro.history")).unwrap();
    let saves = vec![
        save_entry("Status.sokoban_status", &status_bytes),
        save_entry("overworld.history", &history_bytes),
        save_entry("intro.history", &intro_bytes),
    ];
    let status = parse_status(&status_bytes).unwrap();
    let history = parse_history(&history_bytes).unwrap();
    let intro = parse_history(&intro_bytes).unwrap();
    let latest = LatestValues::of(&history, schema);
    let intro_latest = LatestValues::of(&intro, schema);
    let campaign = CampaignSaves { status: Arc::new(status), history: Some(Arc::new(history)), latest: Some(Arc::new(latest)), intro_latest: Some(Arc::new(intro_latest)), demo: false };
    let ours = dump_campaign(&game, "default", saves, &campaign);
    compare("dump-default", &dir.join("dump-default.json"), &ours);
}

#[test]
fn demo_save_matches_expected_dump() {
    let Some(dir) = ref_dir() else {
        eprintln!("ref-data missing: skipped");
        return;
    };
    let game = load_game(&dir);
    let schema = Schema::embedded();
    let history = demo_history(&game.prog);
    let latest = LatestValues::of(&history, schema);
    let campaign = CampaignSaves { status: Arc::new(Status::demo()), history: Some(Arc::new(history)), latest: Some(Arc::new(latest)), intro_latest: None, demo: true };
    let ours = dump_campaign(&game, "No save loaded", Vec::new(), &campaign);
    compare("dump-demo", &dir.join("dump-demo.json"), &ours);
}
