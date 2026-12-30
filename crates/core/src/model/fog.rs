//! Fog of war: the regions a save has cleared.

use std::collections::HashMap;

use crate::bytes::BlobDecoder;
use crate::data::{Position, Progress, FOG_LAYER_KEYS};
use crate::save::{History, UndoAction, FOG_TYPE};
use crate::schema::Schema;

/// A rectangle of world coordinates: x, y, width, height.
pub type FogRect = [f64; 4];

#[derive(Debug, Clone)]
struct PrimaryFog {
    layer: u32,
    regions: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
struct FilledBox {
    layer: u32,
    min: Position,
    max: Position,
    filled: bool,
}

/// What a save has cleared of the fog.
#[derive(Debug, Clone)]
pub struct Fog {
    corner: [f64; 2],
    screen: [f64; 2],
    columns: usize,
    rows: usize,
    primary: Vec<PrimaryFog>,
    boxes: Vec<FilledBox>,
    levels: HashMap<String, (u32, i64)>,
    /// With no fog data (no history), everything but what the save shows the player has done counts as fogged.
    pub none: bool,
    map_corner: [f64; 2],
    map_size: [f64; 2],
}

fn fog_layer_index(key: &str) -> Option<u32> {
    FOG_LAYER_KEYS.iter().position(|k| *k == key).map(|i| i as u32)
}

fn modulo(value: i64, modulus: i64) -> i64 {
    value.rem_euclid(modulus)
}

/// The region states of each fog entity in the history, by pid: a new campaign's, then the history's own,
/// raised by its newest Fog_Of_War diffs. A save that has cleared nothing yet still shows the start.
fn region_states(prog: &Progress, history: &History, schema: &Schema) -> HashMap<u32, Vec<u8>> {
    let pids: std::collections::HashSet<u32> = prog.fog.primary.iter().map(|f| f.pid).chain(prog.fog.boxes.iter().map(|b| b.pid)).collect();
    let mut states: HashMap<u32, Vec<u8>> = crate::save::start_fog_states(prog);
    for (pid, regions) in &history.fog_states {
        states.insert(*pid, regions.clone());
    }
    let decoder = BlobDecoder::new(schema);
    for action in &history.actions {
        let UndoAction::Entity(action) = action else { continue };
        if action.kind == 3 {
            continue;
        }
        if !pids.contains(&action.pid) || history.type_name(action.etype) != Some(FOG_TYPE) {
            continue;
        }
        let Ok(diff) = decoder.decode(&action.blob, FOG_TYPE, action.kind == 1) else { continue };
        let Some(raw) = diff.fields.iter().find(|field| field.f.n == "region_states").and_then(|field| field.new.raw.as_ref()) else { continue };
        match states.get_mut(&action.pid) {
            Some(current) if current.len() == raw.len() => {
                for (index, value) in raw.iter().enumerate() {
                    if *value > current[index] {
                        current[index] = *value;
                    }
                }
            }
            _ => {
                states.insert(action.pid, raw.clone());
            }
        }
    }
    states
}

impl Fog {
    /// Region states per fog entity, from the newest Fog_Of_War diffs in overworld.history.
    pub fn of(prog: &Progress, history: &History, schema: &Schema) -> Fog {
        let states = region_states(prog, history, schema);
        let grid = &prog.fog.grid;
        let region_count = grid.count[0] * grid.count[1];
        let primary = prog
            .fog
            .primary
            .iter()
            .map(|fog| PrimaryFog { layer: fog.layer, regions: states.get(&fog.pid).filter(|regions| regions.len() == region_count).cloned() })
            .collect();
        let boxes = prog
            .fog
            .boxes
            .iter()
            .map(|b| {
                let state = states.get(&b.pid).and_then(|s| s.first().copied()).unwrap_or(0);
                FilledBox { layer: b.layer, min: b.min, max: b.max, filled: state == 0 }
            })
            .collect();
        Fog {
            corner: grid.corner,
            screen: grid.screen,
            columns: grid.count[0],
            rows: grid.count[1],
            primary,
            boxes,
            levels: prog.fog.levels.clone(),
            none: false,
            map_corner: prog.map.corner,
            map_size: [prog.map.size[0] as f64, prog.map.size[1] as f64],
        }
    }

    /// With no fog data, everything but what the save shows the player has done counts as fogged.
    pub fn none(prog: &Progress) -> Fog {
        let grid = &prog.fog.grid;
        Fog {
            corner: grid.corner,
            screen: grid.screen,
            columns: grid.count[0],
            rows: grid.count[1],
            primary: Vec::new(),
            boxes: Vec::new(),
            levels: HashMap::new(),
            none: true,
            map_corner: prog.map.corner,
            map_size: [prog.map.size[0] as f64, prog.map.size[1] as f64],
        }
    }

    fn region_count(&self) -> usize {
        self.columns * self.rows
    }

