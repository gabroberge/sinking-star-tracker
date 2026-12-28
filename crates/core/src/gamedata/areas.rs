//! Groups the overworld Level_Entries by local area (Area_Pin) the way the game picks the current
//! area.
//!
//! Game rule (markers.jai, per frame): every Marker with script_name "local_area" whose oriented box
//! (position, orientation, scale, props.box_extents; x/y deltas wrapped by the grid size) contains the
//! hero is a candidate; the candidate with the lowest float_parameter whose target Area_Pin is
//! activated becomes the current area. Here every pin counts as activated and the test point is the
//! Level_Entry position. Entries outside every box get the nearest box as a fallback grouping.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::mathutil::{round_to, round_vector, round_vector4, Quaternion, Vector};
use super::package::{get_f64, get_str, pid_string, position_of, ref_of, vector_of, Fields, Package, PackageError, Value};
use crate::data::{AreaBox, Position, XY};

const POSITION_PLACES: usize = 3;
const BOX_PLACES: usize = 4;

/// What the build holds of one Area_Pin.
#[derive(Debug, Clone)]
pub struct AreaRecord {
    pub pin: u32,
    pub pin_id: String,
    pub local_area_name: String,
    pub display_name: Option<String>,
    pub local_area_image: String,
    pub position: Position,
    pub map_label_position: Option<Position>,
    pub local_area_boxes: Vec<AreaBox>,
    pub level_count: usize,
    pub level_count_with_fallback: usize,
}

/// What the build holds of one Level_Entry: the area its cell lies in, or else the nearest one.
#[derive(Debug, Clone)]
pub struct EntryRecord {
    pub exact: bool,
    pub local_area_name: Option<String>,
    /// [local_area_name, float_parameter] of every box holding the entry, when the boxes aim at more than one pin.
    pub overlap: Option<Vec<(String, f64)>>,
    pub nearest_local_area_name: Option<String>,
    pub margin: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct LevelAreas {
    /// By `local_area_name` (or the pin id when it has none), in Area_Pin file order.
    pub areas: Vec<(String, AreaRecord)>,
    pub levels: HashMap<String, EntryRecord>,
    pub unassigned: Vec<String>,
}

/// The `key` / value blocks of a localization file: a key line starts with a backtick and the lines
/// after it, up to the next blank or key line, are its text.
pub fn load_localization(path: &Path) -> HashMap<String, String> {
    let mut strings = HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return strings };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut index = 0;
    while index < lines.len() {
        if !lines[index].starts_with('`') {
            index += 1;
            continue;
        }
        let key = lines[index][1..].trim().to_string();
        let mut text_lines = Vec::new();
        index += 1;
        while index < lines.len() && !lines[index].trim().is_empty() && !lines[index].starts_with('`') {
            text_lines.push(lines[index]);
            index += 1;
        }
        strings.insert(key, text_lines.join("\n"));
    }
    strings
}

fn rotate_by_inverse(quaternion: Quaternion, vector: Vector) -> Vector {
    let x = -quaternion[0];
    let y = -quaternion[1];
    let z = -quaternion[2];
    let w = quaternion[3];
    let [vx, vy, vz] = vector;
    let twice_x = 2.0 * (y * vz - z * vy);
    let twice_y = 2.0 * (z * vx - x * vz);
    let twice_z = 2.0 * (x * vy - y * vx);
    [
        vx + w * twice_x + (y * twice_z - z * twice_y),
        vy + w * twice_y + (z * twice_x - x * twice_z),
        vz + w * twice_z + (x * twice_y - y * twice_x),
    ]
}

/// A local_area Marker: an oriented box with a priority, aimed at an Area_Pin.
#[derive(Debug, Clone)]
pub struct MarkerBox {
    pub pid: u32,
    pub order: usize,
    pub position: Vector,
    pub orientation: Quaternion,
    pub scale: Vector,
    pub extents: Vector,
    pub priority: f64,
    pub target: u32,
    pub is_point: bool,
}

impl MarkerBox {
    fn new(pid: u32, fields: &Fields, order: usize) -> MarkerBox {
        let [ox, oy, oz] = vector_of(fields, "base.orientation", [0.0; 3]);
        MarkerBox {
            pid,
            order,
            position: position_of(fields),
            orientation: [ox, oy, oz, get_f64(fields, "base.orientation.w", 1.0)],
            scale: vector_of(fields, "base.scale", [1.0, 1.0, 1.0]),
            extents: vector_of(fields, "props.box_extents", [0.0; 3]),
            priority: get_f64(fields, "float_parameter", 0.0),
            target: ref_of(fields.get("script_target_entity_id")),
            is_point: match fields.get("is_point_marker") {
                Some(value) => value.truthy(),
                None => true,
            },
        }
    }

