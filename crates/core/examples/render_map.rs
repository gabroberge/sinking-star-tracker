//! Draws the map images from the local game install and writes them as PNGs, for a look at the
//! renderer's output: `cargo run --release -p sinking-star-tracker-core --example render_map -- <out dir>`.
//! `SST_ONLY_LAYER=<key>` writes one layer only; `SST_STORE=1` also stores the images in the cache.

use std::time::Instant;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let game_dir = std::env::var_os("SOKO_GAME")
        .map(std::path::PathBuf::from)
        .or_else(sinking_star_tracker_core::gamedata::locate::find_game_dir)
        .expect("game folder: set SOKO_GAME");
    let start = Instant::now();
    let mut progress = |text: &str| eprintln!("[{:6.1}s] {text}", start.elapsed().as_secs_f32());
    let data = match sinking_star_tracker_core::cache::load(&game_dir) {
        Some(data) => data,
        None => sinking_star_tracker_core::gamedata::build(&game_dir, &mut progress).expect("game data"),
    };
    let mut on_layer = |layer: &str, _image: std::sync::Arc<sinking_star_tracker_core::render::MapImage>| eprintln!("[{:6.1}s] layer {layer} ready", start.elapsed().as_secs_f64());
    let images = sinking_star_tracker_core::render::render_map(&game_dir, &sinking_star_tracker_core::gamedata::package::Package::open(&game_dir.join("data").join("levels.package")).expect("package"), &data.progress.map, Some("ground"), &mut progress, &mut |_| {}, &mut on_layer).expect("render");
    if std::env::var_os("SST_STORE").is_some() {
        progress("Storing");
        sinking_star_tracker_core::cache::store_map_images(&game_dir, &images).expect("store");
    }
    let only: Option<String> = std::env::var("SST_ONLY_LAYER").ok();
    for (layer, image) in images.iter().filter(|(layer, _)| only.as_deref().map_or(true, |o| o == layer)) {
        let path = std::path::Path::new(&out).join(format!("map-{layer}.png"));
        let file = std::io::BufWriter::new(std::fs::File::create(&path).expect("create"));
        let mut encoder = png::Encoder::new(file, image.width as u32, image.height as u32);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&image.rgba).expect("png data");
        writer.finish().expect("png finish");
        progress(&format!("wrote {}", path.display()));
    }
}
