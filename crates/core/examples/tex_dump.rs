//! Writes a texture as a PNG, for a look at it: `tex_dump <game dir> <name> <out.png> [max size]`.
fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = std::path::PathBuf::from(args.next().expect("game dir"));
    let name = args.next().expect("texture name");
    let out = args.next().expect("output path");
    let max: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(1024);
    let t = sinking_star_tracker_core::render::texture::read_texture(&game_dir, &name, max).expect("texture");
    let file = std::io::BufWriter::new(std::fs::File::create(&out).expect("create"));
    let mut encoder = png::Encoder::new(file, t.width as u32, t.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(&t.pixels).expect("png data");
    writer.finish().expect("png finish");
    println!("{name}: {}x{} -> {out}", t.width, t.height);
}
