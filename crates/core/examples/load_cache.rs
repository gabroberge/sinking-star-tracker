//! Times the map image cache load.
fn main() {
    let game_dir = std::path::PathBuf::from(std::env::var("SOKO_GAME").unwrap_or_else(|_| r"C:\Program Files (x86)\Steam\steamapps\common\Order of the Sinking Star".to_string()));
    let t = std::time::Instant::now();
    let mut on_layer = |layer: &str, _image: std::sync::Arc<sinking_star_tracker_core::render::MapImage>| println!("[{:.2?}] {layer}", t.elapsed());
    let images = sinking_star_tracker_core::cache::load_map_images(&game_dir, Some("ground"), &mut on_layer);
    println!("loaded {} layers in {:.2?}", images.map(|i| i.len()).unwrap_or(0), t.elapsed());
}
