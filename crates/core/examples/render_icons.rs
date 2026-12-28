//! Draws every marker icon from the game's models and writes them as PNGs into a folder:
//! `render_icons <game dir> <out dir>`.

use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let out = PathBuf::from(args.next().expect("out dir"));
    std::fs::create_dir_all(&out).expect("out dir");
    let start = Instant::now();
    let mut progress = |text: &str| eprintln!("[{:5.1} s] {text}", start.elapsed().as_secs_f32());
    let data = sinking_star_tracker_core::cache::load(&game_dir).unwrap_or_else(|| sinking_star_tracker_core::gamedata::build(&game_dir, &mut progress).expect("game data"));
    let pkg = sinking_star_tracker_core::gamedata::package::Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let icons = sinking_star_tracker_core::render::icons::render_icons(&game_dir, &pkg, &data.world.held_kinds, &mut progress).expect("icons");
    eprintln!("[{:5.1} s] {} icons", start.elapsed().as_secs_f32(), icons.len());
    for (name, image) in &icons {
        let file = std::io::BufWriter::new(std::fs::File::create(out.join(format!("{name}.png"))).expect("file"));
        let mut encoder = png::Encoder::new(file, image.width as u32, image.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(&image.rgba).expect("data");
    }
    sinking_star_tracker_core::cache::store_icons(&game_dir, &icons).expect("store");
    eprintln!("[{:5.1} s] stored", start.elapsed().as_secs_f32());
}
