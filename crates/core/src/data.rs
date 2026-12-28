//! The shapes of the generated game data: the progress data and the parts of the world the viewer
//! reads. Field names are kept short so that a serialized `Progress` stays small.

use std::collections::HashMap;

use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A world position.
pub type Position = [f64; 3];
/// A pair of world x and y values (a grid corner, a size).
pub type XY = [f64; 2];

/// The glow colour group of a level pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlowGroup {
    #[default]
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

/// What a level or pad route asks for: a level solved or a Sign read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RouteNeed {
    Level { level: usize },
    Sign { sign: usize },
}

/// One row of `levels`: an overworld Level_Entry.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProgressLevel {
    pub n: String,
    pub p: Position,
    /// Indices into `levels` of the levels that unlock it.
    pub req: Vec<usize>,
    /// 1 when any one of `req` unlocks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or: Option<u8>,
    /// 1 when it is gated but open from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en: Option<u8>,
    /// Its tower_flags bits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<u32>,
    #[serde(default = "default_glow")]
    pub glow: GlowGroup,
    /// 1 when its pad is the 16-point star of a tower level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<u8>,
    /// 1 for a dropdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<u8>,
    /// Its achievement name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    /// [index into the level sets in build order, place in the set from 1].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<[usize; 2]>,
    /// Index into `areas`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<usize>,
    /// 1 when it lies outside every area box and is grouped with the nearest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "areaNear")]
    pub area_near: Option<u8>,
    /// [index into `areas`, float_parameter] of every area box holding it, when more than one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap: Option<Vec<(usize, f64)>>,
    /// What the level asks for to be reachable: all of the groups, one need inside a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<Vec<RouteNeed>>>,
    /// The hole a level entered from the sky is dropped into from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop: Option<Position>,
}

fn default_glow() -> GlowGroup {
    GlowGroup::Orange
}

impl ProgressLevel {
    pub fn is_or(&self) -> bool {
        self.or == Some(1)
    }
    pub fn is_enabled(&self) -> bool {
        self.en == Some(1)
    }
    pub fn is_dropdown(&self) -> bool {
        self.d == Some(1)
    }
    pub fn tower_flags(&self) -> u32 {
        self.t.unwrap_or(0)
    }
}

/// A level set of the overworld, as the data build lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelSet {
    pub name: String,
    pub n: usize,
}

/// One row of `towers`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tower {
    pub pid: u32,
    /// Its tower_flags bits.
    pub t: u32,
    /// levels_required.
    pub req: usize,
    pub p: Position,
    /// Index into `teleporters` of its MINOR pad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<usize>,
    /// Index into `teleporters` of its MAJOR pad (a sky tower's hub pad).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<usize>,
}

/// An unlock id of a Freezer that is not a level.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreezerSign {
    pub pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<u32>,
}

/// One row of `freezers`: a Freezer (a cage, or a gate for the doorway model).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Freezer {
    pub pid: u32,
    pub p: Position,
    /// Its ground layer.
    pub l: u32,
    /// Indices into `levels` of the levels that unlock it.
    pub req: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doorway: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signs: Option<Vec<FreezerSign>>,
}

impl Freezer {
    pub fn is_or(&self) -> bool {
        self.or == Some(1)
    }
    pub fn is_judge(&self) -> bool {
        self.judge == Some(1)
    }
    pub fn is_doorway(&self) -> bool {
        self.doorway == Some(1)
    }
    pub fn is_partial(&self) -> bool {
        self.partial == Some(1)
    }
}

/// One object of `objects`: the world position of its cell and an index into `icons`.
pub type ObjectRow = (f64, f64, f64, usize);

/// `objects`: the objects the map draws, and the icon names they index.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MapObjects {
    pub icons: Vec<String>,
    pub rows: Vec<ObjectRow>,
}

/// One row of `signs`: a Sign that opens gates, or a tower status Sign.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sign {
    pub pid: u32,
    pub p: Position,
    pub l: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u8>,
    /// Indices into `freezers` of the gates that list it.
    pub gates: Vec<usize>,
}

