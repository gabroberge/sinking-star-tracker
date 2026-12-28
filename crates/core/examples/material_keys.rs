//! Prints a material's resolved keys: `material_keys <game dir> <material>...`.
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let mut materials = sinking_star_tracker_core::render::materials::Materials::open(&game_dir).expect("materials");
    for name in args {
        let keys = materials.get(&name);
        println!("{name}:");
        let mut sorted: Vec<_> = keys.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(b.0));
        for (key, value) in sorted {
            println!("    {key} = {value:?}");
        }
    }
}
