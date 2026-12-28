//! The overworld's cell model: Wall_Set voxels, floors, water, the objects the map draws, area pins,
//! teleporters, treasure displays and gold rooms. Fences, gates, switches, elevators, bridges,
//! spawners and beams are not modelled: there is no walk simulation (see `docs/ANALYSIS.md`).

use std::collections::{HashMap, HashSet};

use super::layers::{bound_layer, fast_travel_boxes, ground_layer, layer_settings, layer_table, FastTravelBox, LayerRange};
use super::mathutil::{imodulo, js_round, modulo};
use super::package::{
    by_type, flags_of, get_f64, get_str, has_flag, position_of, ref_of, truthy, Entity, Fields, Package, PackageError, Value,
};
use super::voxels::{is_axis_aligned, ocean_squares, wall_voxels};
use crate::data::{AreaPinRow, FullTeleporter, MovableRow, Position, Teleporter, TreasureDisplay, WorldGrid};
use crate::data::FastTravelBox as GridFastTravel;

pub type Cell = [i64; 3];

/// A row of a cell table: the entity, its cell, extra columns and the level-data `exists` when listed.
#[derive(Debug, Clone)]
pub struct Row {
    pub pid: u32,
    pub cell: Cell,
    pub extra: Vec<i64>,
    pub exists: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct WallGroup {
    pub pid: u32,
    pub exists: u8,
    pub cells: Vec<Cell>,
}

/// [pid, surface z, layer, i, j, sx, sy, exists?]
#[derive(Debug, Clone)]
pub struct OceanRow {
    pub pid: u32,
    pub z: f64,
    pub layer: u32,
    pub i: i64,
    pub j: i64,
    pub sx: i64,
    pub sy: i64,
    pub exists: Option<u8>,
}

/// A gold room before the tower pid is turned into a tower index.
#[derive(Debug, Clone)]
pub struct GoldRoomRow {
    pub tower_pid: u32,
    pub pad: usize,
    pub endpoint: usize,
}

#[derive(Debug, Clone)]
pub struct WorldModel {
    pub grid: WorldGrid,
    pub table: [Option<LayerRange>; 6],
    /// Static Wall_Set voxels per column (j * W + i): the z values.
    pub columns: HashMap<i64, Vec<i64>>,
    /// Wall_Sets in an existence group, with their level-data existence and cells.
    pub groups: Vec<WallGroup>,
    pub floors: Vec<Row>,
    pub oceans: Vec<OceanRow>,
    /// Per column, the indices into `oceans` of the maps with water at that square.
    pub water: HashMap<i64, Vec<usize>>,
    /// [i, j, z, flow direction] river squares of the drawn maps.
    pub rivers: Vec<[i64; 4]>,
    pub rocks: Vec<Row>,
    pub lilies: Vec<Row>,
    pub trees: Vec<Row>,
    /// extra: [kind]
    pub movables: Vec<MovableRow>,
    /// extra: [kind] (dragon facing side, -1 goblin, -2 neither)
    pub monsters: Vec<Row>,
    /// extra: [side, skill]
    pub wardrobes: Vec<Row>,
    /// extra: [side, up, down, powered, color]
    pub lights: Vec<Row>,
    /// (pid, quarter turns, shape)
    pub mirror_facings: Vec<(u32, i64, i64)>,
    pub magic_mirrors: HashSet<u32>,
    pub skippable: Vec<u32>,
    pub mirrorable: Vec<u32>,
    pub area_pins: Vec<AreaPinRow>,
    pub teleporters: Vec<FullTeleporter>,
    pub treasure_displays: Vec<TreasureDisplay>,
    pub gold_rooms: Vec<GoldRoomRow>,
}

const LEVEL: &str = "overworld";
const TYPES: [&str; 33] = [
    "Settings",
    "Wall_Set",
    "Fence",
    "Stairs",
    "Teleporter",
    "Freezer",
    "Rock",
    "Group",
    "Treasure_Display",
    "Tower",
    "Camera_Marker",
    "Lily",
    "Area_Pin",
    "Gate",
    "Ocean_Map",
    "Switch",
    "Marker",
    "Monster",
    "Promesst_Light",
    "Mirror",
    "Tree",
    "Sign",
    "Gem",
    "Rover",
    "Friendly_Dragon",
    "Wardrobe",
    "Guy",
    "Egg",
    "Elevator_Platform",
    "Judge",
    "Gem_Slot",
    "Spawner",
    "Activator",
];
/// Pushed by the hero, other than Rocks and Monsters; `movables` kind = index here.
pub const MOVABLES: [&str; 5] = ["Gem", "Promesst_Light", "Mirror", "Rover", "Friendly_Dragon"];
pub const Z_OFFSET: i32 = 64;
const Z_BYTES: i64 = 256;
const SKIPPED_FLAGS: [&str; 3] = ["EXISTS_FOR_COSMETIC_TRANSITION_PURPOSES_ONLY", "NOT_SNAPPED_TO_GRID", "PLAYABLE_IN_PRELUDE"];
const COSMETIC: &str = "EXISTS_FOR_COSMETIC_TRANSITION_PURPOSES_ONLY";
const KEY_Z_OFFSET: i64 = 4096;

/// The cell a position rounds to.
pub fn integer_position(fields: &Fields) -> Cell {
    let [x, y, z] = position_of(fields);
    [js_round(x) as i64, js_round(y) as i64, js_round(z) as i64]
}

/// Grid side (0 east, 1 north, 2 west, 3 south) the entity's local +x axis points to; None off the grid axes.
pub fn axis_side(fields: &Fields) -> Option<i64> {
    let qx = get_f64(fields, "base.orientation.x", 0.0);
    let qy = get_f64(fields, "base.orientation.y", 0.0);
    let qz = get_f64(fields, "base.orientation.z", 0.0);
    let qw = get_f64(fields, "base.orientation.w", 1.0);
    let axis_x = 1.0 - 2.0 * (qy * qy + qz * qz);
    let axis_y = 2.0 * (qx * qy + qz * qw);
    if axis_x > 0.5 {
        Some(0)
    } else if axis_x < -0.5 {
        Some(2)
    } else if axis_y > 0.5 {
        Some(1)
    } else if axis_y < -0.5 {
        Some(3)
    } else {
        None
    }
}

/// The overworld's entities by type, its grid and the existence-group table that every row builder needs.
pub struct World {
    pub by_type: HashMap<String, Vec<Entity>>,
    pub settings: Fields,
    pub corner_x: f64,
    pub corner_y: f64,
    pub width: i64,
    pub height: i64,
    pub fast_travel: Vec<FastTravelBox>,
    pub table: [Option<LayerRange>; 6],
    pub groups: HashMap<u32, Fields>,
    pub group_default: HashMap<u32, bool>,
    pub rock_bit: HashMap<String, i64>,
    pub power: HashMap<String, i64>,
}

impl World {
    pub fn new(pkg: &Package) -> Result<World, PackageError> {
        let types: HashSet<&str> = TYPES.into_iter().collect();
        let by_type = by_type(pkg.level_with_defaults(LEVEL, &types)?);
        let settings = by_type
            .get("Settings")
            .and_then(|s| s.first())
            .map(|e| e.fields.clone())
            .ok_or_else(|| PackageError::Other("overworld has no Settings".into()))?;
        let number = |key: &str| -> Result<f64, PackageError> {
            settings.get(key).and_then(Value::as_f64).ok_or_else(|| PackageError::Other(format!("field {key} is not a number")))
        };
        let corner_x = number("grid.corner.x")?;
        let corner_y = number("grid.corner.y")?;
        let width = number("grid.squares_x")? as i64;
        let height = number("grid.squares_y")? as i64;
        let fast_travel = fast_travel_boxes(by_type.get("Camera_Marker").map(Vec::as_slice).unwrap_or(&[]).iter().map(|e| &e.fields));
        let table = layer_table(layer_settings(&settings), &fast_travel);
        let mut groups = HashMap::new();
        let mut group_default = HashMap::new();
        for entity in by_type.get("Group").map(Vec::as_slice).unwrap_or(&[]) {
            if truthy(&entity.fields, "is_existence_group") {
                group_default.insert(entity.pid, truthy(&entity.fields, "exists_by_default"));
            }
            groups.insert(entity.pid, entity.fields.clone());
        }
        let enum_map = |name: &str| -> HashMap<String, i64> {
            pkg.schema.enums.get(name).map(|e| e.values.iter().cloned().collect()).unwrap_or_default()
        };
        Ok(World {
            by_type,
            settings,
            corner_x,
            corner_y,
            width,
            height,
            fast_travel,
            table,
            groups,
            group_default,
            rock_bit: enum_map("Rock.properties"),
            power: enum_map("Promesst_Power"),
        })
    }

