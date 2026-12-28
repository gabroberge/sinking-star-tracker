//! Lists the overworld entities whose mesh name contains a text, with their tints, overrides and
//! materials: `find_models <game dir> <text>`.
use std::collections::HashSet;
use std::path::PathBuf;

use sinking_star_tracker_core::gamedata::package::{get_f64, get_str, Package};

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let text = args.next().expect("text").to_lowercase();
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let entities = pkg.level("overworld", None).expect("overworld");
    let mut materials = sinking_star_tracker_core::render::materials::Materials::open(&game_dir).expect("materials");
    let mut seen: HashSet<String> = HashSet::new();
    let mut count = 0;
    for entity in &entities {
        let mesh = get_str(&entity.fields, "base.mesh", "");
        if !mesh.to_lowercase().contains(&text) {
            continue;
        }
        count += 1;
        if !seen.insert(format!("{}:{mesh}", entity.type_name)) {
            continue;
        }
        let tint = |prefix: &str| [get_f64(&entity.fields, &format!("{prefix}.x"), -1.0), get_f64(&entity.fields, &format!("{prefix}.y"), -1.0), get_f64(&entity.fields, &format!("{prefix}.z"), -1.0)];
        println!("{} pid {} mesh {mesh} tint_a {:?} tint_b {:?} z {}", entity.type_name, entity.pid, tint("base.tint_color_a"), tint("base.tint_color_b"), get_f64(&entity.fields, "base.position.z", 0.0)); println!("    at {} {}", get_f64(&entity.fields, "base.position.x", 0.0), get_f64(&entity.fields, "base.position.y", 0.0));
        for (key, value) in &entity.fields {
            if key.starts_with("base.materials") || key.contains("color") || key.contains("mask") {
                println!("    {key} = {value:?}");
            }
        }
        if let Ok(m) = sinking_star_tracker_core::render::mesh::read_mesh(&game_dir, &mesh) {
            for name in &m.materials {
                println!("    material {name}: {:?}", materials.get(name));
            }
        }
    }
    println!("{count} entities");
}
