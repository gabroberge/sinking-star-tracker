//! The overworld fog-of-war regions.
//!
//! Each primary Fog_Of_War (one per ground layer) splits the level into per-screen regions: screen
//! (sx, sy) = (floor((x - corner.x) / squares_per_screen_x), floor((y - corner.y) / squares_per_screen_y)),
//! region index = sx + screens_x * sy. A non-primary Fog_Of_War is a box with a single region state.

use std::collections::{HashMap, HashSet};

use super::layers::{fast_travel_boxes, ground_layer, group_layer, layer_settings, layer_table, LayerRange, LAYER_NAMES};
use super::mathutil::round_to;
use super::package::{by_type, get_f64, get_str, position_of, ref_of, truthy, vector_of, Fields, Package, PackageError, Value};
use crate::data::{FogGrid, FogStart, Position};

const LEVEL: &str = "overworld";
const PLACES: usize = 3;
const DEFAULT_ASCENT: f64 = 6.5;
const DEFAULT_DESCENT: f64 = 4.5;

#[derive(Debug, Clone)]
pub struct FogPrimaryRow {
    pub pid: u32,
    pub id: String,
    pub name: String,
    pub layer: u32,
    pub z: f64,
    pub zmin: Option<f64>,
    pub zmax: Option<f64>,
    pub z_overrides: Vec<(i64, Option<f64>, Option<f64>, String)>,
}

#[derive(Debug, Clone)]
pub struct FogBoxRow {
    pub pid: u32,
    pub id: String,
    pub name: String,
    pub layer: u32,
    pub min: Position,
    pub max: Position,
    pub regions: u32,
    pub only_overhang: bool,
}

