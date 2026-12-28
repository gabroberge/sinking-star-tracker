//! Prints what a ground_general material's world-space maps hold at a world position:
//! `tint_probe <game dir> <material> <x> <y>`.
use std::path::PathBuf;

use sinking_star_tracker_core::render::texture::read_texture;

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let material = args.next().expect("material");
    let x: f32 = args.next().expect("x").parse().unwrap();
    let y: f32 = args.next().expect("y").parse().unwrap();
    let mut materials = sinking_star_tracker_core::render::materials::Materials::open(&game_dir).expect("materials");
    let keys = materials.get(&material);
    let num = |k: &str, d: f64| match keys.get(k) { Some(sinking_star_tracker_core::render::materials::MatValue::Num(n)) => *n as f32, _ => d as f32 };
    let text = |k: &str| match keys.get(k) { Some(sinking_star_tracker_core::render::materials::MatValue::Str(s)) => s.clone(), _ => String::new() };
    let (ox, oy, size) = (num("tint_map_offset_X", 0.0), num("tint_map_offset_Y", 0.0), num("tint_map_size_XY", 1.0));
    let (u, v) = ((x - ox) / size, (oy - y) / size);
    println!("tint uv {u:.3} {v:.3}");
    for key in ["tint_map_A", "tint_map_B", "MASKS_tex", "MASKS_grid_tex", "tint_mask_tex", "tint_color_mask_tex", "DIFFR_A", "DIFFR_B"] {
        let name = text(key);
        if name.is_empty() || name == "default" || name == "white" || name == "black" {
            continue;
        }
        match read_texture(&game_dir, &name, 256) {
            Some(t) => {
                let (mu, mv) = if key.starts_with("MASKS") { (x / num("MASKS_scale_XY", 1.0), -y / num("MASKS_scale_XY", 1.0)) } else { (u, v) };
                println!("{key} {name} {}x{} texel {:?} (at uv {mu:.3} {mv:.3})", t.width, t.height, t.texel(mu, mv));
            }
            None => println!("{key} {name}: not read"),
        }
    }
}
