//! The frame of the overhead map (its corner, size and height layers) and the overworld's
//! Ocean_Maps.
//!
//! Water comes from Ocean_Map.ocean_values (bit 0 = water) in the level's initial state. Maps with
//! detect_holes are all water except under the voxels of the OCEAN_HOLE Wall_Sets that name them;
//! maps in an existence group that do not exist at the start are skipped.

use std::collections::{HashMap, HashSet};

use base64::Engine;

use super::layers::{bound_layer, fast_travel_boxes, ground_layer, layer_settings, layer_table, LayerRange};
use super::levels::LevelsData;
use super::mathutil::{js_round, round_to};
use super::package::{get_f64, get_str, has_flag, ref_of, truthy, Entity, Fields, Package, PackageError, Value};
use super::voxels::{is_axis_aligned, wall_voxels};
use crate::data::{MapLayer, MapOcean, ProgressMap};

struct OutputLayer {
    key: &'static str,
    name: &'static str,
    fog: usize,
}

/// Output layers, with their index in the ground layer table (0 ONGROUND, 1 UNDERGROUND, 2 SKYGROUND).
const LAYERS: [OutputLayer; 3] = [
    OutputLayer { key: "underworld", name: "Underworld", fog: 1 },
    OutputLayer { key: "ground", name: "Ground", fog: 0 },
    OutputLayer { key: "sky", name: "Sky", fog: 2 },
];
/// The Underworld has no lower barrier; its lowest surface lies at this z.
pub const UNDERWORLD_BOTTOM: f64 = -57.0;
const COSMETIC_ONLY: &str = "EXISTS_FOR_COSMETIC_TRANSITION_PURPOSES_ONLY";

/// The overworld's entities that decide the water, with the lookups to place them on a layer.
pub struct Scenery {
    pub entities: Vec<Entity>,
    pub groups: HashMap<u32, Fields>,
    pub existence_default: HashMap<u32, bool>,
    pub table: [Option<LayerRange>; 6],
}

impl Scenery {
    pub fn new(pkg: &Package) -> Result<Scenery, PackageError> {
        let map_types: HashSet<&str> = ["Group", "Wall_Set", "Ocean_Map"].into_iter().collect();
        let entities = pkg.level("overworld", Some(&map_types))?;
        let mut groups = HashMap::new();
        for entity in &entities {
            if entity.type_name == "Group" {
                groups.insert(entity.pid, entity.fields.clone());
            }
        }
        let default_types: HashSet<&str> = ["Settings", "Camera_Marker", "Group"].into_iter().collect();
        let with_defaults = pkg.level_with_defaults("overworld", &default_types)?;
        let settings = &with_defaults
            .iter()
            .find(|e| e.type_name == "Settings")
            .ok_or_else(|| PackageError::Other("overworld has no Settings".into()))?
            .fields;
        let cameras = fast_travel_boxes(with_defaults.iter().filter(|e| e.type_name == "Camera_Marker").map(|e| &e.fields));
        let mut existence_default = HashMap::new();
        for entity in &with_defaults {
            if entity.type_name == "Group" && truthy(&entity.fields, "is_existence_group") {
                existence_default.insert(entity.pid, truthy(&entity.fields, "exists_by_default"));
            }
        }
        let table = layer_table(layer_settings(settings), &cameras);
        Ok(Scenery { entities, groups, existence_default, table })
    }

    /// Whether an entity exists when the level loads: a direct member of an existence Group follows the
    /// Group's exists_by_default, another entity in an existence group its stored CURRENTLY_EXISTS; a
    /// cosmetic-only one is no member and exists only by its flags.
    pub fn exists_at_load(&self, fields: &Fields) -> bool {
        let cosmetic = has_flag(fields, "base.entity_flags", COSMETIC_ONLY);
        let group = ref_of(fields.get("base.group_id"));
        if let Some(exists) = self.existence_default.get(&group) {
            if !cosmetic {
                return *exists;
            }
        }
        if has_flag(fields, "base.entity_flags", "IN_EXISTENCE_GROUP") {
            return has_flag(fields, "base.entity_flags", "CURRENTLY_EXISTS");
        }
        !cosmetic
    }

    /// Output layer index of an entity, None for the fast-travel rooms.
    pub fn output_layer(&self, fields: &Fields) -> Option<usize> {
        let z = get_f64(fields, "base.position.z", 0.0);
        let layer = ground_layer(&self.table, z, bound_layer(&self.groups, fields));
        LAYERS.iter().position(|l| l.fog as u32 == layer)
    }

    /// The z range [low, top) of an output layer.
    fn z_range(&self, layer: &OutputLayer) -> LayerRange {
        let [low, top] = self.table[layer.fog].unwrap_or([f64::NEG_INFINITY, f64::INFINITY]);
        if low.is_finite() {
            [low, top]
        } else {
            [UNDERWORLD_BOTTOM, top]
        }
    }
}

