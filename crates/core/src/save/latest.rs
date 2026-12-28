//! The latest value per (entity, field) of a history: what the overworld views read from the save.

use std::collections::HashMap;

use crate::bytes::{BlobDecoder, FieldValue};
use crate::schema::Schema;

use super::history::{History, OceanChange, UndoAction};

/// The entity types whose latest state the overworld views read from a save.
pub const LATEST_TYPES: &[&str] = &[
    "Wall_Set", "Teleporter", "Freezer", "Rock", "Area_Pin", "Fence", "Gate", "Lily", "Switch", "Ocean_Map",
    "Voice_Log", "View_Giver", "Monster", "Guy", "Wardrobe", "Promesst_Light", "Tree", "Gem", "Gem_Slot", "Mirror",
    "Rover", "Friendly_Dragon", "Group", "Sign",
];

/// The entity type of a fog region's cleared squares.
pub const FOG_TYPE: &str = "Fog_Of_War";

/// Latest value per (pid, field) of the entity state the overworld views use.
pub const LATEST_FIELDS: &[&str] = &[
    "base.entity_flags",
    "base.position.x",
    "base.position.y",
    "base.position.z",
    "discovered",
    "enabled_t_target",
    "activated",
    "open",
    "pressed",
    "played",
    "activation_order",
    "base.theta_target",
    "dead_t",
    "skill_flags",
    "inventory_flags",
    "powered",
    "properties",
    "exists",
    "flags",
    "attached_to_entity_id",
    "rank_satisfied",
];

const LATEST_FIELD_SLOTS: u64 = 32;

fn latest_index(name: &str) -> Option<usize> {
    LATEST_FIELDS.iter().position(|field| *field == name)
}

/// The latest CREATION_OR_DESTRUCTION record of an entity.
#[derive(Debug, Clone)]
pub struct Creation {
    pub type_name: Option<String>,
    pub destroyed: bool,
}

#[derive(Debug, Clone)]
struct Keyed<V> {
    key: i64,
    value: V,
}

/// The latest raw value per (pid, field), the ocean changes, the created entities and the Guys' skill
/// changes.
#[derive(Debug, Clone, Default)]
pub struct LatestValues {
    values: HashMap<u64, Keyed<Vec<u8>>>,
    pub ocean: Vec<OceanChange>,
    pub created: HashMap<u32, Creation>,
    pub skills: HashMap<u32, Vec<(i64, u32)>>,
    pub first_headings: HashMap<u32, u8>,
}

fn put<K: std::hash::Hash + Eq, V>(map: &mut HashMap<K, Keyed<V>>, entry: K, key: i64, value: V, later: bool) {
    match map.get(&entry) {
        Some(existing) if !(key > existing.key || (later && key == existing.key)) => {}
        _ => {
            map.insert(entry, Keyed { key, value });
        }
    }
}

impl LatestValues {
    /// The latest raw bytes of `field` ("base.position.x", "discovered", ...) of entity `pid`.
    pub fn get(&self, pid: u32, field: &str) -> Option<&[u8]> {
        let index = latest_index(field)?;
        self.values.get(&(pid as u64 * LATEST_FIELD_SLOTS + index as u64)).map(|keyed| keyed.value.as_slice())
    }

