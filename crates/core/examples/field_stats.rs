//! Counts the values of one field over the overworld's entities, by entity type:
//! `field_stats <game dir> <field>`.
use std::collections::BTreeMap;
use std::path::PathBuf;

use sinking_star_tracker_core::gamedata::package::{get_str, Package};

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let field = args.next().expect("field");
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let entities = pkg.level("overworld", None).expect("overworld");
    let mut counts: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for entity in &entities {
        let Some(value) = entity.fields.get(&field) else { continue };
        let mesh = get_str(&entity.fields, "base.mesh", "");
        *counts.entry((format!("{value:?}"), entity.type_name.clone(), mesh.to_string())).or_default() += 1;
    }
    for ((value, type_name, mesh), n) in counts {
        println!("{n:6}  {value}  {type_name}  {mesh}");
    }
}
