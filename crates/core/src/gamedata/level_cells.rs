//! For each map layer, the level whose door each standable column is nearest to by walking, which
//! the Reachable overlay shades by, and the floor heights it runs on.
//!
//! The heights are approximated from the voxel model, not from a walk simulation: the highest z in the layer's
//! range at which a column has a solid voxel (or floor fence) below and no solid voxel at the hero's
//! cell. Water squares count as not standable. Where the walk's heights differ (lilies, bridges, cells
//! the hero cannot reach), the shading of the overlay is off accordingly.

use std::collections::HashMap;

use crate::data::{map_col, ProgressMap, TerrainLayer, WorldLite, NO_LEVEL};

use super::mathutil::imodulo;
use super::world::WorldModel;

/// A level's door: the level's index and the column of the map layer its door stands in.
#[derive(Debug, Clone, Copy)]
pub struct Door {
    pub level: usize,
    pub column: usize,
}

const STEP: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The index of the nearest level per column of one layer (row 0 = north), wrapping at the edges. A
/// multi-source breadth-first search from the doors, one step to a side at a time, onto a column that
/// stands no higher than the one it leaves. A tie goes to the lower level index. NO_LEVEL where no
/// door reaches.
pub fn assign_patches(heights: &[f32], width: usize, height: usize, doors: &[Door]) -> Vec<u16> {
    let mut patches = vec![NO_LEVEL; width * height];
    let mut frontier: Vec<usize> = Vec::new();
    for door in doors {
        if heights[door.column].is_nan() {
            continue;
        }
        if patches[door.column] == NO_LEVEL {
            frontier.push(door.column);
            patches[door.column] = door.level as u16;
        } else if (door.level as u16) < patches[door.column] {
            patches[door.column] = door.level as u16;
        }
    }
    while !frontier.is_empty() {
        let mut next = Vec::new();
        let mut claimed: HashMap<usize, u16> = HashMap::new();
        let mut order: Vec<usize> = Vec::new();
        for &column in &frontier {
            let level = patches[column];
            let x = (column % width) as i64;
            let y = (column / width) as i64;
            for (dx, dy) in STEP {
                let step_x = imodulo(x + dx, width as i64) as usize;
                let step_y = imodulo(y + dy, height as i64) as usize;
                let target = step_y * width + step_x;
                if patches[target] != NO_LEVEL {
                    continue;
                }
                if !(heights[target] <= heights[column]) {
                    continue;
                }
                match claimed.get(&target) {
                    None => {
                        claimed.insert(target, level);
                        order.push(target);
                        next.push(target);
                    }
                    Some(&earlier) if level < earlier => {
                        claimed.insert(target, level);
                    }
                    _ => {}
                }
            }
        }
        for column in order {
            patches[column] = claimed[&column];
        }
        frontier = next;
    }
    patches
}

/// The terrain of every map layer from the voxel world: solid tops, approximate floor heights, water
/// and rivers, per map column.
pub fn terrain_layers(map: &ProgressMap, world: &WorldModel) -> Vec<TerrainLayer> {
    let [width, height] = map.size;
    let count = width * height;
    let grid_w = world.grid.size[0] as i64;
    let grid_h = world.grid.size[1] as i64;
    let corner_x = world.grid.corner[0] as i64;
    let corner_y = world.grid.corner[1] as i64;
    // every solid cell: static columns plus the existing group voxels
    let mut solid: HashMap<i64, Vec<i64>> = world.columns.clone();
    for group in &world.groups {
        if group.exists == 0 {
            continue;
        }
        for [i, j, z] in &group.cells {
            solid.entry(j * grid_w + i).or_default().push(*z);
        }
    }
    let mut floors: HashMap<i64, Vec<i64>> = HashMap::new();
    for floor in &world.floors {
        if floor.exists == Some(0) {
            continue;
        }
        floors.entry(floor.cell[1] * grid_w + floor.cell[0]).or_default().push(floor.cell[2]);
    }
    let mut layers = Vec::new();
    for layer in &map.layers {
        let [z0, z1] = layer.z;
        let mut top_solid = vec![f32::NAN; count];
        let mut floor = vec![f32::NAN; count];
        let mut water_z = vec![f32::NAN; count];
        let mut river = vec![0u8; count];
        let mut floor_fence = vec![f32::NAN; count];
        for j in 0..grid_h {
            for i in 0..grid_w {
                let column = map_col(map, corner_x + i, corner_y + j);
                let key = j * grid_w + i;
                let empty = Vec::new();
                let zs = solid.get(&key).unwrap_or(&empty);
                let fence_zs = floors.get(&key).unwrap_or(&empty);
                let in_layer = |z: f64| z >= z0 && z < z1;
                let mut best_top = f64::NEG_INFINITY;
                for &z in zs {
                    if in_layer(z as f64) && (z as f64) > best_top {
                        best_top = z as f64;
                    }
                }
                if best_top.is_finite() {
                    top_solid[column] = best_top as f32;
                }
                // standing cells: a solid voxel (or floor fence) under an empty cell
                let mut best_floor = f64::NEG_INFINITY;
                for &z in zs {
                    let stand = z + 1;
                    if in_layer(stand as f64) && !zs.contains(&stand) && (stand as f64) > best_floor {
                        best_floor = stand as f64;
                    }
                }
                for &z in fence_zs {
                    if in_layer(z as f64) && !zs.contains(&z) && (z as f64) > best_floor {
                        best_floor = z as f64;
                        floor_fence[column] = z as f32;
                    }
                }
                if best_floor.is_finite() {
                    floor[column] = best_floor as f32;
                }
                if let Some(indices) = world.water.get(&key) {
                    for &index in indices {
                        let ocean = &world.oceans[index];
                        if ocean.exists == Some(0) {
                            continue;
                        }
                        if in_layer(ocean.z) {
                            let z = ocean.z as f32;
                            if water_z[column].is_nan() || z > water_z[column] {
                                water_z[column] = z;
                            }
                        }
                    }
                }
            }
        }
        for [i, j, z, dir] in &world.rivers {
            if (*z as f64) >= z0 && (*z as f64) < z1 {
                let column = map_col(map, corner_x + i, corner_y + j);
                river[column] = *dir as u8;
            }
        }
        // a cell that stands on water (surface within one unit under the floor) is not walkable
        for column in 0..count {
            if !water_z[column].is_nan() && !floor[column].is_nan() && top_solid[column].is_nan() {
                floor[column] = f32::NAN;
            }
        }
        layers.push(TerrainLayer { key: layer.key.clone(), top_solid, floor, water_z, river, floor_fence });
    }
    layers
}

/// Per map layer key, the nearest level per column from the doors of the levels on that layer.
pub fn level_cells(map: &ProgressMap, levels: &[crate::data::ProgressLevel], world: &WorldLite) -> HashMap<String, Vec<u16>> {
    let [width, height] = map.size;
    let mut doors: HashMap<&str, Vec<Door>> = HashMap::new();
    for (index, level) in levels.iter().enumerate() {
        let key = map.layer_key_of(level.p[2]);
        doors.entry(key).or_default().push(Door { level: index, column: map_col(map, level.p[0].round() as i64, level.p[1].round() as i64) });
    }
    let mut out = HashMap::new();
    for layer in &map.layers {
        let Some(terrain) = world.layer(&layer.key) else { continue };
        let empty = Vec::new();
        out.insert(layer.key.clone(), assign_patches(&terrain.floor, width, height, doors.get(layer.key.as_str()).unwrap_or(&empty)));
    }
    out
}
