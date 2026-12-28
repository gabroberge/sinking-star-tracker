//! Times the steps that open the overworld for the map renderer.
use sinking_star_tracker_core::gamedata::map::Scenery;
use sinking_star_tracker_core::gamedata::package::Package;
fn main() {
    let game_dir = std::path::PathBuf::from(std::env::var("SOKO_GAME").unwrap_or_else(|_| r"C:\Program Files (x86)\Steam\steamapps\common\Order of the Sinking Star".to_string()));
    let t = std::time::Instant::now();
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("open");
    println!("[{:.2?}] opened", t.elapsed());
    let raw = pkg.raw_entities("overworld").expect("raw");
    println!("[{:.2?}] raw records {}", t.elapsed(), raw.records.len());
    let scenery = Scenery::new(&pkg).expect("scenery");
    println!("[{:.2?}] scenery", t.elapsed());
    let entities = pkg.level("overworld", None).expect("level");
    println!("[{:.2?}] overworld entities {} (scenery used: {})", t.elapsed(), entities.len(), scenery.exists_at_load(&entities[0].fields));
}