    /// The latest value per (pid, field) of a history. On equal keys the first CHANGE wins, but a
    /// CREATION_OR_DESTRUCTION action wins over the actions before it.
    pub fn of(history: &History, schema: &Schema) -> LatestValues {
        let decoder = BlobDecoder::new(schema);
        let mut values: HashMap<u64, Keyed<Vec<u8>>> = HashMap::new();
        let mut ocean: HashMap<(u32, u32), Keyed<OceanChange>> = HashMap::new();
        let mut ocean_order: Vec<(u32, u32)> = Vec::new();
        let mut creations: HashMap<u32, Keyed<Creation>> = HashMap::new();
        let mut creation_order: Vec<u32> = Vec::new();
        let mut skills: HashMap<u32, Vec<(i64, u32)>> = HashMap::new();
        let mut headings: HashMap<u32, Keyed<u8>> = HashMap::new();
        let zero32 = vec![0u8; 4];

        for action in &history.actions {
            let action = match action {
                UndoAction::Ocean(change) => {
                    let entry = (change.pid, change.index);
                    if !ocean.contains_key(&entry) {
                        ocean_order.push(entry);
                    }
                    put(&mut ocean, entry, change.key, *change, false);
                    continue;
                }
                UndoAction::Entity(entity) => entity,
            };

            let type_name = history.type_name(action.etype);
            let is_creation = action.kind == 2;
            if is_creation {
                if !creations.contains_key(&action.pid) {
                    creation_order.push(action.pid);
                }
                put(
                    &mut creations,
                    action.pid,
                    action.key,
                    Creation { type_name: type_name.map(str::to_string), destroyed: action.destroyed },
                    true,
                );
            }
            let type_name = match type_name {
                Some(name) if LATEST_TYPES.contains(&name) => name,
                _ => continue,
            };
            if is_creation && action.destroyed {
                continue;
            }

            let decoded = match decoder.decode(&action.blob, type_name, action.kind == 1) {
                Ok(decoded) => decoded,
                Err(_) => continue,
            };

            // bits 1..3: the position axes the blob holds
            let mut position_axes = 0u32;
            for field in &decoded.fields {
                let slot = latest_index(&field.name());
                if let (Some(slot), Some(raw)) = (slot, field.new.raw.as_ref()) {
                    put(&mut values, action.pid as u64 * LATEST_FIELD_SLOTS + slot as u64, action.key, raw.clone(), is_creation);
                }
                if let Some(slot) = slot {
                    if is_creation && (1..=3).contains(&slot) {
                        position_axes |= 1 << slot;
                    }
                }
                if type_name == "Lily" && !is_creation && field.f.n == "moving_direction" {
                    if let Some(direction) = field.new.u8() {
                        let first = headings.get(&action.pid);
                        if (1..=4).contains(&direction) && first.map_or(true, |first| action.key < first.key) {
                            headings.insert(action.pid, Keyed { key: action.key, value: direction - 1 });
                        }
                    }
                }
                if type_name == "Guy" && !is_creation && field.f.n == "skill_flags" {
                    if let Some(flags) = field.new.u32() {
                        skills.entry(action.pid).or_default().push((action.key, flags));
                    }
                }
            }
            if is_creation {
                for axis in 1..=3u32 {
                    if position_axes & (1 << axis) != 0 {
                        continue;
                    }
                    put(&mut values, action.pid as u64 * LATEST_FIELD_SLOTS + axis as u64, action.key, zero32.clone(), true);
                }
            }
        }

        LatestValues {
            values,
            ocean: ocean_order.iter().map(|entry| ocean[entry].value).collect(),
            created: creation_order.iter().map(|pid| (*pid, creations[pid].value.clone())).collect(),
            skills,
            first_headings: headings.into_iter().map(|(pid, heading)| (pid, heading.value)).collect(),
        }
    }
}

pub fn raw_f32(bytes: &[u8]) -> f32 {
    f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

pub fn raw_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// A latest flag byte (1: set) of `latest`, else `fallback`.
pub fn latest_flag(latest: Option<&LatestValues>, pid: u32, field: &str, fallback: bool) -> bool {
    match latest.and_then(|latest| latest.get(pid, field)) {
        Some(raw) if !raw.is_empty() => raw[0] == 1,
        _ => fallback,
    }
}

/// A latest f32 of `latest`, else `fallback`.
pub fn latest_f32(latest: Option<&LatestValues>, pid: u32, field: &str, fallback: f32) -> f32 {
    match latest.and_then(|latest| latest.get(pid, field)) {
        Some(raw) if raw.len() >= 4 => raw_f32(raw),
        _ => fallback,
    }
}

/// Whether any byte of the latest `activation_order` array is set (a View_Giver taken).
pub fn latest_any_nonzero(latest: Option<&LatestValues>, pid: u32, field: &str) -> bool {
    match latest.and_then(|latest| latest.get(pid, field)) {
        Some(raw) => raw.iter().any(|byte| *byte != 0),
        None => false,
    }
}

/// Guy.skill_flags PROTECTION.
pub const PROTECTION_FLAG: u32 = 16;

/// A decoded field value's first byte, for callers that hold a `FieldValue`.
pub fn value_flag(value: &FieldValue) -> bool {
    value.u8() == Some(1)
}
