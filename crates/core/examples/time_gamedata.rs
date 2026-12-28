//! Times the game data cache load and says why it fails.
fn main() {
    let game_dir = std::path::PathBuf::from(std::env::var("SOKO_GAME").unwrap_or_else(|_| r"C:\Program Files (x86)\Steam\steamapps\common\Order of the Sinking Star".to_string()));
    let t = std::time::Instant::now();
    let data = sinking_star_tracker_core::cache::load(&game_dir);
    println!("cache load: {} in {:.2?}", data.is_some(), t.elapsed());
    println!("identity: {:?}", sinking_star_tracker_core::gamedata::package_identity(&game_dir));
    let path = sinking_star_tracker_core::cache::cache_dir().unwrap().join("gamedata.json");
    let bytes = std::fs::read(&path).expect("read");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    println!("build: {}", value["build"]);
    match serde_json::from_slice::<sinking_star_tracker_core::data::GameData>(&bytes) {
        Ok(_) => println!("GameData parses"),
        Err(error) => println!("GameData error: {error}"),
    }
}
