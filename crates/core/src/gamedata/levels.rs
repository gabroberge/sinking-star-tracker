//! The progression entities of the levels the progress build reads:
//! the overworld and intro entities of the progression types with their floats rounded to four
//! places, the level names and sets, and the overworld Settings summary with type defaults.

use std::collections::{BTreeMap, HashMap};

use super::mathutil::round_to;
use super::package::{pid_string, Fields, Package, PackageError, Value};

pub const PROGRESSION_TYPES: [&str; 19] = [
    "Level_Entry",
    "Level_Connector",
    "Overworld_Unlock",
    "Area_Pin",
    "Gem_Slot",
    "Treasure",
    "Treasure_Display",
    "Level_State",
    "Checkpoint",
    "Teleporter",
    "Artifact",
    "Voice_Log",
    "Marker",
    "Switch",
    "Freezer",
    "Tower",
    "Sign",
    "Door",
    "Settings",
];

const SETTINGS_SUMMARY: [&str; 22] = [
    "grid.squares_x",
    "grid.squares_y",
    "grid.num_squares",
    "grid.wrapping",
    "grid.corner.x",
    "grid.corner.y",
    "grid.corner.z",
    "squares_z",
    "story_tag",
    "special_level",
    "fast_travel_corner.x",
    "fast_travel_corner.y",
    "fast_travel_extents.x",
    "fast_travel_extents.y",
    "level_data_version",
    "designers",
    "intro_cutscene",
    "outro_cutscene",
    "story_proc",
    "story_proc_arg_string",
    "story_proc_arg_int",
    "sound_level_name",
];

const KEPT_BASE_FIELDS: [&str; 9] = [
    "base.position.x",
    "base.position.y",
    "base.position.z",
    "base.orientation.z",
    "base.orientation.w",
    "base.entity_flags",
    "base.entity_name",
    "base.group_id",
    "base.mesh",
];
const FIELD_PLACES: usize = 4;

/// An entity as `data/levels.json` lists it: its fields with floats rounded to four places.
#[derive(Debug, Clone)]
pub struct PlacedEntity {
    pub id: String,
    pub pid: u32,
    pub fields: Fields,
}

/// The progression entities of one level by type name.
pub type LevelEntities = HashMap<String, Vec<PlacedEntity>>;

#[derive(Debug, Clone)]
pub struct LevelsData {
    pub level_sets: BTreeMap<String, Vec<String>>,
    /// Every level of the package, in byte order.
    pub level_names: Vec<String>,
    pub overworld: LevelEntities,
    pub intro: LevelEntities,
    /// The overworld Settings summary: the level's value, else the type default, else none.
    pub overworld_settings: Fields,
}

/// A decoded value with its floats rounded to four places.
fn round_floats(value: Value) -> Value {
    match value {
        Value::List(items) => Value::List(items.into_iter().map(round_floats).collect()),
        Value::Num(n) if n.fract() != 0.0 => Value::Num(round_to(n, FIELD_PLACES)),
        other => other,
    }
}

pub fn entities_of<'a>(level: &'a LevelEntities, type_name: &str) -> &'a [PlacedEntity] {
    level.get(type_name).map(Vec::as_slice).unwrap_or(&[])
}

/// The progression entities and Settings of one level; every Settings default seen goes into `settings_defaults`.
fn progression_of(
    pkg: &Package,
    level: &str,
    settings_defaults: &mut Fields,
    want_entities: bool,
) -> Result<(Fields, LevelEntities), PackageError> {
    let raw = pkg.raw_entities(level)?;
    let mut settings = Fields::new();
    let mut by_type: LevelEntities = HashMap::new();
    for record in &raw.records {
        let (type_name, type_version) = &raw.header.types[record.type_index];
        if !PROGRESSION_TYPES.contains(&type_name.as_str()) {
            continue;
        }
        if type_name != "Settings" && !want_entities {
            continue;
        }
        let pairs = pkg.decode_pairs(&record.blob, type_name, *type_version, raw.header.base)?;
        if type_name == "Settings" {
            for (key, old, new) in pairs {
                settings_defaults.entry(key.clone()).or_insert(old);
                settings.insert(key, new);
            }
            continue;
        }
        let mut kept = Fields::new();
        for (key, _, new) in pairs {
            if key.starts_with("base.") && !KEPT_BASE_FIELDS.contains(&key.as_str()) {
                continue;
            }
            kept.insert(key, round_floats(new));
        }
        by_type.entry(type_name.clone()).or_default().push(PlacedEntity { id: pid_string(record.pid), pid: record.pid, fields: kept });
    }
    Ok((settings, by_type))
}

/// Reads the levels the progress build needs.
pub fn load_levels(pkg: &Package) -> Result<LevelsData, PackageError> {
    let level_sets = pkg.level_sets()?;
    let level_names = pkg.levels();
    let mut settings_defaults = Fields::new();
    let mut overworld = None;
    let mut intro = None;
    let mut overworld_settings = Fields::new();
    for level in &level_names {
        let wanted = level == "overworld" || level == "intro";
        let (settings, entities) = progression_of(pkg, level, &mut settings_defaults, wanted)?;
        if level == "overworld" {
            overworld_settings = settings;
            overworld = Some(entities);
        } else if level == "intro" {
            intro = Some(entities);
        }
    }
    if let Some(settings_type) = pkg.schema.types.get("Settings").and_then(|t| t.fields.as_ref()) {
        for field in settings_type {
            if (field.k == "s" || field.k == "r") && !settings_defaults.contains_key(&field.n) {
                settings_defaults.insert(field.n.clone(), Value::Str(String::new()));
            }
        }
    }
    let mut summary = Fields::new();
    for key in SETTINGS_SUMMARY {
        let value = overworld_settings.get(key).or_else(|| settings_defaults.get(key)).cloned();
        if let Some(value) = value {
            summary.insert(key.to_string(), round_floats(value));
        }
    }
    Ok(LevelsData {
        level_sets,
        level_names,
        overworld: overworld.ok_or_else(|| PackageError::Other("the package has no overworld level".into()))?,
        intro: intro.ok_or_else(|| PackageError::Other("the package has no intro level".into()))?,
        overworld_settings: summary,
    })
}