    /// The region (screen) of the primary fog a world square is in; positions wrap with the world.
    pub fn region_at(&self, x: f64, y: f64) -> usize {
        let column = modulo(((x - self.corner[0]) / self.screen[0]).floor() as i64, self.columns as i64);
        let row = modulo(((y - self.corner[1]) / self.screen[1]).floor() as i64, self.rows as i64);
        (column + self.columns as i64 * row) as usize
    }

    fn fogged(&self, layer: u32, region: usize) -> bool {
        let Some(fog) = self.primary.iter().find(|fog| fog.layer == layer) else { return false };
        match &fog.regions {
            None => true,
            Some(regions) => regions[region] == 0,
        }
    }

    fn in_xy(b: &FilledBox, x: f64, y: f64) -> bool {
        x >= b.min[0] && x < b.max[0] && y >= b.min[1] && y < b.max[1]
    }

    fn in_box(&self, layer: u32, x: f64, y: f64, z: f64) -> bool {
        self.boxes.iter().any(|b| b.filled && b.layer == layer && Self::in_xy(b, x, y) && z >= b.min[2] && z < b.max[2])
    }

    fn under_box(&self, layer: u32, x: f64, y: f64) -> bool {
        self.boxes.iter().any(|b| b.filled && b.layer == layer && Self::in_xy(b, x, y))
    }

    fn region_rect(&self, region: usize) -> FogRect {
        [
            self.corner[0] + self.screen[0] * (region % self.columns) as f64,
            self.corner[1] + self.screen[1] * (region / self.columns) as f64,
            self.screen[0],
            self.screen[1],
        ]
    }

    /// Map layer keys with at least one fog region cleared.
    pub fn known_layers(&self) -> Vec<String> {
        if self.none {
            return vec!["ground".to_string()];
        }
        FOG_LAYER_KEYS
            .iter()
            .enumerate()
            .filter(|(layer, _)| self.primary.iter().any(|fog| fog.layer == *layer as u32 && fog.regions.as_ref().is_some_and(|r| r.iter().any(|v| *v > 0))))
            .map(|(_, key)| key.to_string())
            .collect()
    }

    /// Whether a level (by name) lies under fog: its region not cleared, or its position inside a FILLED fog box.
    pub fn level_hidden(&self, name: &str, position: Option<&Position>) -> bool {
        if self.none {
            return true;
        }
        let Some(&(layer, region)) = self.levels.get(name) else { return false };
        if self.fogged(layer, region as usize) {
            return true;
        }
        position.is_some_and(|p| self.in_box(layer, p[0], p[1], p[2]))
    }

    /// Whether a world point of one map layer lies under fog.
    pub fn at(&self, key: &str, x: f64, y: f64, z: f64) -> bool {
        if self.none {
            return true;
        }
        match fog_layer_index(key) {
            Some(layer) => self.fogged(layer, self.region_at(x, y)) || self.in_box(layer, x, y, z),
            None => false,
        }
    }

    /// Fogged rectangles of one map layer, in world coordinates.
    pub fn rects(&self, key: &str) -> Vec<FogRect> {
        if self.none {
            return vec![[self.map_corner[0], self.map_corner[1], self.map_size[0], self.map_size[1]]];
        }
        let Some(layer) = fog_layer_index(key) else { return Vec::new() };
        let mut rects = Vec::new();
        for region in 0..self.region_count() {
            if self.fogged(layer, region) {
                rects.push(self.region_rect(region));
            }
        }
        for b in &self.boxes {
            if b.filled && b.layer == layer {
                rects.push([b.min[0], b.min[1], b.max[0] - b.min[0], b.max[1] - b.min[1]]);
            }
        }
        rects
    }

    /// Cleared regions of one map layer, in world coordinates.
    pub fn open(&self, key: &str) -> Vec<FogRect> {
        if self.none {
            return Vec::new();
        }
        let Some(layer) = fog_layer_index(key) else { return Vec::new() };
        (0..self.region_count()).filter(|&region| !self.fogged(layer, region)).map(|region| self.region_rect(region)).collect()
    }

    /// Whether the map draws fog over a square of one map layer.
    pub fn cover(&self, key: &str, x: f64, y: f64) -> bool {
        if self.none {
            return true;
        }
        match fog_layer_index(key) {
            Some(layer) => self.fogged(layer, self.region_at(x, y)) || self.under_box(layer, x, y),
            None => false,
        }
    }

    /// The cleared screens of one map layer's primary fog, over its screens.
    pub fn screens(&self, key: &str) -> (usize, usize) {
        if self.none {
            return (0, 0);
        }
        let Some(layer) = fog_layer_index(key) else { return (0, 0) };
        let cleared = (0..self.region_count()).filter(|&region| !self.fogged(layer, region)).count();
        (cleared, self.region_count())
    }
}
