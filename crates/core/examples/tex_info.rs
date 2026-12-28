//! Prints a texture's size and mean colour: `tex_info <game dir> <name>...`.
fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = std::path::PathBuf::from(args.next().expect("game dir"));
    for name in args {
        match sinking_star_tracker_core::render::texture::read_texture(&game_dir, &name, 256) {
            Some(t) => {
                let n = (t.width * t.height) as f64;
                let mut sum = [0f64; 4];
                for p in t.pixels.chunks_exact(4) {
                    for k in 0..4 {
                        sum[k] += p[k] as f64;
                    }
                }
                println!("{name}: {}x{} mean rgba {:?}", t.width, t.height, sum.map(|s| (s / n).round()));
            }
            None => println!("{name}: not decoded"),
        }
    }
}