impl Sign {
    pub fn is_status(&self) -> bool {
        self.status == Some(1)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceLog {
    pub pid: u32,
    pub p: Position,
    pub l: u32,
    pub name: String,
    /// 1 when it is already played in the level data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditsLog {
    pub pid: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditsLevel {
    pub n: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub o: Option<u8>,
}

/// `credits`: what the `intro` level holds that the overworld does not.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Credits {
    pub logs: Vec<CreditsLog>,
    pub chains: Vec<Vec<CreditsLevel>>,
}

/// A map scroll.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewGiver {
    pub pid: u32,
    pub p: Position,
    pub l: u32,
}

/// A local area box.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreaBox {
    pub p: Position,
    /// Orientation quaternion (x, y, z, w).
    pub q: [f64; 4],
    pub s: Position,
    /// props.box_extents.
    pub e: Position,
    /// float_parameter: the priority, lower wins.
    pub f: f64,
    /// The wrap widths for x and y.
    pub w: XY,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    pub display: String,
    pub image: String,
    pub p: Position,
    pub pin: u32,
    pub boxes: Vec<AreaBox>,
    pub layer: String,
    pub order: usize,
}

/// An area as the data build holds it, with the Area_Pin's `local_area_name`.
#[derive(Debug, Clone)]
pub struct NamedArea {
    pub local_area_name: String,
    pub area: Area,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FogGrid {
    pub corner: XY,
    pub screen: XY,
    pub count: [usize; 2],
    pub wrapping: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FogPrimary {
    pub pid: u32,
    pub layer: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FogBox {
    pub pid: u32,
    pub layer: u32,
    pub min: Position,
    pub max: Position,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FogStart {
    pub hero: Position,
    /// Per Fog_Of_War pid (as a string key), the cleared regions.
    pub regions: HashMap<String, Vec<usize>>,
    pub pins: Vec<u32>,
}

/// `fog`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressFog {
    pub grid: FogGrid,
    pub primary: Vec<FogPrimary>,
    pub boxes: Vec<FogBox>,
    /// Per level name, [layer, region].
    pub levels: HashMap<String, (u32, i64)>,
    pub start: FogStart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapLayer {
    pub key: String,
    pub name: String,
    pub z: [f64; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapOcean {
    pub pid: u32,
    pub layer: usize,
    pub x0: i32,
    pub y0: i32,
    pub sx: usize,
    pub sy: usize,
    pub zw: f64,
    /// Base64 of the initial water bit mask, packed little-endian.
    pub water: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapBox {
    pub c: Position,
    pub e: Position,
}

/// `map`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressMap {
    pub corner: XY,
    pub size: [usize; 2],
    pub layers: Vec<MapLayer>,
    pub oceans: Vec<MapOcean>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_box: Option<HashMap<String, MapBox>>,
}

/// One row of `endgame_way_ins`: [level, freezer indices, 1 to replace the walk's gates].
pub type EndgameWayIn = (usize, Vec<usize>, u8);

/// Where a pad route takes the hero.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RouteTarget {
    Pad { pad: usize },
    At { at: Position },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PadRoute {
    pub id: String,
    pub to: RouteTarget,
    pub needs: Vec<Vec<RouteNeed>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EndingStageName {
    Area { area: usize },
    Level { level: usize },
    Tower { tower: usize },
    Route { route: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "rule")]
pub enum EndingStageDone {
    #[serde(rename = "achievement")]
    Achievement { name: String },
    #[serde(rename = "tower")]
    Tower { tower: usize },
    #[serde(rename = "freezers")]
    Freezers { freezers: Vec<usize> },
    #[serde(rename = "solved")]
    Solved { level: usize },
    #[serde(rename = "pads")]
    Pads { pads: Vec<usize> },
    #[serde(rename = "all")]
    All { all: Vec<EndingStageDone> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndingStage {
    pub name: EndingStageName,
    pub done: EndingStageDone,
    pub seen: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndingStages {
    pub ending: String,
    pub stages: Vec<EndingStage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastTravelBox {
    pub corner: XY,
    pub size: XY,
    pub z: i32,
}

/// `world.grid`: the overworld grid and the fast-travel box of the map rooms.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldGrid {
    pub corner: XY,
    pub size: [usize; 2],
    /// A z byte is z + zoff.
    pub zoff: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ft: Option<FastTravelBox>,
}

/// `world.area_pins`: [pid, x, y, z] world positions.
pub type AreaPinRow = (u32, i32, i32, i32);

/// `world.movables`: kind 0 Gem, 1 Promesst_Light, 2 Mirror, 3 Rover, 4 Friendly_Dragon; a trailing
/// `exists` only for an entity in an existence group.
#[derive(Debug, Clone, PartialEq)]
pub struct MovableRow {
    pub pid: u32,
    pub i: i32,
    pub j: i32,
    pub z: i32,
    pub kind: u8,
    pub exists: Option<u8>,
}

impl Serialize for MovableRow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let len = if self.exists.is_some() { 6 } else { 5 };
        let mut seq = serializer.serialize_seq(Some(len))?;
        seq.serialize_element(&self.pid)?;
        seq.serialize_element(&self.i)?;
        seq.serialize_element(&self.j)?;
        seq.serialize_element(&self.z)?;
        seq.serialize_element(&self.kind)?;
        if let Some(exists) = self.exists {
            seq.serialize_element(&exists)?;
        }
        seq.end()
    }
}

impl<'de> Deserialize<'de> for MovableRow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RowVisitor;
        impl<'de> Visitor<'de> for RowVisitor {
            type Value = MovableRow;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a movable row [pid, i, j, z, kind, exists?]")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<MovableRow, A::Error> {
                let missing = || serde::de::Error::custom("short movable row");
                let pid = seq.next_element::<u32>()?.ok_or_else(missing)?;
                let i = seq.next_element::<i32>()?.ok_or_else(missing)?;
                let j = seq.next_element::<i32>()?.ok_or_else(missing)?;
                let z = seq.next_element::<i32>()?.ok_or_else(missing)?;
                let kind = seq.next_element::<u8>()?.ok_or_else(missing)?;
                let exists = seq.next_element::<u8>()?;
                Ok(MovableRow { pid, i, j, z, kind, exists })
            }
        }
        deserializer.deserialize_seq(RowVisitor)
    }
}

/// `world`: the keys of the world data the viewer reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressWorld {
    pub grid: WorldGrid,
    pub area_pins: Vec<AreaPinRow>,
    pub movables: Vec<MovableRow>,
}

/// One row of `teleporters`: a pad.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Teleporter {
    pub pid: u32,
    pub p: Position,
    /// Its ground layer (0 ground, 1 underworld, 2 sky, 3-5 map rooms).
    pub l: u32,
    /// 1 for a MAJOR pad.
    pub major: u8,
    /// The target_id pid.
    pub target: u32,
    /// 1 when enabled in the level data.
    pub en: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<u8>,
}

impl Teleporter {
    pub fn is_major(&self) -> bool {
        self.major == 1
    }
    pub fn is_gold(&self) -> bool {
        self.gold == Some(1)
    }
    pub fn default_discovered(&self) -> bool {
        self.disc == Some(1)
    }
}

/// A pad with every key `world.json` holds, as the pipeline builds it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullTeleporter {
    #[serde(flatten)]
    pub pad: Teleporter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also2: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ex: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ag: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Position>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreasureDisplay {
    pub pid: u32,
    pub p: Position,
    /// treasure_index.
    pub i: usize,
}

/// A gold room: indices into `towers` and `teleporters`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldRoom {
    pub tower: usize,
    pub pad: usize,
    pub endpoint: usize,
}

/// `progress.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub levels: Vec<ProgressLevel>,
    pub towers: Vec<Tower>,
    pub freezers: Vec<Freezer>,
    pub signs: Vec<Sign>,
    pub endgame_way_ins: Vec<EndgameWayIn>,
    pub treasures: usize,
    pub voice_logs: Vec<VoiceLog>,
    pub credits: Credits,
    pub view_givers: Vec<ViewGiver>,
    pub pad_routes: Vec<PadRoute>,
    pub areas: Vec<Area>,
    pub fog: ProgressFog,
    pub map: ProgressMap,
    pub world: ProgressWorld,
    pub teleporters: Vec<Teleporter>,
    pub treasure_displays: Vec<TreasureDisplay>,
    pub gold_rooms: Vec<GoldRoom>,
    pub objects: MapObjects,
    pub ending_stages: Vec<EndingStages>,
}

/// The value of a level-cells column that no level's door reaches.
pub const NO_LEVEL: u16 = 0xffff;

/// The keys of the three map layers, in fog layer order (index = ground layer id).
pub const FOG_LAYER_KEYS: [&str; 3] = ["ground", "underworld", "sky"];

/// One map layer's terrain, computed natively from the voxel model for the schematic map and the
/// Reachable overlay. Columns are map columns: `row * width + col` with row 0 at the north edge,
/// `col = mod(x - corner.x, width)`, `row = height - 1 - mod(y - corner.y, height)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainLayer {
    pub key: String,
    /// The highest solid voxel z in the layer's z range, NaN for none.
    #[serde(with = "nan_floats")]
    pub top_solid: Vec<f32>,
    /// The approximate height the hero stands at (solid below, two empty cells above, above water), NaN for none.
    #[serde(with = "nan_floats")]
    pub floor: Vec<f32>,
    /// The water surface z of a drawn ocean at the column, NaN for none.
    #[serde(with = "nan_floats")]
    pub water_z: Vec<f32>,
    /// River flow direction 1 E, 2 N, 3 W, 4 S; 0 none.
    pub river: Vec<u8>,
    /// Floor fences at the column: the z of a floor, NaN none.
    #[serde(with = "nan_floats")]
    pub floor_fence: Vec<f32>,
}