#[derive(Debug, Clone)]
pub struct FogClearRow {
    pub id: String,
    pub layer: u32,
    pub region: i64,
    pub dir: String,
    pub to: i64,
    pub radius: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct FogLayerRow {
    pub index: u32,
    pub name: String,
    pub zmin: Option<f64>,
    pub zmax: Option<f64>,
}

/// The fog regions as the build keeps them.
#[derive(Debug, Clone)]
pub struct FogFile {
    pub grid: FogGrid,
    pub layers: Vec<FogLayerRow>,
    pub primary: Vec<FogPrimaryRow>,
    pub boxes: Vec<FogBoxRow>,
    pub clears: Vec<FogClearRow>,
    /// [level name, layer, region]
    pub level_entries: Vec<(String, u32, i64)>,
    /// [pin id, local_area_name, layer, region]
    pub area_pins: Vec<(String, String, u32, i64)>,
    pub start: FogStart,
    pub table: [Option<LayerRange>; 6],
}

/// A new campaign whose hero has walked everywhere reachable without solving anything: the hero's
/// position, the cleared regions per Fog_Of_War pid and the activated Area_Pins.
pub fn new_campaign_start() -> FogStart {
    let mut regions = HashMap::new();
    regions.insert("58720295".to_string(), vec![44, 45, 54, 55, 56, 65]);
    FogStart { hero: [81.0, 76.0, 0.0], regions, pins: vec![63002081, 63002091] }
}

fn rounded(value: f64) -> Option<f64> {
    if value.is_infinite() {
        None
    } else {
        Some(round_to(value, PLACES))
    }
}

fn direction_of(name: &str) -> Option<(i64, i64)> {
    match name {
        "EAST" => Some((1, 0)),
        "NORTH" => Some((0, 1)),
        "WEST" => Some((-1, 0)),
        "SOUTH" => Some((0, -1)),
        _ => None,
    }
}

fn require_number(fields: &Fields, key: &str) -> Result<f64, PackageError> {
    match fields.get(key) {
        Some(value) if value.as_f64().is_some() && !matches!(value, Value::Bool(_)) => Ok(value.as_f64().unwrap()),
        _ => Err(PackageError::Other(format!("field {key} is not a number"))),
    }
}

pub fn build_fog(pkg: &Package) -> Result<FogFile, PackageError> {
    let types: HashSet<&str> =
        ["Settings", "Fog_Of_War", "Fog_Of_War_Clear", "Fog_Of_War_Z", "Camera_Marker", "Group", "Level_Entry", "Area_Pin"]
            .into_iter()
            .collect();
    let entities = by_type(pkg.level_with_defaults(LEVEL, &types)?);
    let of_type = |name: &str| entities.get(name).map(Vec::as_slice).unwrap_or(&[]);
    let settings = &of_type("Settings").first().ok_or_else(|| PackageError::Other("overworld has no Settings".into()))?.fields;
    let corner_x = get_f64(settings, "per_screen_camera_corner.x", 0.0);
    let corner_y = get_f64(settings, "per_screen_camera_corner.y", 0.0);
    let screen_x = require_number(settings, "squares_per_screen_x")?;
    let screen_y = require_number(settings, "squares_per_screen_y")?;
    let has_screens = truthy(settings, "per_screen_camera");
    let mut count_x = 1i64;
    let mut count_y = 1i64;
    if has_screens {
        count_x = ((require_number(settings, "grid.squares_x")? / screen_x).ceil() as i64).max(1);
        count_y = ((require_number(settings, "grid.squares_y")? / screen_y).ceil() as i64).max(1);
    }
    if count_x < 2 {
        count_x = 1;
    }
    if count_y < 2 {
        count_y = 1;
    }
    let wrapping = truthy(settings, "grid.wrapping");
    let table = layer_table(layer_settings(settings), &fast_travel_boxes(of_type("Camera_Marker").iter().map(|e| &e.fields)));
    let mut group_layers: HashMap<u32, Option<u32>> = HashMap::new();
    for entity in of_type("Group") {
        let layer = match entity.fields.get("bind_to_layer") {
            Some(Value::Str(name)) => group_layer(name),
            _ => None,
        };
        group_layers.insert(entity.pid, layer);
    }
    let layer_of = |fields: &Fields| -> u32 {
        let group = ref_of(fields.get("base.group_id"));
        let group_layer = if group != 0 { group_layers.get(&group).copied().flatten() } else { None };
        ground_layer(&table, position_of(fields)[2], group_layer)
    };
    let region_of = |x: f64, y: f64| -> i64 {
        let mut region_x = ((x - corner_x) / screen_x).floor() as i64;
        let mut region_y = ((y - corner_y) / screen_y).floor() as i64;
        if wrapping {
            region_x = region_x.rem_euclid(count_x);
            region_y = region_y.rem_euclid(count_y);
        }
        if region_x >= 0 && region_x < count_x && region_y >= 0 && region_y < count_y {
            region_x + count_x * region_y
        } else {
            -1
        }
    };

    let mut primary = Vec::new();
    let mut boxes = Vec::new();
    for entity in of_type("Fog_Of_War") {
        let fields = &entity.fields;
        let position = position_of(fields);
        let name = get_str(fields, "base.entity_name", "");
        if truthy(fields, "primary") {
            let ascent = get_f64(fields, "ascent", DEFAULT_ASCENT);
            let descent = get_f64(fields, "descent", DEFAULT_DESCENT);
            primary.push(FogPrimaryRow {
                pid: entity.pid,
                id: entity.id.clone(),
                name,
                layer: layer_of(fields),
                z: position[2],
                zmin: rounded(position[2] - descent),
                zmax: rounded(position[2] + ascent),
                z_overrides: Vec::new(),
            });
            continue;
        }
        let extent = vector_of(fields, "props.box_extents", [0.0; 3]);
        let min = [
            round_to(position[0] - extent[0], PLACES),
            round_to(position[1] - extent[1], PLACES),
            round_to(position[2] - extent[2], PLACES),
        ];
        let max = [
            round_to(position[0] + extent[0], PLACES),
            round_to(position[1] + extent[1], PLACES),
            round_to(position[2] + extent[2], PLACES),
        ];
        boxes.push(FogBoxRow {
            pid: entity.pid,
            id: entity.id.clone(),
            name,
            layer: layer_of(fields),
            min,
            max,
            regions: if truthy(fields, "clear_as_part_of_room") { 0 } else { 1 },
            only_overhang: truthy(fields, "only_overhang_no_fog"),
        });
    }
    let primary_index_of_layer: HashMap<u32, usize> = primary.iter().enumerate().map(|(i, fog)| (fog.layer, i)).collect();
    for entity in of_type("Fog_Of_War_Z") {
        let fields = &entity.fields;
        let position = position_of(fields);
        let Some(&index) = primary_index_of_layer.get(&layer_of(fields)) else { continue };
        let region = region_of(position[0], position[1]);
        if region < 0 || primary[index].z_overrides.iter().any(|o| o.0 == region) {
            continue;
        }
        let ascent = get_f64(fields, "ascent", 0.0);
        let descent = get_f64(fields, "descent", 0.0);
        primary[index].z_overrides.push((
            region,
            rounded(position[2] - if descent < 0.0 { DEFAULT_DESCENT } else { descent }),
            rounded(position[2] + if ascent < 0.0 { DEFAULT_ASCENT } else { ascent }),
            entity.id.clone(),
        ));
    }
    for fog in &mut primary {
        fog.z_overrides.sort_by_key(|o| o.0);
    }

    let mut clears = Vec::new();
    for entity in of_type("Fog_Of_War_Clear") {
        let fields = &entity.fields;
        let position = position_of(fields);
        let region = region_of(position[0], position[1]);
        let direction = get_str(fields, "clear_neighboring_screen", "NONE");
        let mut to = -1;
        if let Some((dx, dy)) = direction_of(&direction) {
            if region >= 0 {
                let mut region_x = region % count_x + dx;
                let mut region_y = region / count_x + dy;
                if wrapping {
                    region_x = region_x.rem_euclid(count_x);
                    region_y = region_y.rem_euclid(count_y);
                }
                if region_x >= 0 && region_x < count_x && region_y >= 0 && region_y < count_y {
                    to = region_x + count_x * region_y;
                }
            }
        }
        clears.push(FogClearRow {
            id: entity.id.clone(),
            layer: layer_of(fields),
            region,
            dir: direction,
            to,
            radius: rounded(get_f64(fields, "radius", 0.0)),
        });
    }
    let mut level_entries = Vec::new();
    for entity in of_type("Level_Entry") {
        let fields = &entity.fields;
        if truthy(fields, "currently_broken") || truthy(fields, "currently_disfavored") {
            continue;
        }
        let position = position_of(fields);
        level_entries.push((get_str(fields, "level_name", ""), layer_of(fields), region_of(position[0], position[1])));
    }
    let mut area_pins = Vec::new();
    for entity in of_type("Area_Pin") {
        let fields = &entity.fields;
        let position = position_of(fields);
        area_pins.push((entity.id.clone(), get_str(fields, "local_area_name", ""), layer_of(fields), region_of(position[0], position[1])));
    }
    let mut layers = Vec::new();
    for (index, range) in table.iter().enumerate() {
        if let Some([min, max]) = range {
            layers.push(FogLayerRow { index: index as u32, name: LAYER_NAMES[index].to_string(), zmin: rounded(*min), zmax: rounded(*max) });
        }
    }
    Ok(FogFile {
        grid: FogGrid { corner: [corner_x, corner_y], screen: [screen_x, screen_y], count: [count_x as usize, count_y as usize], wrapping },
        layers,
        primary,
        boxes,
        clears,
        level_entries,
        area_pins,
        start: new_campaign_start(),
        table,
    })
}
