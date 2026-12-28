//! Prints every field of one overworld entity: `entity_fields <game dir> <pid>`.
use std::path::PathBuf;

use sinking_star_tracker_core::gamedata::package::Package;

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let pid: u32 = args.next().expect("pid").parse().expect("pid");
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let entities = pkg.level("overworld", None).expect("overworld");
    for entity in &entities {
        if entity.pid != pid {
            continue;
        }
        println!("{} pid {} id {}", entity.type_name, entity.pid, entity.id);
        for (key, value) in &entity.fields {
            println!("    {key} = {value:?}");
        }
    }
}
