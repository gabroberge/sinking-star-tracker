//! The overworld's ground layers (on the ground, under it, in the sky and the three fast-travel map
//! rooms) as the game builds them from the level Settings and the FAST_TRAVEL Camera_Markers.

use std::collections::HashMap;

use super::package::{get_f64, get_str, is_truthy, ref_of, Fields};

/// The z extent of a layer: [min z, max z].
pub type LayerRange = [f64; 2];

#[derive(Debug, Clone, Copy)]
pub struct LayerSettings {
    pub has_lower: bool,
    pub has_upper: bool,
    pub underground_barrier: f64,
    pub skyground_barrier: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct FastTravelBox {
    pub z: f64,
    pub extent: f64,
}

pub const LAYER_NAMES: [&str; 6] =
    ["ONGROUND", "UNDERGROUND", "SKYGROUND", "FAST_TRAVEL_UNDERGROUND", "FAST_TRAVEL_ONGROUND", "FAST_TRAVEL_SKYGROUND"];

/// The layer a Group binds its members to (Group.bind_to_layer).
pub fn group_layer(name: &str) -> Option<u32> {
    match name {
        "GROUND" => Some(0),
        "SKY" => Some(2),
        "UNDERWORLD" => Some(1),
        "FAST_TRAVEL_GROUND" => Some(4),
        "FAST_TRAVEL_SKY" => Some(5),
        "FAST_TRAVEL_UNDERWORLD" => Some(3),
        _ => None,
    }
}

const MAX_GROUP_DEPTH: usize = 16;

/// The layer the nearest Group in an entity's Group chain binds it to, or None when the chain binds none.
pub fn bound_layer(groups: &HashMap<u32, Fields>, fields: &Fields) -> Option<u32> {
    let mut group = ref_of(fields.get("base.group_id"));
    let mut depth = 0;
    while group != 0 && depth < MAX_GROUP_DEPTH {
        let group_fields = groups.get(&group)?;
        let bind = get_str(group_fields, "bind_to_layer", "");
        if !bind.is_empty() && bind != "NONE" {
            return group_layer(&bind);
        }
        group = ref_of(group_fields.get("base.group_id"));
        depth += 1;
    }
    None
}

/// The FAST_TRAVEL Camera_Markers: their centre z and half height.
pub fn fast_travel_boxes<'a>(camera_markers: impl Iterator<Item = &'a Fields>) -> Vec<FastTravelBox> {
    camera_markers
        .filter(|fields| get_str(fields, "overhead_map_type", "") == "FAST_TRAVEL")
        .map(|fields| FastTravelBox {
            z: get_f64(fields, "base.position.z", 0.0),
            extent: get_f64(fields, "props.box_extents.z", 0.0),
        })
        .collect()
}

pub fn layer_settings(settings: &Fields) -> LayerSettings {
    LayerSettings {
        has_lower: is_truthy(settings.get("has_lower_layer")),
        has_upper: is_truthy(settings.get("has_upper_layer")),
        underground_barrier: get_f64(settings, "underground_barrier", 0.0),
        skyground_barrier: get_f64(settings, "skyground_barrier", 0.0),
    }
}

/// [min z, max z] per layer index, None for a layer the level does not have.
pub fn layer_table(settings: LayerSettings, fast_travel: &[FastTravelBox]) -> [Option<LayerRange>; 6] {
    let mut table: [Option<LayerRange>; 6] = [None; 6];
    let lower = if settings.has_lower { settings.underground_barrier } else { f64::NEG_INFINITY };
    let upper = if settings.has_upper { settings.skyground_barrier - 0.001 } else { f64::INFINITY };
    table[0] = Some([lower, upper]);
    if settings.has_lower {
        table[1] = Some([f64::NEG_INFINITY, settings.underground_barrier - 0.001]);
    }
    if settings.has_upper {
        table[2] = Some([settings.skyground_barrier, f64::INFINITY]);
    }
    let mut boxes = fast_travel.to_vec();
    boxes.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap());
    if boxes.len() == 3 {
        let top_layer = if table[2].is_some() { 2 } else { 0 };
        for (i, b) in boxes.iter().enumerate() {
            let bottom = b.z - b.extent;
            let top = b.z + b.extent;
            let mut min = bottom;
            if i == 0 {
                table[top_layer].as_mut().unwrap()[1] = bottom - 0.001;
            } else {
                min = table[i + 2].unwrap()[1] + 0.001;
            }
            table[i + 3] = Some([min, if i == 2 { f64::INFINITY } else { top }]);
        }
    }
    table
}

/// The layer index a z belongs to: the group's own layer when it has one, else the layer whose range
/// holds z, else the closest layer below it.
pub fn ground_layer(table: &[Option<LayerRange>; 6], z: f64, group_layer: Option<u32>) -> u32 {
    if let Some(layer) = group_layer {
        return layer;
    }
    for (index, range) in table.iter().enumerate() {
        if let Some([min, max]) = range {
            if *min <= z && z <= *max {
                return index as u32;
            }
        }
    }
    let mut best = 1;
    let mut best_distance = f64::INFINITY;
    for (index, range) in table.iter().enumerate() {
        if let Some([min, _]) = range {
            let distance = z - min;
            if distance >= 0.0 && distance < best_distance {
                best = index as u32;
                best_distance = distance;
            }
        }
    }
    best
}
