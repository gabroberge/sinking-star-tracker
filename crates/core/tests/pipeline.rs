//! Regression test of the game data pipeline against an expected `ref-data/progress.json`
//! (gitignored: it is derived from the proprietary game data). Skips when the game install or the
//! expected file is not present.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sinking_star_tracker_core::gamedata;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Numbers as JSON writes them: an integer-valued float compares equal to the integer.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    return Value::Number(serde_json::Number::from(f as i64));
                }
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), canonical(v))).collect()),
        other => other.clone(),
    }
}

fn diff(path: &str, ours: &Value, theirs: &Value, out: &mut Vec<String>) {
    if out.len() >= 40 {
        return;
    }
    match (ours, theirs) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                match (a.get(key), b.get(key)) {
                    (Some(x), Some(y)) => diff(&format!("{path}.{key}"), x, y, out),
                    (Some(x), None) => out.push(format!("{path}.{key}: ours has {} but the expected file lacks it", short(x))),
                    (None, Some(y)) => out.push(format!("{path}.{key}: the expected file has {} but ours lacks it", short(y))),
                    _ => {}
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{path}: length {} vs expected {}", a.len(), b.len()));
            }
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        _ => {
            if ours != theirs {
                out.push(format!("{path}: {} vs expected {}", short(ours), short(theirs)));
            }
        }
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.len() > 120 {
        format!("{}...", &text[..120])
    } else {
        text
    }
}

#[test]
fn progress_matches_expected() {
    let root = workspace_root();
    let expected_path = root.join("ref-data/progress.json");
    let Some(game_dir) = gamedata::locate::find_game_dir() else {
        eprintln!("skipped: no game install found");
        return;
    };
    if !expected_path.is_file() {
        eprintln!("skipped: no ref-data/progress.json");
        return;
    }
    let started = std::time::Instant::now();
    let data = gamedata::build(&game_dir, &mut |step| eprintln!("  {step}")).expect("pipeline builds");
    eprintln!("built in {:.1} s", started.elapsed().as_secs_f64());
    let ours = canonical(&serde_json::to_value(&data.progress).unwrap());
    let theirs: Value = serde_json::from_str(&std::fs::read_to_string(&expected_path).unwrap()).unwrap();
    let theirs = canonical(&theirs);
    let mut differences = Vec::new();
    diff("progress", &ours, &theirs, &mut differences);
    for line in &differences {
        eprintln!("{line}");
    }
    // the terrain and level cells are an approximation; report their agreement with the expected file
    std::fs::write(root.join("ref-data/level-cells-ours.json"), serde_json::to_string(&data.world.level_cells).unwrap()).unwrap();
    let standable: Vec<(String, usize)> = data.world.layers.iter().map(|l| (l.key.clone(), l.floor.iter().filter(|h| !h.is_nan()).count())).collect();
    eprintln!("standable columns per layer: {standable:?}");
    std::fs::write(root.join("ref-data/progress-ours.json"), serde_json::to_string_pretty(&ours).unwrap()).unwrap();
    assert!(differences.is_empty(), "{} differences from the expected progress.json", differences.len());
}
