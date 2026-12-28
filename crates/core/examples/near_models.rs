//! Lists every overworld entity with a mesh inside a box, with its position and the fields that may
//! hide it: `near_models <game dir> <x0> <y0> <x1> <y1>`.
use std::path::PathBuf;

use sinking_star_tracker_core::gamedata::package::{get_f64, get_str, Package};

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let b: Vec<f64> = args.map(|a| a.parse().expect("number")).collect();
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let entities = pkg.level("overworld", None).expect("overworld");
    for entity in &entities {
        let mesh = get_str(&entity.fields, "base.mesh", "");
        let x = get_f64(&entity.fields, "base.position.x", f64::NAN);
        let y = get_f64(&entity.fields, "base.position.y", f64::NAN);
        if !(x >= b[0] && y >= b[1] && x <= b[2] && y <= b[3]) {
            continue;
        }
        let z = get_f64(&entity.fields, "base.position.z", 0.0);
        println!("{} pid {} mesh {mesh:?} at {x} {y} z {z}", entity.type_name, entity.pid);
        for (key, value) in &entity.fields {
            let k = key.to_lowercase();
            if ["visib", "hidden", "enable", "exist", "active", "group", "flag", "scale", "material", "effect", "opac", "alpha", "disable", "editor", "state", "mode", "demo"].iter().any(|w| k.contains(w)) {
                println!("    {key} = {value:?}");
            }
        }
    }
}
