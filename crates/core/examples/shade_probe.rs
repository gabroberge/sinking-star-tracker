//! Prints how each triangle list of an entity's mesh is shaded and its mean albedo over the mesh's
//! texture coordinates: `shade_probe <game dir> <pid>...`.
use std::path::PathBuf;

use sinking_star_tracker_core::gamedata::package::{get_f64, get_str, Package};
use sinking_star_tracker_core::render::materials::{Materials, ShadingEntity, TextureSet};
use sinking_star_tracker_core::render::paint::PaintData;

fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let pids: Vec<u32> = args.map(|a| a.parse().expect("pid")).collect();
    let pkg = Package::open(&game_dir.join("data").join("levels.package")).expect("package");
    let entities = pkg.level("overworld", None).expect("overworld");
    let mut materials = Materials::open(&game_dir).expect("materials");
    let mut textures = TextureSet::new(&game_dir);
    let paint = PaintData::read(&game_dir, "overworld").expect("paint");
    for entity in entities.iter().filter(|e| pids.contains(&e.pid)) {
        let mesh_name = get_str(&entity.fields, "base.mesh", "");
        let mesh = sinking_star_tracker_core::render::mesh::read_mesh(&game_dir, &mesh_name).expect("mesh");
        let tint = |prefix: &str| -> [f32; 3] {
            if !entity.fields.contains_key(&format!("{prefix}.x")) {
                return [1.0; 3];
            }
            [get_f64(&entity.fields, &format!("{prefix}.x"), 1.0) as f32, get_f64(&entity.fields, &format!("{prefix}.y"), 1.0) as f32, get_f64(&entity.fields, &format!("{prefix}.z"), 1.0) as f32]
        };
        let shading_entity = ShadingEntity { tint_a: tint("base.tint_color_a"), tint_b: tint("base.tint_color_b"), effect: None, no_glow: false, accessory_mask: None };
        let paint_bytes: Vec<u8> = match paint.range_for_mesh(entity.pid, &mesh) {
            Some(range) => paint.bytes(&range).to_vec(),
            None => mesh.colors.clone(),
        };
        let channel_means: Vec<f64> = (0..4).map(|c| paint_bytes.chunks_exact(4).map(|p| p[c] as f64 / 255.0).sum::<f64>() / (paint_bytes.len() / 4).max(1) as f64).collect();
        println!("pid {} mesh {mesh_name} ({} vertices) paint {} channel means {:.2?}", entity.pid, mesh.vertex_count, if paint.range_for_mesh(entity.pid, &mesh).is_some() { "level" } else { "default" }, channel_means);
        let lod = &mesh.lods[0];
        for list in &lod.lists {
            let name = mesh.materials.get(list.material).cloned().unwrap_or_default();
            let Some(shading) = materials.shading_for(&name, &shading_entity, &mut textures) else {
                println!("  {name}: left out");
                continue;
            };
            let mut sum = [0f64; 3];
            let mut count = 0usize;
            let mut cut = 0usize;
            let mut paint_sum = 0f64;
            // sample each triangle on a barycentric grid
            let mut k = list.first;
            while k + 2 < list.first + list.count {
                let tri = [lod.indices[k] as usize, lod.indices[k + 1] as usize, lod.indices[k + 2] as usize];
                k += 3;
                const N: usize = 12;
                for i in 0..N {
                    for j in 0..N - i {
                        let w = [(i as f32 + 0.33) / N as f32, (j as f32 + 0.33) / N as f32, 0.0];
                        let w = [w[0], w[1], 1.0 - w[0] - w[1]];
                        let at = |f: &dyn Fn(usize) -> f32| w[0] * f(tri[0]) + w[1] * f(tri[1]) + w[2] * f(tri[2]);
                        let p = at(&|v| paint_bytes.get(v * 4).copied().unwrap_or(255) as f32 / 255.0);
                        paint_sum += p as f64;
                        match shading.color(at(&|v| mesh.uvs[v * 2]), at(&|v| mesh.uvs[v * 2 + 1]), p, [at(&|v| mesh.positions[v * 3]), at(&|v| mesh.positions[v * 3 + 1])]) {
                            Some(c) => {
                                for a in 0..3 {
                                    sum[a] += c[a] as f64;
                                }
                                count += 1;
                            }
                            None => cut += 1,
                        }
                    }
                }
            }
            let n = count.max(1) as f64;
            println!("  {name}: {:?} {:?} mean albedo [{:.3} {:.3} {:.3}] over {count} ({cut} cut) mean paint {:.2}", shading.kind, match &shading.albedo { sinking_star_tracker_core::render::materials::Albedo::Flat(_) => "flat", sinking_star_tracker_core::render::materials::Albedo::Textured { .. } => "textured", sinking_star_tracker_core::render::materials::Albedo::Blended { .. } => "blended" }, sum[0] / n, sum[1] / n, sum[2] / n, paint_sum / (count + cut).max(1) as f64);
        }
    }
}