/// OCEAN_HOLE Wall_Sets by the Ocean_Map they cut (ocean_hole_id).
pub fn ocean_holes(scenery: &Scenery) -> HashMap<u32, Vec<&Fields>> {
    let mut holes: HashMap<u32, Vec<&Fields>> = HashMap::new();
    for entity in &scenery.entities {
        let fields = &entity.fields;
        if entity.type_name != "Wall_Set" || get_str(fields, "kind", "") != "OCEAN_HOLE" {
            continue;
        }
        let target = ref_of(fields.get("ocean_hole_id"));
        if target == 0 {
            continue;
        }
        holes.entry(target).or_default().push(fields);
    }
    holes
}

fn pack_bits(values: &[i32]) -> Vec<u8> {
    let mut bytes = vec![0u8; values.len().div_ceil(8)];
    for (k, value) in values.iter().enumerate() {
        if value & 1 != 0 {
            bytes[k >> 3] |= 1 << (k & 7);
        }
    }
    bytes
}

/// The squares of a detect_holes map: all water, minus the voxels of the OCEAN_HOLE Wall_Sets that name it.
fn cut_holes(values: &mut [i32], holes: &[&Fields], origin: [f64; 2], squares: [i64; 2]) {
    for value in values.iter_mut() {
        *value |= 1;
    }
    for hole in holes {
        for [x, y, _] in wall_voxels(hole) {
            let i = js_round(x as f64 - origin[0]) as i64;
            let j = js_round(y as f64 - origin[1]) as i64;
            if i >= 0 && i < squares[0] && j >= 0 && j < squares[1] {
                values[(i + j * squares[0]) as usize] &= !1;
            }
        }
    }
}

pub fn ocean_values(fields: &Fields) -> Vec<i32> {
    match fields.get("ocean_values") {
        Some(Value::List(items)) => items.iter().map(|v| v.as_f64().unwrap_or(0.0) as i32).collect(),
        _ => Vec::new(),
    }
}

/// The Ocean_Maps the overhead map draws, in their initial state.
fn read_oceans(scenery: &Scenery) -> Result<Vec<MapOcean>, PackageError> {
    let holes = ocean_holes(scenery);
    let mut oceans = Vec::new();
    for entity in &scenery.entities {
        if entity.type_name != "Ocean_Map" {
            continue;
        }
        let fields = &entity.fields;
        let Some(layer) = scenery.output_layer(fields) else { continue };
        if !scenery.exists_at_load(fields) {
            continue;
        }
        let squares = [get_f64(fields, "grid.squares_x", 0.0) as i64, get_f64(fields, "grid.squares_y", 0.0) as i64];
        let mut values = ocean_values(fields);
        if values.len() as i64 != squares[0] * squares[1] {
            continue;
        }
        if !is_axis_aligned(fields) {
            return Err(PackageError::Other(format!("Ocean_Map {} is rotated; the map cannot hold it", entity.id)));
        }
        let origin = [
            get_f64(fields, "base.position.x", 0.0) + get_f64(fields, "grid.corner.x", 0.0),
            get_f64(fields, "base.position.y", 0.0) + get_f64(fields, "grid.corner.y", 0.0),
        ];
        if truthy(fields, "detect_holes") {
            cut_holes(&mut values, holes.get(&entity.pid).map(Vec::as_slice).unwrap_or(&[]), origin, squares);
        }
        let sink = get_f64(fields, "sink", -1.0);
        let z = get_f64(fields, "base.position.z", 0.0);
        let surface = if sink >= 0.0 { z - sink } else { z - 0.1 };
        if get_str(fields, "kind", "") == "PLAYER_BLOCKING_ONLY" {
            continue;
        }
        oceans.push(MapOcean {
            pid: entity.pid,
            layer,
            x0: js_round(origin[0]) as i32,
            y0: js_round(origin[1]) as i32,
            sx: squares[0] as usize,
            sy: squares[1] as usize,
            zw: round_to(surface, 3),
            water: base64::engine::general_purpose::STANDARD.encode(pack_bits(&values)),
        });
    }
    Ok(oceans)
}

fn require_number(fields: &Fields, key: &str) -> Result<f64, PackageError> {
    match fields.get(key) {
        Some(Value::Num(n)) => Ok(*n),
        Some(Value::Big(b)) => Ok(*b as f64),
        _ => Err(PackageError::Other(format!("overworld setting {key} is not a number"))),
    }
}

pub fn build_map(pkg: &Package, levels: &LevelsData) -> Result<(ProgressMap, Scenery), PackageError> {
    let settings = &levels.overworld_settings;
    let corner = [require_number(settings, "grid.corner.x")?, require_number(settings, "grid.corner.y")?];
    let size = [require_number(settings, "grid.squares_x")? as usize, require_number(settings, "grid.squares_y")? as usize];
    let scenery = Scenery::new(pkg)?;
    let oceans = read_oceans(&scenery)?;
    let mut layers = Vec::new();
    for layer in &LAYERS {
        let [low, top] = scenery.z_range(layer);
        layers.push(MapLayer { key: layer.key.to_string(), name: layer.name.to_string(), z: [round_to(low, 3), round_to(top, 3)] });
    }
    Ok((ProgressMap { corner, size, layers, oceans, main_box: None }, scenery))
}
