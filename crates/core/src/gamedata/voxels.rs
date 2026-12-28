//! Wall_Set voxels and Ocean_Map squares in world coordinates. Both are stored in the entity's local frame: the cell at local offset p is
//! at position + R · p, where R is the rotation of the entity's orientation quaternion.

use super::mathutil::{js_round, Vector};
use super::package::{get_f64, Fields, Value};

/// The entity's local x, y and z axes in world coordinates (the columns of R).
pub fn local_axes(fields: &Fields) -> [Vector; 3] {
    let x = get_f64(fields, "base.orientation.x", 0.0);
    let y = get_f64(fields, "base.orientation.y", 0.0);
    let z = get_f64(fields, "base.orientation.z", 0.0);
    let w = get_f64(fields, "base.orientation.w", 1.0);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Whether the entity's local x and y axes, rounded to the grid, are the world's x and y.
pub fn is_axis_aligned(fields: &Fields) -> bool {
    let [axis_x, axis_y, _] = local_axes(fields);
    js_round(axis_x[0]) == 1.0 && js_round(axis_y[1]) == 1.0
}

struct Placer {
    position: Vector,
    axes: [Vector; 3],
}

impl Placer {
    fn new(fields: &Fields) -> Placer {
        Placer {
            position: [
                get_f64(fields, "base.position.x", 0.0),
                get_f64(fields, "base.position.y", 0.0),
                get_f64(fields, "base.position.z", 0.0),
            ],
            axes: local_axes(fields),
        }
    }

    fn place(&self, offset: Vector) -> [i64; 3] {
        let [ax, ay, az] = self.axes;
        let mut out = [0i64; 3];
        for k in 0..3 {
            out[k] = js_round(self.position[k] + ax[k] * offset[0] + ay[k] * offset[1] + az[k] * offset[2]) as i64;
        }
        out
    }
}

/// A Wall_Set's occupied voxels as [x, y, z] world cells, in storage order: bit k of
/// wall_data.bits.slots is the voxel at local (corner.x + k % width, corner.y + floor(k / width) %
/// depth, corner.z + floor(k / (width * depth))).
pub fn wall_voxels(fields: &Fields) -> Vec<[i64; 3]> {
    let corner = [
        get_f64(fields, "wall_data.corner.x", 0.0),
        get_f64(fields, "wall_data.corner.y", 0.0),
        get_f64(fields, "wall_data.corner.z", 0.0),
    ];
    let width = get_f64(fields, "wall_data.dimensions.x", 0.0) as i64;
    let depth = get_f64(fields, "wall_data.dimensions.y", 0.0) as i64;
    let height = get_f64(fields, "wall_data.dimensions.z", 0.0) as i64;
    let slots: Vec<u64> = match fields.get("wall_data.bits.slots") {
        Some(Value::List(items)) => items.iter().map(|item| item.as_i128().unwrap_or(0) as i64 as u64).collect(),
        _ => Vec::new(),
    };
    let placer = Placer::new(fields);
    let mut voxels = Vec::new();
    let total = width * depth * height;
    if width <= 0 || depth <= 0 {
        return voxels;
    }
    for k in 0..total {
        let word = (k >> 6) as usize;
        if word >= slots.len() {
            break;
        }
        if (slots[word] >> (k & 63)) & 1 == 0 {
            continue;
        }
        voxels.push(placer.place([
            corner[0] + (k % width) as f64,
            corner[1] + ((k / width) % depth) as f64,
            corner[2] + (k / (width * depth)) as f64,
        ]));
    }
    voxels
}

/// An Ocean_Map's squares as [x, y] world cells: square k (ocean_values[k]) is at local
/// (corner.x + k % squares_x, corner.y + floor(k / squares_x)).
pub fn ocean_squares(fields: &Fields) -> Vec<[i64; 2]> {
    let corner_x = get_f64(fields, "grid.corner.x", 0.0);
    let corner_y = get_f64(fields, "grid.corner.y", 0.0);
    let squares_x = get_f64(fields, "grid.squares_x", 0.0) as i64;
    let squares_y = get_f64(fields, "grid.squares_y", 0.0) as i64;
    let placer = Placer::new(fields);
    let mut squares = Vec::new();
    if squares_x <= 0 {
        return squares;
    }
    for k in 0..squares_x * squares_y {
        let [x, y, _] = placer.place([corner_x + (k % squares_x) as f64, corner_y + (k / squares_x) as f64, 0.0]);
        squares.push([x, y]);
    }
    squares
}