    /// Per-axis distance outside the box (<= 0 on every axis = inside).
    pub fn margin(&self, point: Vector, wrap: XY) -> Vector {
        let mut delta = [point[0] - self.position[0], point[1] - self.position[1], point[2] - self.position[2]];
        for i in 0..2 {
            if wrap[i] == 0.0 {
                continue;
            }
            if delta[i] > 0.5 * wrap[i] {
                delta[i] -= wrap[i];
            } else if delta[i] < -0.5 * wrap[i] {
                delta[i] += wrap[i];
            }
        }
        let local = rotate_by_inverse(self.orientation, delta);
        let mut out = [0.0; 3];
        for i in 0..3 {
            let scaled = if self.scale[i] != 0.0 { local[i] / self.scale[i] } else { local[i] };
            out[i] = scaled.abs() - self.extents[i];
        }
        out
    }

    pub fn contains(&self, point: Vector, wrap: XY) -> bool {
        let m = self.margin(point, wrap);
        m[0].max(m[1]).max(m[2]) <= 0.0
    }
}

struct Overworld {
    settings: Fields,
    boxes: Vec<MarkerBox>,
    pins: Vec<(u32, Fields)>,
    entries: Vec<(u32, Fields)>,
    markers: HashMap<u32, Fields>,
    fast_travel: Vec<Fields>,
}

fn read_overworld(pkg: &Package) -> Result<Overworld, PackageError> {
    let raw = pkg.raw_entities("overworld")?;
    let mut overworld = Overworld {
        settings: Fields::new(),
        boxes: Vec::new(),
        pins: Vec::new(),
        entries: Vec::new(),
        markers: HashMap::new(),
        fast_travel: Vec::new(),
    };
    let types: HashSet<&str> = ["Marker", "Area_Pin", "Level_Entry", "Settings", "Camera_Marker"].into_iter().collect();
    for record in &raw.records {
        let (name, type_version) = &raw.header.types[record.type_index];
        if !types.contains(name.as_str()) {
            continue;
        }
        let fields = pkg.decode(&record.blob, name, *type_version, raw.header.base)?;
        match name.as_str() {
            "Settings" => overworld.settings = fields,
            "Camera_Marker" => {
                if get_str(&fields, "overhead_map_type", "") == "FAST_TRAVEL" {
                    overworld.fast_travel.push(fields);
                }
            }
            "Marker" => {
                if get_str(&fields, "script_name", "") == "local_area" {
                    let order = overworld.boxes.len();
                    overworld.boxes.push(MarkerBox::new(record.pid, &fields, order));
                }
                overworld.markers.insert(record.pid, fields);
            }
            "Area_Pin" => overworld.pins.push((record.pid, fields)),
            "Level_Entry" => overworld.entries.push((record.pid, fields)),
            _ => {}
        }
    }
    Ok(overworld)
}

/// Boxes at or above the first fast-travel layer wrap with the fast-travel extents; all others with the grid size.
struct WrapChooser {
    grid_wrap: XY,
    fast_travel_wrap: XY,
    threshold: f64,
}

impl WrapChooser {
    fn new(settings: &Fields, fast_travel: &[Fields]) -> WrapChooser {
        let squares: XY = [get_f64(settings, "grid.squares_x", 0.0), get_f64(settings, "grid.squares_y", 0.0)];
        let grid_wrap = if settings.get("grid.wrapping").map(Value::truthy).unwrap_or(false) { squares } else { [0.0, 0.0] };
        let fast_travel_wrap: XY = [get_f64(settings, "fast_travel_extents.x", 0.0), get_f64(settings, "fast_travel_extents.y", 0.0)];
        let mut threshold = f64::INFINITY;
        if let Some(first) = fast_travel.first() {
            let mut lowest = first;
            for camera in fast_travel {
                if get_f64(camera, "base.position.z", 0.0) < get_f64(lowest, "base.position.z", 0.0) {
                    lowest = camera;
                }
            }
            threshold = get_f64(lowest, "base.position.z", 0.0) - get_f64(lowest, "props.box_extents.z", 0.0).abs() - 0.5;
        }
        WrapChooser { grid_wrap, fast_travel_wrap, threshold }
    }

    fn wrap_of(&self, b: &MarkerBox) -> XY {
        if b.position[2] >= self.threshold {
            self.fast_travel_wrap
        } else {
            self.grid_wrap
        }
    }
}

/// The containing box with the lowest priority; the first one wins a tie.
fn pick_box<'a>(boxes: &'a [MarkerBox], point: Vector, wrap: &WrapChooser) -> Option<&'a MarkerBox> {
    let mut best: Option<&MarkerBox> = None;
    for b in boxes {
        if !b.contains(point, wrap.wrap_of(b)) {
            continue;
        }
        if best.map(|best| b.priority < best.priority).unwrap_or(true) {
            best = Some(b);
        }
    }
    best
}