/// Floats with NaN for "none" in JSON, which has no NaN: null stands for it both ways (serde_json
/// writes a NaN as null but reads null as an error).
mod nan_floats {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(values: &[f32], serializer: S) -> Result<S::Ok, S::Error> {
        let options: Vec<Option<f32>> = values.iter().map(|v| v.is_finite().then_some(*v)).collect();
        options.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<f32>, D::Error> {
        let options: Vec<Option<f32>> = Vec::deserialize(deserializer)?;
        Ok(options.into_iter().map(|v| v.unwrap_or(f32::NAN)).collect())
    }
}

/// What the pipeline computes from the voxel world for the application beyond `Progress`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldLite {
    pub grid: WorldGrid,
    pub layers: Vec<TerrainLayer>,
    /// Per map layer key, the index of the nearest level per map column (NO_LEVEL where no door reaches).
    #[serde(default)]
    pub level_cells: HashMap<String, Vec<u16>>,
    /// One placed entity of each kind of object the world holds (its icon name), the one drawn for
    /// the kind's icon: a kind drawn in several meshes takes its most common one.
    #[serde(default)]
    pub held_kinds: Vec<HeldKind>,
}

/// A kind of held object with the placed entity its icon is drawn from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeldKind {
    pub name: String,
    pub pid: u32,
    pub type_name: String,
    pub mesh: String,
}