    pub fn of_type(&self, name: &str) -> &[Entity] {
        self.by_type.get(name).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The grid cell [i, j] of a world x, y (the world wraps in both directions).
    pub fn cell(&self, x: i64, y: i64) -> [i64; 2] {
        [imodulo(x - self.corner_x as i64, self.width), imodulo(y - self.corner_y as i64, self.height)]
    }

    pub fn cell_of(&self, fields: &Fields) -> Cell {
        let [x, y, z] = integer_position(fields);
        let [i, j] = self.cell(x, y);
        [i, j, z]
    }

    pub fn key(&self, i: i64, j: i64, z: i64) -> i64 {
        ((z + KEY_Z_OFFSET) * self.height + j) * self.width + i
    }

    pub fn column_key(&self, i: i64, j: i64) -> i64 {
        j * self.width + i
    }

    /// [listed, exists]: whether a row gets an `exists` entry, and its level-data value.
    pub fn existence(&self, fields: &Fields) -> (bool, bool) {
        let flags = flags_of(fields, "base.entity_flags");
        let skipped = SKIPPED_FLAGS.iter().any(|flag| flags.iter().any(|f| f == flag));
        let group = ref_of(fields.get("base.group_id"));
        if let Some(default) = self.group_default.get(&group) {
            if !flags.iter().any(|f| f == COSMETIC) {
                return (true, *default && !skipped);
            }
        }
        if flags.iter().any(|f| f == "IN_EXISTENCE_GROUP") {
            return (true, flags.iter().any(|f| f == "CURRENTLY_EXISTS") && !skipped);
        }
        (skipped, false)
    }

    pub fn exists_column(&self, fields: &Fields) -> Option<u8> {
        let (listed, exists) = self.existence(fields);
        if listed {
            Some(exists as u8)
        } else {
            None
        }
    }

    pub fn row(&self, entity: &Entity, extra: Vec<i64>) -> Row {
        Row { pid: entity.pid, cell: self.cell_of(&entity.fields), extra, exists: self.exists_column(&entity.fields) }
    }

    pub fn rows(&self, type_name: &str) -> Vec<Row> {
        self.of_type(type_name).iter().map(|entity| self.row(entity, Vec::new())).collect()
    }

    /// A Rock's `properties` bits from the decoded flags (names, plus a number for unnamed bits).
    pub fn rock_bits(&self, fields: &Fields) -> i64 {
        let mut bits = 0;
        if let Some(Value::List(flags)) = fields.get("properties") {
            for flag in flags {
                match flag {
                    Value::Str(name) => bits += self.rock_bit.get(name).copied().unwrap_or(0),
                    other => bits += other.as_i128().unwrap_or(0) as i64,
                }
            }
        } else if let Some(Value::Str(name)) = fields.get("properties") {
            bits += self.rock_bit.get(name).copied().unwrap_or(0);
        }
        bits
    }

    pub fn power_of(&self, color: Option<&Value>) -> i64 {
        match color {
            Some(Value::Str(name)) => self.power.get(name).copied().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn teleporter_layer(&self, fields: &Fields) -> u32 {
        ground_layer(&self.table, position_of(fields)[2], bound_layer(&self.groups, fields))
    }
}

fn collect_walls(world: &World) -> (HashMap<i64, Vec<i64>>, Vec<WallGroup>) {
    let mut columns: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut groups = Vec::new();
    for wall in world.of_type("Wall_Set") {
        let fields = &wall.fields;
        if get_str(fields, "kind", "") == "OCEAN_HOLE" {
            continue;
        }
        let (listed, exists) = world.existence(fields);
        let cells: Vec<Cell> = wall_voxels(fields)
            .into_iter()
            .map(|[x, y, z]| {
                let [i, j] = world.cell(x, y);
                [i, j, z]
            })
            .collect();
        if listed {
            groups.push(WallGroup { pid: wall.pid, exists: exists as u8, cells });
            continue;
        }
        for [i, j, z] in cells {
            let zs = columns.entry(world.column_key(i, j)).or_default();
            if !zs.contains(&z) {
                zs.push(z);
            }
        }
    }
    for zs in columns.values_mut() {
        zs.sort_unstable();
    }
    (columns, groups)
}

fn collect_floors(world: &World) -> Vec<Row> {
    world
        .of_type("Fence")
        .iter()
        .filter(|fence| truthy(&fence.fields, "is_floor") && truthy(&fence.fields, "blocking"))
        .map(|fence| world.row(fence, Vec::new()))
        .collect()
}

struct Oceans {
    oceans: Vec<OceanRow>,
    water: HashMap<i64, Vec<usize>>,
    rivers: Vec<[i64; 4]>,
}

fn collect_oceans(world: &World) -> Result<Oceans, PackageError> {
    let mut holes: HashMap<u32, HashSet<(i64, i64)>> = HashMap::new();
    for wall in world.of_type("Wall_Set") {
        let fields = &wall.fields;
        if get_str(fields, "kind", "") != "OCEAN_HOLE" {
            continue;
        }
        let target = ref_of(fields.get("ocean_hole_id"));
        if target == 0 {
            continue;
        }
        let cut = holes.entry(target).or_default();
        for [x, y, _] in wall_voxels(fields) {
            cut.insert((x, y));
        }
    }
    let mut out = Oceans { oceans: Vec::new(), water: HashMap::new(), rivers: Vec::new() };
    for map in world.of_type("Ocean_Map") {
        let fields = &map.fields;
        let (listed, exists) = world.existence(fields);
        let squares_x = get_f64(fields, "grid.squares_x", 0.0) as i64;
        let squares_y = get_f64(fields, "grid.squares_y", 0.0) as i64;
        let mut values: Vec<i64> = match fields.get("ocean_values") {
            Some(Value::List(items)) => items.iter().map(|v| v.as_i128().unwrap_or(0) as i64).collect(),
            _ => Vec::new(),
        };
        if values.len() as i64 != squares_x * squares_y {
            continue;
        }
        if !is_axis_aligned(fields) {
            return Err(PackageError::Other(format!("Ocean_Map {} is rotated; world.oceans cannot hold it", map.id)));
        }
        let x0 = js_round(get_f64(fields, "base.position.x", 0.0) + get_f64(fields, "grid.corner.x", 0.0)) as i64;
        let y0 = js_round(get_f64(fields, "base.position.y", 0.0) + get_f64(fields, "grid.corner.y", 0.0)) as i64;
        let squares = ocean_squares(fields);
        if truthy(fields, "detect_holes") {
            let empty = HashSet::new();
            let map_holes = holes.get(&map.pid).unwrap_or(&empty);
            for (k, [x, y]) in squares.iter().enumerate() {
                if map_holes.contains(&(*x, *y)) {
                    values[k] &= !1;
                } else {
                    values[k] |= 1;
                }
            }
        }
        let surface = get_f64(fields, "base.position.z", 0.0);
        let is_drawn = get_str(fields, "kind", "") != "PLAYER_BLOCKING_ONLY" && (exists || !listed);
        let index = out.oceans.len();
        for (k, value) in values.iter().enumerate() {
            if value & 1 == 0 {
                continue;
            }
            let [i, j] = world.cell(squares[k][0], squares[k][1]);
            out.water.entry(world.column_key(i, j)).or_default().push(index);
            let flow = (value >> 2) & 7;
            if is_drawn && flow != 0 {
                out.rivers.push([i, j, js_round(surface) as i64, flow]);
            }
        }
        let [i0, j0] = world.cell(x0, y0);
        out.oceans.push(OceanRow {
            pid: map.pid,
            z: surface,
            layer: ground_layer(&world.table, surface, None),
            i: i0,
            j: j0,
            sx: squares_x,
            sy: squares_y,
            exists: if listed { Some(exists as u8) } else { None },
        });
    }
    Ok(out)
}

fn collect_mirror_facings(world: &World) -> Vec<(u32, i64, i64)> {
    world
        .of_type("Mirror")
        .iter()
        .map(|mirror| {
            let fields = &mirror.fields;
            let quarter_turns = modulo(js_round(get_f64(fields, "base.theta_target", 0.0) / 90.0), 4.0) as i64;
            let shape = if truthy(fields, "is_vertical") && truthy(fields, "is_vertical_downward") {
                2
            } else if truthy(fields, "is_vertical") {
                1
            } else {
                0
            };
            (mirror.pid, quarter_turns, shape)
        })
        .collect()
}

fn beam_direction(fields: &Fields) -> [i64; 3] {
    [axis_side(fields).unwrap_or(-1), truthy(fields, "vertical_up") as i64, truthy(fields, "vertical_down") as i64]
}

fn build_teleporters(world: &World) -> (Vec<FullTeleporter>, HashMap<u32, usize>) {
    let mut pads = Vec::new();
    for teleporter in world.of_type("Teleporter") {
        let fields = &teleporter.fields;
        let [x, y, z] = integer_position(fields);
        let mut pad = FullTeleporter {
            pad: Teleporter {
                pid: teleporter.pid,
                p: [x as f64, y as f64, z as f64],
                l: world.teleporter_layer(fields),
                major: (get_str(fields, "teleporter_type", "") == "MAJOR") as u8,
                target: ref_of(fields.get("target_id")),
                en: (get_f64(fields, "enabled_t_target", 0.0) > 0.0) as u8,
                disc: None,
                gold: None,
            },
            also: None,
            also2: None,
            ex: None,
            g: None,
            ag: None,
            to: None,
        };
        let also = ref_of(fields.get("also_discover"));
        if also != 0 {
            pad.also = Some(also);
        }
        let also2 = ref_of(fields.get("also_discover2"));
        if also2 != 0 {
            pad.also2 = Some(also2);
        }
        if truthy(fields, "discovered") {
            pad.pad.disc = Some(1);
        }
        if truthy(fields, "gold_room_endpoint") {
            pad.pad.gold = Some(1);
        }
        let (listed, exists) = world.existence(fields);
        if listed {
            pad.ex = Some(exists as u8);
        }
        pads.push(pad);
    }
    let pad_index: HashMap<u32, usize> = pads.iter().enumerate().map(|(i, pad)| (pad.pad.pid, i)).collect();
    let mut positions: HashMap<u32, Position> = HashMap::new();
    for entities in world.by_type.values() {
        for entity in entities {
            let [x, y, z] = integer_position(&entity.fields);
            positions.insert(entity.pid, [x as f64, y as f64, z as f64]);
        }
    }
    for pad in &mut pads {
        let target = pad.pad.target;
        if target != 0 && !pad_index.contains_key(&target) {
            if let Some(position) = positions.get(&target) {
                pad.to = Some(*position);
            }
        }
    }
    (pads, pad_index)
}

fn build_treasures(world: &World) -> Vec<TreasureDisplay> {
    let mut treasures: Vec<TreasureDisplay> = world
        .of_type("Treasure_Display")
        .iter()
        .map(|entity| {
            let [x, y, z] = integer_position(&entity.fields);
            TreasureDisplay { pid: entity.pid, p: [x as f64, y as f64, z as f64], i: get_f64(&entity.fields, "treasure_index", 0.0) as usize }
        })
        .collect();
    treasures.sort_by_key(|t| t.i);
    treasures
}

fn build_gold_rooms(world: &World, pads: &[FullTeleporter], pad_index: &HashMap<u32, usize>) -> Vec<GoldRoomRow> {
    let mut rooms = Vec::new();
    for tower in world.of_type("Tower") {
        let pad_pid = ref_of(tower.fields.get("teleporter_id"));
        let Some(&pad_position) = pad_index.get(&pad_pid) else { continue };
        let pad = &pads[pad_position];
        let Some(&endpoint) = pad_index.get(&pad.pad.target) else { continue };
        if !pads[endpoint].pad.is_gold() {
            continue;
        }
        rooms.push(GoldRoomRow { tower_pid: tower.pid, pad: pad_position, endpoint });
    }
    rooms
}

fn is_lower_box(b: &FastTravelBox, best: &FastTravelBox) -> bool {
    if b.z != best.z {
        b.z < best.z
    } else {
        b.extent < best.extent
    }
}

pub fn build_world(pkg: &Package) -> Result<WorldModel, PackageError> {
    let world = World::new(pkg)?;
    let (columns, groups) = collect_walls(&world);
    let floors = collect_floors(&world);
    let oceans = collect_oceans(&world)?;
    let usable_groups: Vec<WallGroup> = groups
        .into_iter()
        .filter(|group| !group.cells.is_empty() && group.cells.iter().all(|[_, _, z]| z + (Z_OFFSET as i64) >= 0 && z + (Z_OFFSET as i64) < Z_BYTES))
        .collect();

    let monsters = world
        .of_type("Monster")
        .iter()
        .map(|monster| {
            let dragon = has_flag(&monster.fields, "constant_flags", "DRAGON");
            let facing = if dragon { axis_side(&monster.fields) } else { None };
            if let Some(facing) = facing {
                world.row(monster, vec![facing])
            } else if has_flag(&monster.fields, "constant_flags", "GOBLIN") {
                world.row(monster, vec![-1])
            } else {
                world.row(monster, vec![-2])
            }
        })
        .collect();
    let mut wardrobes = Vec::new();
    for wardrobe in world.of_type("Wardrobe") {
        let Some(side) = axis_side(&wardrobe.fields) else { continue };
        let skills = flags_of(&wardrobe.fields, "skill_flags");
        let skill = if skills.iter().any(|s| s == "PROTECTION") {
            1
        } else if !skills.is_empty() {
            2
        } else {
            0
        };
        wardrobes.push(world.row(wardrobe, vec![side, skill]));
    }
    let lights = world
        .of_type("Promesst_Light")
        .iter()
        .map(|light| {
            let [side, up, down] = beam_direction(&light.fields);
            world.row(light, vec![side, up, down, truthy(&light.fields, "powered") as i64, world.power_of(light.fields.get("color"))])
        })
        .collect();
    let mirrorable_bit = world.rock_bit.get("MIRRORABLE").copied().unwrap_or(0);
    let skippable_bit = world.rock_bit.get("SKIPPABLE").copied().unwrap_or(0);
    let mut mirrorable: Vec<u32> = world
        .of_type("Rock")
        .iter()
        .filter(|rock| world.rock_bits(&rock.fields) & mirrorable_bit != 0)
        .map(|rock| rock.pid)
        .chain(world.of_type("Rover").iter().filter(|rover| truthy(&rover.fields, "mirrorable")).map(|rover| rover.pid))
        .collect();
    mirrorable.sort_unstable();
    let mut skippable: Vec<u32> =
        world.of_type("Rock").iter().filter(|rock| world.rock_bits(&rock.fields) & skippable_bit != 0).map(|rock| rock.pid).collect();
    skippable.sort_unstable();
    let magic_mirrors: HashSet<u32> = world.of_type("Mirror").iter().filter(|m| truthy(&m.fields, "is_magic")).map(|m| m.pid).collect();

    let mut movables = Vec::new();
    for (kind, type_name) in MOVABLES.iter().enumerate() {
        for entity in world.of_type(type_name) {
            let [i, j, z] = world.cell_of(&entity.fields);
            movables.push(MovableRow { pid: entity.pid, i: i as i32, j: j as i32, z: z as i32, kind: kind as u8, exists: world.exists_column(&entity.fields) });
        }
    }

    let mut grid = WorldGrid { corner: [world.corner_x, world.corner_y], size: [world.width as usize, world.height as usize], zoff: Z_OFFSET, ft: None };
    if let Some(first) = world.fast_travel.first() {
        let mut lowest = first;
        for b in &world.fast_travel {
            if is_lower_box(b, lowest) {
                lowest = b;
            }
        }
        grid.ft = Some(GridFastTravel {
            corner: [get_f64(&world.settings, "fast_travel_corner.x", 0.0), get_f64(&world.settings, "fast_travel_corner.y", 0.0)],
            size: [get_f64(&world.settings, "fast_travel_extents.x", 0.0), get_f64(&world.settings, "fast_travel_extents.y", 0.0)],
            z: (lowest.z - lowest.extent.abs() - 0.5).ceil() as i32,
        });
    }

    let area_pins = world
        .of_type("Area_Pin")
        .iter()
        .map(|pin| {
            let [x, y, z] = integer_position(&pin.fields);
            (pin.pid, x as i32, y as i32, z as i32)
        })
        .collect();
    let (teleporters, pad_index) = build_teleporters(&world);
    let gold_rooms = build_gold_rooms(&world, &teleporters, &pad_index);
    Ok(WorldModel {
        grid,
        table: world.table,
        columns,
        groups: usable_groups,
        floors,
        oceans: oceans.oceans,
        water: oceans.water,
        rivers: oceans.rivers,
        rocks: world.rows("Rock"),
        lilies: world.rows("Lily"),
        trees: world.rows("Tree"),
        movables,
        monsters,
        wardrobes,
        lights,
        mirror_facings: collect_mirror_facings(&world),
        magic_mirrors,
        skippable,
        mirrorable,
        area_pins,
        teleporters,
        treasure_displays: build_treasures(&world),
        gold_rooms,
    })
}
