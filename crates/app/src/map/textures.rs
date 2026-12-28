//! The images of the map: each layer's schematic terrain, drawn from the terrain computed out of the local game files
//! (the game's own map renders are not redistributed), the Reachable overlay, and the squares the save turned into water.

use std::collections::HashMap;

use base64::Engine;
use egui::{Color32, ColorImage};
use sinking_star_tracker_core::data::{map_col, MapLayer, TerrainLayer, NO_LEVEL};
use sinking_star_tracker_core::model::fog::Fog;
use sinking_star_tracker_core::model::progress_model::LevelReach;
use sinking_star_tracker_core::model::{Game, ProgressModel};
use sinking_star_tracker_core::save::LatestValues;

use crate::theme;

/// Pixels per square of the terrain and Reachable images.
pub const PIXELS_PER_SQUARE: usize = 4;

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8)
}

fn scaled(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// The land colours of a layer: low ground and high ground.
fn land_colors(key: &str) -> ([f32; 3], [f32; 3]) {
    match key {
        "sky" => ([0x9a as f32, 0xa8 as f32, 0xb8 as f32], [0xe6 as f32, 0xec as f32, 0xf2 as f32]),
        "underworld" => ([0x3a as f32, 0x2c as f32, 0x44 as f32], [0x8a as f32, 0x74 as f32, 0x9a as f32]),
        _ => ([0x4e as f32, 0x7a as f32, 0x3a as f32], [0xc8 as f32, 0xb8 as f32, 0x7a as f32]),
    }
}

pub fn void_color(key: &str) -> Color32 {
    match key {
        "sky" => Color32::from_rgb(0x12, 0x2a, 0x44),
        "underworld" => Color32::from_rgb(0x05, 0x05, 0x0a),
        _ => Color32::from_rgb(0x06, 0x13, 0x1f),
    }
}

/// The terrain image of one map layer, PIXELS_PER_SQUARE pixels per square, in the map's column order (row 0 north).
pub fn terrain_image(game: &Game, layer: &MapLayer, terrain: &TerrainLayer) -> ColorImage {
    let [width, height] = game.prog.map.size;
    let w = width * PIXELS_PER_SQUARE;
    let h = height * PIXELS_PER_SQUARE;
    let mut pixels = vec![void_color(&layer.key); w * h];
    let (low, high) = land_colors(&layer.key);
    let [z0, z1] = layer.z;
    let span = (z1 - z0).max(1.0) as f32;
    let water = [theme::WATER.r() as f32, theme::WATER.g() as f32, theme::WATER.b() as f32];
    let rock = [0x6a as f32, 0x6a as f32, 0x66 as f32];
    let height_at = |column: usize| -> f32 {
        let floor = terrain.floor[column];
        if !floor.is_nan() {
            return floor;
        }
        let top = terrain.top_solid[column];
        if !top.is_nan() {
            return top + 1.0;
        }
        f32::NAN
    };
    for j in 0..height {
        for i in 0..width {
            let column = j * width + i;
            let floor = terrain.floor[column];
            let top = terrain.top_solid[column];
            let water_z = terrain.water_z[column];
            let river = terrain.river[column];
            let base: Option<[f32; 3]> = if !floor.is_nan() {
                let t = ((floor - z0 as f32) / span * 3.0).clamp(0.0, 1.0);
                let mut c = lerp(low, high, t);
                if !terrain.floor_fence[column].is_nan() {
                    c = lerp(c, [0xb0 as f32, 0x90 as f32, 0x60 as f32], 0.5);
                }
                if river != 0 {
                    c = lerp(c, water, 0.6);
                }
                Some(c)
            } else if !water_z.is_nan() {
                let depth = if top.is_nan() { 3.0 } else { (water_z - top).max(0.0) };
                Some(lerp(water, scaled(water, 0.55), depth / 4.0))
            } else if !top.is_nan() {
                let t = ((top - z0 as f32) / span * 3.0).clamp(0.0, 1.0);
                Some(lerp(scaled(rock, 0.7), rock, t))
            } else {
                None
            };
            let Some(base) = base else { continue };
            // a square's edges darken where the neighbour is lower (a cliff) and lighten where it is higher
            let own = height_at(column);
            let neighbour = |dx: i64, dy: i64| -> f32 {
                let x = game.prog.map.corner[0] as i64 + i as i64 + dx;
                let y = game.prog.map.corner[1] as i64 + (height as i64 - 1 - j as i64) + dy;
                height_at(map_col(&game.prog.map, x, y))
            };
            let west = neighbour(-1, 0);
            let east = neighbour(1, 0);
            let north = neighbour(0, 1);
            let south = neighbour(0, -1);
            let edge = |other: f32| -> f32 {
                if own.is_nan() || other.is_nan() {
                    return 0.82;
                }
                if other < own - 0.5 {
                    0.72
                } else if other > own + 0.5 {
                    1.12
                } else {
                    1.0
                }
            };
            for py in 0..PIXELS_PER_SQUARE {
                for px in 0..PIXELS_PER_SQUARE {
                    let mut k = 1.0;
                    if px == 0 {
                        k *= edge(west);
                    }
                    if px == PIXELS_PER_SQUARE - 1 {
                        k *= edge(east);
                    }
                    if py == 0 {
                        k *= edge(north);
                    }
                    if py == PIXELS_PER_SQUARE - 1 {
                        k *= edge(south);
                    }
                    pixels[(j * PIXELS_PER_SQUARE + py) * w + i * PIXELS_PER_SQUARE + px] = rgb(scaled(base, k));
                }
            }
        }
    }
    ColorImage::new([w, h], pixels)
}

const REACH_FILL: f32 = 0.32;
const ENTERED_FILL: f32 = 0.5;
const REACH_EDGE: f32 = 0.8;
const REACH_DIM: f32 = 0.18;

/// The Reachable overlay of one layer: squares nearest to a level the save can reach get a light wash (a stronger one
/// when the level is entered) with a soft edge along the sides that face unmarked squares; every other square is dimmed
/// a little. With fog, fogged squares are left out. None when no square is marked.
pub fn reach_image(game: &Game, layer_key: &str, reach: &[LevelReach], fog: Option<&Fog>) -> Option<ColorImage> {
    let cells = game.world.level_cells.get(layer_key)?;
    let [width, height] = game.prog.map.size;
    let [corner_x, corner_y] = game.prog.map.corner;
    // 0 left out, 1 reachable, 2 entered, 3 dimmed
    let mut kinds = vec![0u8; width * height];
    let mut any = false;
    for j in 0..height {
        for i in 0..width {
            if let Some(fog) = fog {
                if fog.cover(layer_key, corner_x + i as f64, corner_y + (height - 1 - j) as f64) {
                    continue;
                }
            }
            let square = j * width + i;
            let level = cells.get(square).copied().unwrap_or(NO_LEVEL);
            let kind = if level == NO_LEVEL {
                3
            } else {
                match reach.get(level as usize) {
                    Some(LevelReach::Entered) => 2,
                    Some(LevelReach::Reachable) => 1,
                    _ => 3,
                }
            };
            kinds[square] = kind;
            if kind != 3 {
                any = true;
            }
        }
    }
    if !any {
        return None;
    }
    let marked = |i: i64, j: i64| -> bool {
        if i < 0 || j < 0 || i >= width as i64 || j >= height as i64 {
            return false;
        }
        matches!(kinds[j as usize * width + i as usize], 1 | 2)
    };
    let w = width * PIXELS_PER_SQUARE;
    let h = height * PIXELS_PER_SQUARE;
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    let edge_pixel = theme::with_alpha(theme::REACH_EDGE, REACH_EDGE);
    let reach_pixel = theme::with_alpha(theme::REACH, REACH_FILL);
    let entered_pixel = theme::with_alpha(theme::REACH, ENTERED_FILL);
    let dim_pixel = theme::with_alpha(theme::INK, REACH_DIM);
    for j in 0..height {
        for i in 0..width {
            let kind = kinds[j * width + i];
            if kind == 0 {
                continue;
            }
            let is_marked = matches!(kind, 1 | 2);
            let (ii, jj) = (i as i64, j as i64);
            let edges = [is_marked && !marked(ii - 1, jj), is_marked && !marked(ii + 1, jj), is_marked && !marked(ii, jj - 1), is_marked && !marked(ii, jj + 1)];
            for py in 0..PIXELS_PER_SQUARE {
                for px in 0..PIXELS_PER_SQUARE {
                    let on_edge = (edges[0] && px == 0) || (edges[1] && px == PIXELS_PER_SQUARE - 1) || (edges[2] && py == 0) || (edges[3] && py == PIXELS_PER_SQUARE - 1);
                    let color = if on_edge {
                        edge_pixel
                    } else {
                        match kind {
                            1 => reach_pixel,
                            2 => entered_pixel,
                            _ => dim_pixel,
                        }
                    };
                    pixels[(j * PIXELS_PER_SQUARE + py) * w + i * PIXELS_PER_SQUARE + px] = color;
                }
            }
        }
    }
    Some(ColorImage::new([w, h], pixels))
}

/// Squares that an OCEAN_CHANGE of the save's latest state turned into water, per map layer, as world (x, y), where the
/// floor lies below the water surface (or there is no floor).
pub fn ocean_water(game: &Game, latest: Option<&LatestValues>) -> HashMap<String, Vec<(f64, f64)>> {
    let mut squares: HashMap<String, Vec<(f64, f64)>> = HashMap::new();
    let Some(latest) = latest else { return squares };
    let map = &game.prog.map;
    if latest.ocean.is_empty() || map.oceans.is_empty() {
        return squares;
    }
    let mut masks: HashMap<u32, Vec<u8>> = HashMap::new();
    let [width, height] = map.size;
    let [corner_x, corner_y] = map.corner;
    for change in &latest.ocean {
        let Some(ocean) = map.oceans.iter().find(|o| o.pid == change.pid) else { continue };
        let Some(layer) = map.layers.get(ocean.layer) else { continue };
        if change.new & 1 == 0 || change.index as usize >= ocean.sx * ocean.sy {
            continue;
        }
        let mask = masks.entry(ocean.pid).or_insert_with(|| base64::engine::general_purpose::STANDARD.decode(&ocean.water).unwrap_or_default());
        let index = change.index as usize;
        if mask.get(index >> 3).is_some_and(|byte| (byte >> (index & 7)) & 1 == 1) {
            continue;
        }
        let square = map_col(map, ocean.x0 as i64 + (index % ocean.sx) as i64, ocean.y0 as i64 + (index / ocean.sx) as i64);
        let i = square % width;
        let j = height - 1 - square / width;
        if let Some(terrain) = game.world.layer(&layer.key) {
            let floor = terrain.floor[square];
            if !floor.is_nan() && floor as f64 >= ocean.zw {
                continue;
            }
        }
        squares.entry(layer.key.clone()).or_default().push((corner_x + i as f64, corner_y + j as f64));
    }
    squares
}

/// The ocean squares of a campaign's latest state.
pub fn ocean_of(model: &ProgressModel) -> HashMap<String, Vec<(f64, f64)>> {
    ocean_water(&model.game, model.saves.latest.as_deref())
}