/// The box with the smallest outside distance (max over axes), preferring the lower priority, then the earlier one.
fn nearest_box<'a>(boxes: &'a [MarkerBox], point: Vector, wrap: &WrapChooser) -> Option<(f64, &'a MarkerBox)> {
    let mut best: Option<(f64, &MarkerBox)> = None;
    for b in boxes {
        let m = b.margin(point, wrap.wrap_of(b));
        let distance = m[0].max(m[1]).max(m[2]);
        let closer = match best {
            None => true,
            Some((best_distance, best_box)) => {
                if distance != best_distance {
                    distance < best_distance
                } else if b.priority != best_box.priority {
                    b.priority < best_box.priority
                } else {
                    b.order < best_box.order
                }
            }
        };
        if closer {
            best = Some((distance, b));
        }
    }
    best
}

pub fn build_areas(pkg: &Package, localization: &HashMap<String, String>) -> Result<LevelAreas, PackageError> {
    let overworld = read_overworld(pkg)?;
    let wrap = WrapChooser::new(&overworld.settings, &overworld.fast_travel);
    let pins: HashMap<u32, &Fields> = overworld.pins.iter().map(|(pid, fields)| (*pid, fields)).collect();
    let usable: Vec<&MarkerBox> = overworld
        .boxes
        .iter()
        .filter(|b| pins.contains_key(&b.target) && !b.is_point && b.extents.iter().any(|e| *e != 0.0))
        .collect();
    let usable_owned: Vec<MarkerBox> = usable.iter().map(|b| (*b).clone()).collect();
    let area_name = |pin_pid: u32| -> String { pins.get(&pin_pid).map(|pin| get_str(pin, "local_area_name", "")).unwrap_or_default() };

    let mut out_entries: HashMap<String, EntryRecord> = HashMap::new();
    let mut exact_counts: HashMap<u32, usize> = HashMap::new();
    let mut fallback_counts: HashMap<u32, usize> = HashMap::new();
    let mut unassigned = Vec::new();
    for (_pid, fields) in &overworld.entries {
        let point = position_of(fields);
        let name = get_str(fields, "level_name", "");
        let picked = pick_box(&usable_owned, point, &wrap);
        let candidates: Vec<&MarkerBox> = usable_owned.iter().filter(|b| b.contains(point, wrap.wrap_of(b))).collect();
        let record = if let Some(picked) = picked {
            let pin_name = area_name(picked.target);
            let targets: HashSet<u32> = candidates.iter().map(|b| b.target).collect();
            let overlap = if targets.len() > 1 {
                Some(candidates.iter().map(|b| (area_name(b.target), b.priority)).collect())
            } else {
                None
            };
            *exact_counts.entry(picked.target).or_default() += 1;
            *fallback_counts.entry(picked.target).or_default() += 1;
            EntryRecord { exact: true, local_area_name: Some(pin_name), overlap, nearest_local_area_name: None, margin: None }
        } else {
            let (distance, b) = nearest_box(&usable_owned, point, &wrap)
                .ok_or_else(|| PackageError::Other("no local_area Marker aims at an Area_Pin".into()))?;
            unassigned.push(name.clone());
            *fallback_counts.entry(b.target).or_default() += 1;
            EntryRecord {
                exact: false,
                local_area_name: None,
                overlap: None,
                nearest_local_area_name: Some(area_name(b.target)),
                margin: Some(round_to(distance, POSITION_PLACES)),
            }
        };
        out_entries.insert(name, record);
    }

    let mut areas = Vec::new();
    for (pin_pid, pin) in &overworld.pins {
        let name = area_name(*pin_pid);
        let label_marker = ref_of(pin.get("map_label_marker_id"));
        let label_fields = overworld.markers.get(&label_marker);
        let has_label = label_fields.map(|f| !f.is_empty()).unwrap_or(false);
        let targeting: Vec<&MarkerBox> = usable.iter().copied().filter(|b| b.target == *pin_pid).collect();
        let record = AreaRecord {
            pin: *pin_pid,
            pin_id: pid_string(*pin_pid),
            local_area_name: name.clone(),
            display_name: localization.get(&name).cloned(),
            local_area_image: get_str(pin, "local_area_image", ""),
            position: round_vector(position_of(pin), POSITION_PLACES),
            map_label_position: if has_label { label_fields.map(|f| round_vector(position_of(f), POSITION_PLACES)) } else { None },
            local_area_boxes: targeting
                .iter()
                .map(|b| AreaBox {
                    p: round_vector(b.position, BOX_PLACES),
                    q: round_vector4(b.orientation, BOX_PLACES),
                    s: round_vector(b.scale, BOX_PLACES),
                    e: round_vector(b.extents, BOX_PLACES),
                    f: b.priority,
                    w: wrap.wrap_of(b),
                })
                .collect(),
            level_count: exact_counts.get(pin_pid).copied().unwrap_or(0),
            level_count_with_fallback: fallback_counts.get(pin_pid).copied().unwrap_or(0),
        };
        let key = if name.is_empty() { record.pin_id.clone() } else { name };
        areas.push((key, record));
    }
    unassigned.sort();
    Ok(LevelAreas { areas, levels: out_entries, unassigned })
}