impl WorldLite {
    pub fn layer(&self, key: &str) -> Option<&TerrainLayer> {
        self.layers.iter().find(|layer| layer.key == key)
    }
}

/// How the generated data was built: the package it came from and the builder's version.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildInfo {
    pub game_dir: String,
    pub package_size: u64,
    pub package_modified_unix: i64,
    pub builder_version: String,
    pub built_at_unix: i64,
}

/// Everything derived from the local game install.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameData {
    pub build: BuildInfo,
    pub progress: Progress,
    pub world: WorldLite,
}

impl ProgressMap {
    /// The key of the map layer a z lies in ([z0, z1)), else the middle (ground) layer.
    pub fn layer_key_of(&self, z: f64) -> &str {
        for layer in &self.layers {
            if layer.z[0] <= z && z < layer.z[1] {
                return &layer.key;
            }
        }
        self.layers.get(1).map(|layer| layer.key.as_str()).unwrap_or("ground")
    }
}

/// The map column (row 0 = north) of world square x, y on the wrapping map.
pub fn map_col(map: &ProgressMap, x: i64, y: i64) -> usize {
    let width = map.size[0] as i64;
    let height = map.size[1] as i64;
    let corner_x = map.corner[0] as i64;
    let corner_y = map.corner[1] as i64;
    let row = height - 1 - (y - corner_y).rem_euclid(height);
    (row * width + (x - corner_x).rem_euclid(width)) as usize
}

/// `value` modulo `modulus`, in 0..modulus-1 also for a negative value.
pub fn fmod(value: f64, modulus: f64) -> f64 {
    ((value % modulus) + modulus) % modulus
}
