//! The marker icons, drawn from the game's own models on the first start (then cached): an
//! orthographic three-quarter view of one mesh (or a few) of the entity type a mark stands for, with
//! the tints of a placed entity of that type, lit by a key, a fill and a rim light, with a dark
//! outline and a soft drop shadow. The area emblems, tower badges, voice log and hero are the game's
//! own textures fitted into the square. Nothing is redistributed: every image comes from the
//! player's installation.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use super::animation;
use super::materials::{normalized, srgb_to_linear, Color, Kind, Materials, Shading, ShadingEntity, TextureSet};
use super::mesh::{self, TriangleList};
use super::paint::PaintData;
use super::texture::{read_texture, Texture};
use super::{material_overrides, tint_field, MapImage};
use crate::data::HeldKind;
use crate::gamedata::package::{get_f64, get_str, ref_of, Entity, Fields, Package, Value};

/// The side of an icon in pixels.
pub const ICON_SIZE: usize = 128;
const ICON_MARGIN: usize = 5;
const SUPERSAMPLE: usize = 4;
const OUTLINE_PIXELS: f32 = 1.4;
const GLASS_OPACITY: f32 = 0.4;
const GLOW_STRENGTH: f32 = 0.8;
const OUTLINE_COLOR: Color = [0.012, 0.01, 0.02];
const OUTLINE_OPACITY: f32 = 0.85;
const SHADOW_OFFSET_PIXELS: f32 = 1.6;
const SHADOW_BLUR_PIXELS: f32 = 2.2;
const SHADOW_OPACITY: f32 = 0.38;
const EXPOSURE: f32 = 1.35;
const AMBIENT: f32 = 0.42;
const KEY_STRENGTH: f32 = 0.8;
const FILL_STRENGTH: f32 = 0.28;
const RIM_STRENGTH: f32 = 0.35;

#[derive(Clone, Copy)]
struct View {
    azimuth: f32,
    elevation: f32,
}

const DEFAULT_VIEW: View = View { azimuth: 25.0, elevation: 42.0 };
const FACE_VIEW: View = View { azimuth: 90.0, elevation: 24.0 };
const TOP_VIEW: View = View { azimuth: 0.0, elevation: 90.0 };
const FACING_VIEW: View = View { azimuth: 0.0, elevation: 70.0 };

const ENTITY_TYPES: [&str; 18] = [
    "Freezer",
    "Sign",
    "Teleporter",
    "Level_Entry",
    "View_Giver",
    "Tower",
    "Treasure_Display",
    "Area_Pin",
    "Rock",
    "Gem",
    "Mirror",
    "Promesst_Light",
    "Rover",
    "Monster",
    "Wardrobe",
    "Lily",
    "Tree",
    "Friendly_Dragon",
];

/// The area emblems of the game (`local_area_image` of an Area_Pin): one per world and one per pair.
const AREA_EMBLEMS: [&str; 10] = ["Mirror", "Prom", "Skipping", "Soko", "Prom_Mirror", "Skipping_Mirror", "Skipping_Prom", "Soko_Mirror", "Soko_Prom", "Soko_Skipping"];
/// The tower badges (`tower_status_<worlds>[_gold]`).
const TOWER_BADGES: [&str; 10] = ["h", "m", "s", "p", "hm", "hs", "hp", "ms", "mp", "sp"];

/// The glow colours of the Level_Entry groups, tuned so the five tell apart at icon size.
const GLOW_GROUPS: [(&str, &str); 5] = [("green", "#4fe06c"), ("orange", "#ff8a1e"), ("yellow", "#ffd21a"), ("blue", "#2ab4ff"), ("purple", "#b048ff")];
/// The level pads in the viewer's own stone colours, stronger than the game's.
const STONE_LOCKED: &str = "#4a5058";
const STONE_OPEN: &str = "#8c8a80";
const STONE_SOLVED: &str = "#8a7440";

/// Skinned meshes drawn in the first frame of the animation a sleeping monster plays.
const IDLE_CLIPS: [(&str, &str); 3] = [("soko1_goblin", "goblin_inactive_idle_02"), ("soko1_dragon", "sokodragon_inactive_idle_02"), ("CHAR_Dragon_Adult_A", "promAdultDragon_inactive_idle_01")];

/// The Mirrors and Promesst_Lights show which way they face.
const ORIENTED_TYPES: [&str; 2] = ["Mirror", "Promesst_Light"];

#[derive(Clone, Copy, PartialEq)]
enum Where {
    Any,
    Gold,
    NotGold,
}

#[derive(Clone, Copy)]
struct ViewerColors {
    stone: Color,
    /// None: no glowing parts.
    glow: Option<Color>,
}

/// What to draw for one icon: the placed entity whose tints are used (the first of `type_name` with
/// `mesh`, `pid` and `where_` when given), the meshes drawn (`parts`, else the entity's own), the
/// entity colour field that colours the glowing parts, viewer colours that replace the entity's.
#[derive(Clone)]
struct Spec {
    name: String,
    type_name: &'static str,
    mesh: String,
    where_: Where,
    parts: Vec<String>,
    effect: Option<&'static str>,
    viewer: Option<ViewerColors>,
    view: View,
    outline: f32,
    shadow: bool,
    with_treasure: bool,
    pid: Option<u32>,
    oriented: bool,
}

impl Spec {
    fn new(name: &str, type_name: &'static str, mesh: &str) -> Spec {
        Spec {
            name: name.to_string(),
            type_name,
            mesh: mesh.to_string(),
            where_: Where::Any,
            parts: Vec::new(),
            effect: None,
            viewer: None,
            view: DEFAULT_VIEW,
            outline: OUTLINE_PIXELS,
            shadow: true,
            with_treasure: false,
            pid: None,
            oriented: false,
        }
    }

    fn view(mut self, view: View) -> Spec {
        self.view = view;
        self
    }
}

fn hex_to_linear(hex: &str) -> Color {
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0);
    [srgb_to_linear(byte(1)), srgb_to_linear(byte(3)), srgb_to_linear(byte(5))]
}

fn level_pad_specs() -> Vec<Spec> {
    let mut specs = Vec::new();
    for (prefix, mesh) in [("level-", "GAME_OVER_Entry_"), ("level-tower-", "GAME_OVER_Entry_Hero_")] {
        let locked = format!("{mesh}Locked_A");
        let available = format!("{mesh}Available_A");
        let mut pad = Spec::new(&format!("{prefix}locked"), "Level_Entry", &locked).view(TOP_VIEW);
        pad.viewer = Some(ViewerColors { stone: hex_to_linear(STONE_LOCKED), glow: None });
        specs.push(pad);
        let mut pad = Spec::new(&format!("{prefix}solved"), "Level_Entry", &available).view(TOP_VIEW);
        pad.viewer = Some(ViewerColors { stone: hex_to_linear(STONE_SOLVED), glow: None });
        specs.push(pad);
        for (group, glow) in GLOW_GROUPS {
            let mut pad = Spec::new(&format!("{prefix}available-{group}"), "Level_Entry", &available).view(TOP_VIEW);
            pad.viewer = Some(ViewerColors { stone: hex_to_linear(STONE_OPEN), glow: Some(hex_to_linear(glow)) });
            specs.push(pad);
        }
    }
    specs
}

fn icon_specs() -> Vec<Spec> {
    let mut teleporter = Spec::new("teleporter", "Teleporter", "GAME_OVER_Reset_B").view(TOP_VIEW);
    teleporter.effect = Some("color_discovered");
    let mut pad = Spec::new("pad", "Teleporter", "GAME_OVER_Reset_C").view(TOP_VIEW);
    pad.effect = Some("color_discovered");
    pad.where_ = Where::NotGold;
    let mut gold_room = Spec::new("gold-room", "Teleporter", "GAME_OVER_Reset_C").view(TOP_VIEW);
    gold_room.effect = Some("color_discovered");
    gold_room.where_ = Where::Gold;
    let mut treasure = Spec::new("treasure", "Treasure_Display", "GAME_SKIP_Treasure_Plinth_A");
    treasure.with_treasure = true;
    let mut treasure_taken = Spec::new("treasure-taken", "Treasure_Display", "GAME_SKIP_Treasure_Plinth_A");
    treasure_taken.parts = vec!["GAME_SKIP_Treasure_Chest_Open_A".to_string()];
    let mut specs = vec![
        Spec::new("ice-cage", "Freezer", "GAME_OVER_Freezer_A"),
        Spec::new("ice-gate", "Freezer", "GAME_OVER_Freezer_B").view(FACE_VIEW),
        Spec::new("sign", "Sign", "overworld_plaque").view(FACE_VIEW),
        teleporter,
        pad,
        gold_room,
        Spec::new("map-scroll", "View_Giver", "GAME_EX_CamControl_Scroll"),
        Spec::new("area-pin", "Area_Pin", "GAME_EX_CamControl_Map_Pin_A"),
        treasure,
        treasure_taken,
    ];
    specs.extend(level_pad_specs());
    specs
}

/// One icon per kind of object in the world, drawn from the placed entity the data names.
fn held_specs(held: &[HeldKind]) -> Vec<Spec> {
    held.iter()
        .filter(|kind| !kind.mesh.is_empty())
        .map(|kind| {
            let type_name: &'static str = ENTITY_TYPES.iter().copied().find(|t| *t == kind.type_name).unwrap_or("Rock");
            let mut spec = Spec::new(&kind.name, type_name, &kind.mesh);
            spec.pid = Some(kind.pid);
            spec.oriented = ORIENTED_TYPES.contains(&type_name);
            if type_name == "Mirror" {
                spec.view = FACING_VIEW;
            }
            if type_name == "Promesst_Light" || type_name == "Lily" {
                spec.view = TOP_VIEW;
            }
            spec
        })
        .collect()
}

// ---- scenes ---------------------------------------------------------------------------------------

/// A mesh with the positions and normals it is drawn with, its vertex paint and the shading of each
/// triangle list.
struct Part {
    vertex_count: usize,
    positions: Vec<f32>,
    normals: Vec<f32>,
    uvs: Vec<f32>,
    paint: Vec<u8>,
    lists: Vec<(TriangleList, Option<Arc<Shading>>)>,
    indices: Vec<u32>,
}

struct Context<'a> {
    game_dir: &'a Path,
    materials: Materials,
    textures: TextureSet,
    paint: PaintData,
    entities: Vec<Entity>,
    /// The mesh of every overworld entity, for the treasure items.
    mesh_of: HashMap<u32, String>,
}

fn vector_field(fields: &Fields, prefix: &str) -> Option<[f32; 4]> {
    if !fields.contains_key(&format!("{prefix}.x")) {
        return None;
    }
    Some([
        get_f64(fields, &format!("{prefix}.x"), 0.0) as f32,
        get_f64(fields, &format!("{prefix}.y"), 0.0) as f32,
        get_f64(fields, &format!("{prefix}.z"), 0.0) as f32,
        get_f64(fields, &format!("{prefix}.w"), 0.0) as f32,
    ])
}

/// The colour a glowing part emits for a state colour [r, g, b, intensity]: its hue, dimmer for a
/// dim or weak colour.
fn glow_color(state: [f32; 4]) -> Color {
    let hue = normalized([state[0], state[1], state[2]]);
    let largest = state[0].max(state[1]).max(state[2]).max(1e-6);
    let brightness = 0.5 + 0.5 * state[3].min(30.0) / 30.0;
    let strength = brightness * largest.min(1.0).sqrt();
    [hue[0] * strength, hue[1] * strength, hue[2] * strength]
}

/// A mesh shaded for `entity`, posed by its idle clip when it is a sleeping monster.
fn load_part(ctx: &mut Context, mesh_name: &str, pid: u32, fields: &Fields, effect: Option<&str>, viewer: Option<ViewerColors>) -> Result<Part, String> {
    let mesh = mesh::read_mesh(ctx.game_dir, mesh_name)?;
    let lod = mesh.lods.first().ok_or_else(|| format!("{mesh_name}: no LOD"))?;
    let overrides = material_overrides(fields);
    let mut entity = ShadingEntity { tint_a: tint_field(fields, "base.tint_color_a"), tint_b: tint_field(fields, "base.tint_color_b"), effect: None, no_glow: false, accessory_mask: None };
    if let Some(Value::Num(mask)) = fields.get("accessory_mask") {
        entity.accessory_mask = Some(*mask as u32);
    }
    if let Some(effect) = effect {
        entity.effect = vector_field(fields, effect).map(glow_color);
    }
    if let Some(viewer) = viewer {
        entity.tint_a = viewer.stone;
        entity.tint_b = viewer.stone;
        match viewer.glow {
            Some(glow) => entity.effect = Some(glow),
            None => entity.no_glow = true,
        }
    }
    let lists: Vec<(TriangleList, Option<Arc<Shading>>)> = lod
        .lists
        .iter()
        .map(|list| {
            let name = overrides.get(list.material).filter(|o| !o.is_empty()).cloned().unwrap_or_else(|| mesh.materials.get(list.material).cloned().unwrap_or_default());
            (list.clone(), ctx.materials.shading_for(&name, &entity, &mut ctx.textures).map(Arc::new))
        })
        .collect();
    let paint = match ctx.paint.range_for_mesh(pid, &mesh) {
        Some(range) => ctx.paint.bytes(&range).to_vec(),
        None => mesh.colors.clone(),
    };
    let posed = IDLE_CLIPS
        .iter()
        .find(|(name, _)| *name == mesh_name)
        .and_then(|(_, clip)| animation::read_first_frame(ctx.game_dir, clip).ok())
        .and_then(|bones| animation::skin_mesh(&mesh, &animation::world_matrices(&bones)));
    let (positions, normals) = posed.unwrap_or_else(|| (mesh.positions.clone(), mesh.normals.clone()));
    Ok(Part { vertex_count: mesh.vertex_count, positions, normals, uvs: mesh.uvs.clone(), paint, lists, indices: lod.indices.clone() })
}

fn bounds_of(part: &Part) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for (list, shading) in &part.lists {
        if shading.is_none() {
            continue;
        }
        for k in list.first..list.first + list.count {
            let vertex = part.indices[k] as usize;
            for axis in 0..3 {
                let value = part.positions[vertex * 3 + axis];
                low[axis] = low[axis].min(value);
                high[axis] = high[axis].max(value);
            }
        }
    }
    (low, high)
}

/// The part moved by `offset` and scaled by `scale`.
fn placed(mut part: Part, offset: [f32; 3], scale: f32) -> Part {
    for (k, value) in part.positions.iter_mut().enumerate() {
        *value = *value * scale + offset[k % 3];
    }
    part
}

fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let (vx, vy, vz) = (v[0], v[1], v[2]);
    let tx = 2.0 * (y * vz - z * vy);
    let ty = 2.0 * (z * vx - x * vz);
    let tz = 2.0 * (x * vy - y * vx);
    [vx + w * tx + (y * tz - z * ty), vy + w * ty + (z * tx - x * tz), vz + w * tz + (x * ty - y * tx)]
}

/// The part turned by the entity's orientation.
fn oriented(mut part: Part, fields: &Fields) -> Part {
    let q = [
        get_f64(fields, "base.orientation.x", 0.0) as f32,
        get_f64(fields, "base.orientation.y", 0.0) as f32,
        get_f64(fields, "base.orientation.z", 0.0) as f32,
        get_f64(fields, "base.orientation.w", 1.0) as f32,
    ];
    for k in (0..part.positions.len()).step_by(3) {
        let p = rotate(q, [part.positions[k], part.positions[k + 1], part.positions[k + 2]]);
        part.positions[k..k + 3].copy_from_slice(&p);
        let n = rotate(q, [part.normals[k], part.normals[k + 1], part.normals[k + 2]]);
        part.normals[k..k + 3].copy_from_slice(&n);
    }
    part
}

/// Several parts as one: vertices, paint and triangle lists appended.
fn merge(parts: Vec<Part>) -> Part {
    if parts.len() == 1 {
        return parts.into_iter().next().unwrap();
    }
    let mut merged = Part { vertex_count: 0, positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), paint: Vec::new(), lists: Vec::new(), indices: Vec::new() };
    for part in parts {
        let offset = merged.vertex_count as u32;
        for (list, shading) in part.lists {
            let first = merged.indices.len();
            merged.indices.extend(part.indices[list.first..list.first + list.count].iter().map(|&i| i + offset));
            merged.lists.push((TriangleList { material: 0, count: list.count, first }, shading));
        }
        merged.positions.extend_from_slice(&part.positions);
        merged.normals.extend_from_slice(&part.normals);
        merged.uvs.extend_from_slice(&part.uvs);
        let mut paint = part.paint;
        paint.resize(part.vertex_count * 4, 255);
        merged.paint.extend_from_slice(&paint);
        merged.vertex_count += part.vertex_count;
    }
    merged
}

/// The treasure item stands on top of the plinth, at most half the plinth's width across.
fn plinth_with_treasure(plinth: Part, item: Part) -> Part {
    let (plow, phigh) = bounds_of(&plinth);
    let (ilow, ihigh) = bounds_of(&item);
    let plinth_width = (phigh[0] - plow[0]).max(phigh[1] - plow[1]);
    let item_width = (ihigh[0] - ilow[0]).max(ihigh[1] - ilow[1]).max(1e-6);
    let scale = (plinth_width * 0.5 / item_width).min(1.0);
    let offset = [-((ilow[0] + ihigh[0]) / 2.0) * scale, -((ilow[1] + ihigh[1]) / 2.0) * scale, phigh[2] - ilow[2] * scale];
    merge(vec![plinth, placed(item, offset, scale)])
}

fn build_scene(spec: &Spec, ctx: &mut Context) -> Result<Part, String> {
    let entity = ctx
        .entities
        .iter()
        .find(|entity| {
            entity.type_name == spec.type_name
                && get_str(&entity.fields, "base.mesh", "") == spec.mesh
                && spec.pid.map_or(true, |pid| entity.pid == pid)
                && match spec.where_ {
                    Where::Any => true,
                    Where::Gold => matches!(entity.fields.get("gold_room_endpoint"), Some(Value::Bool(true))),
                    Where::NotGold => !matches!(entity.fields.get("gold_room_endpoint"), Some(Value::Bool(true))),
                }
        })
        .ok_or_else(|| format!("{}: no {} with mesh {}", spec.name, spec.type_name, spec.mesh))?;
    let (pid, fields) = (entity.pid, entity.fields.clone());
    let names: Vec<String> = if spec.parts.is_empty() { vec![spec.mesh.clone()] } else { spec.parts.clone() };
    let mut parts = Vec::new();
    for name in &names {
        parts.push(load_part(ctx, name, pid, &fields, spec.effect, spec.viewer)?);
    }
    if spec.oriented {
        return Ok(merge(parts.into_iter().map(|part| oriented(part, &fields)).collect()));
    }
    if spec.with_treasure {
        let treasure_pid = ref_of(fields.get("treasure_mesh_id"));
        let mesh_name = ctx.mesh_of.get(&treasure_pid).cloned().ok_or_else(|| format!("{}: no entity {treasure_pid} for the treasure", spec.name))?;
        let item = load_part(ctx, &mesh_name, treasure_pid, &Fields::new(), None, None)?;
        let plinth = parts.into_iter().next().unwrap();
        return Ok(plinth_with_treasure(plinth, item));
    }
    Ok(merge(parts))
}

// ---- rendering ------------------------------------------------------------------------------------

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: V3) -> V3 {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let length = if length == 0.0 { 1.0 } else { length };
    [v[0] / length, v[1] / length, v[2] / length]
}

fn combine(terms: &[(f32, V3)]) -> V3 {
    let mut sum = [0.0; 3];
    for (factor, v) in terms {
        for axis in 0..3 {
            sum[axis] += factor * v[axis];
        }
    }
    sum
}

/// The camera axes in world space (z up): the camera sits south of the target for azimuth 0 and
/// turns east with it.
struct Axes {
    to_eye: V3,
    right: V3,
    up: V3,
}

fn camera_axes(view: View) -> Axes {
    let azimuth = view.azimuth.to_radians();
    let elevation = view.elevation.to_radians();
    let to_eye = [elevation.cos() * azimuth.sin(), -elevation.cos() * azimuth.cos(), elevation.sin()];
    let right = [azimuth.cos(), azimuth.sin(), 0.0];
    let up = cross(to_eye, right);
    Axes { to_eye, right, up }
}

struct Lighting {
    key: V3,
    fill: V3,
    rim: V3,
}

fn lighting_for(axes: &Axes) -> Lighting {
    let (r, u, e) = (axes.right, axes.up, axes.to_eye);
    Lighting {
        key: normalize(combine(&[(-0.55, r), (0.65, u), (0.55, e)])),
        fill: normalize(combine(&[(0.75, r), (0.1, u), (0.45, e)])),
        rim: normalize(combine(&[(-0.2, r), (0.55, u), (-0.8, e)])),
    }
}

struct Canvas {
    full: usize,
    depth: Vec<f32>,
    color: Vec<Color>,
    alpha: Vec<f32>,
    glow: Vec<Color>,
    glow_covered: Vec<bool>,
    screen: Vec<[f32; 3]>,
    light: Lighting,
    to_eye: V3,
}

impl Canvas {
    fn new(size: usize, part: &Part, axes: &Axes, centre: [f32; 2], scale: f32) -> Canvas {
        let full = size * SUPERSAMPLE;
        let half = full as f32 / 2.0;
        let screen = (0..part.vertex_count)
            .map(|vertex| {
                let p = [part.positions[vertex * 3], part.positions[vertex * 3 + 1], part.positions[vertex * 3 + 2]];
                [(dot(p, axes.right) - centre[0]) * scale + half, half - (dot(p, axes.up) - centre[1]) * scale, dot(p, axes.to_eye)]
            })
            .collect();
        Canvas {
            full,
            depth: vec![f32::NEG_INFINITY; full * full],
            color: vec![[0.0; 3]; full * full],
            alpha: vec![0.0; full * full],
            glow: vec![[0.0; 3]; full * full],
            glow_covered: vec![false; full * full],
            screen,
            light: lighting_for(axes),
            to_eye: axes.to_eye,
        }
    }

    fn lit(&self, albedo: Color, normal: V3) -> Color {
        let key = dot(normal, self.light.key).max(0.0);
        let fill = dot(normal, self.light.fill).max(0.0);
        let facing = dot(normal, self.to_eye).max(0.0);
        let rim = (1.0 - facing).powi(3) * (0.4 + dot(normal, self.light.rim)).max(0.0);
        let hemisphere = AMBIENT + 0.12 * normal[2];
        let light = hemisphere + KEY_STRENGTH * key + FILL_STRENGTH * fill;
        let lighten = |channel: f32| EXPOSURE * (channel * light + channel * RIM_STRENGTH * rim + 0.04 * rim);
        [lighten(albedo[0]), lighten(albedo[1]), lighten(albedo[2])]
    }

    fn blend(&mut self, pixel: usize, color: Color, opacity: f32) {
        for channel in 0..3 {
            self.color[pixel][channel] = self.color[pixel][channel] * (1.0 - opacity) + color[channel] * opacity;
        }
        self.alpha[pixel] += (1.0 - self.alpha[pixel]) * opacity;
    }

    fn draw_list(&mut self, part: &Part, list: &TriangleList, shading: &Shading, mode: Kind) {
        let full = self.full;
        let mut k = list.first;
        while k + 2 < list.first + list.count {
            let (ia, ib, ic) = (part.indices[k] as usize, part.indices[k + 1] as usize, part.indices[k + 2] as usize);
            k += 3;
            let ([ax, ay, az], [bx, by, bz], [cx, cy, cz]) = (self.screen[ia], self.screen[ib], self.screen[ic]);
            // image y points down, so a counter-clockwise front face has a negative area
            let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
            if area >= 0.0 {
                continue;
            }
            let left = ax.min(bx).min(cx).floor().max(0.0) as usize;
            let right = (ax.max(bx).max(cx).ceil() as isize).min(full as isize - 1);
            let top = ay.min(by).min(cy).floor().max(0.0) as usize;
            let bottom = (ay.max(by).max(cy).ceil() as isize).min(full as isize - 1);
            if right < 0 || bottom < 0 {
                continue;
            }
            for y in top..=bottom as usize {
                for x in left..=right as usize {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let wa = ((bx - px) * (cy - py) - (by - py) * (cx - px)) / area;
                    let wb = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) / area;
                    let wc = 1.0 - wa - wb;
                    if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                        continue;
                    }
                    let z = wa * az + wb * bz + wc * cz;
                    let pixel = y * full + x;
                    if z <= self.depth[pixel] {
                        continue;
                    }
                    let u = wa * part.uvs[ia * 2] + wb * part.uvs[ib * 2] + wc * part.uvs[ic * 2];
                    let v = wa * part.uvs[ia * 2 + 1] + wb * part.uvs[ib * 2 + 1] + wc * part.uvs[ic * 2 + 1];
                    let paint = (wa * part.paint[ia * 4] as f32 + wb * part.paint[ib * 4] as f32 + wc * part.paint[ic * 4] as f32) / 255.0;
                    let Some(albedo) = shading.color(u, v, paint, [0.0, 0.0]) else { continue };
                    if mode != Kind::Glow {
                        self.depth[pixel] = z;
                    }
                    if mode == Kind::Glow {
                        for channel in 0..3 {
                            self.glow[pixel][channel] = self.glow[pixel][channel].max(albedo[channel]);
                        }
                        self.glow_covered[pixel] = true;
                        continue;
                    }
                    let normal = normalize([
                        wa * part.normals[ia * 3] + wb * part.normals[ib * 3] + wc * part.normals[ic * 3],
                        wa * part.normals[ia * 3 + 1] + wb * part.normals[ib * 3 + 1] + wc * part.normals[ic * 3 + 1],
                        wa * part.normals[ia * 3 + 2] + wb * part.normals[ib * 3 + 2] + wc * part.normals[ic * 3 + 2],
                    ]);
                    let shaded = self.lit(albedo, normal);
                    if mode == Kind::Glass {
                        self.blend(pixel, shaded, GLASS_OPACITY);
                    } else {
                        self.color[pixel] = shaded;
                        self.alpha[pixel] = 1.0;
                    }
                }
            }
        }
    }

    /// Overlapping glow layers do not add up: a pixel keeps the brightest of them.
    fn apply_glow(&mut self) {
        for pixel in 0..self.alpha.len() {
            if self.glow_covered[pixel] {
                let glow = self.glow[pixel];
                self.blend(pixel, glow, GLOW_STRENGTH);
            }
        }
    }
}

/// Where the drawn triangles fall on the screen: the centre and the scale that fits them into
/// `inner` pixels.
fn frame_of(part: &Part, axes: &Axes, inner: usize) -> ([f32; 2], f32) {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for (list, shading) in &part.lists {
        if shading.is_none() {
            continue;
        }
        for k in list.first..list.first + list.count {
            let vertex = part.indices[k] as usize;
            let p = [part.positions[vertex * 3], part.positions[vertex * 3 + 1], part.positions[vertex * 3 + 2]];
            let x = dot(p, axes.right);
            let y = dot(p, axes.up);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    let extent = (max_x - min_x).max(max_y - min_y).max(1e-6);
    ([(min_x + max_x) / 2.0, (min_y + max_y) / 2.0], (inner * SUPERSAMPLE) as f32 / extent)
}

fn dilate(mask: &[f32], full: usize, radius: i32) -> Vec<f32> {
    let mut offsets = Vec::new();
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= radius * radius {
                offsets.push((dx, dy));
            }
        }
    }
    let mut result = vec![0f32; full * full];
    for y in 0..full as i32 {
        for x in 0..full as i32 {
            let mut covered = 0f32;
            for &(dx, dy) in &offsets {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= full as i32 || ny >= full as i32 {
                    continue;
                }
                covered = covered.max(mask[ny as usize * full + nx as usize]);
            }
            result[y as usize * full + x as usize] = covered;
        }
    }
    result
}

fn box_blur(values: &[f32], full: usize, radius: i32) -> Vec<f32> {
    let width = (radius * 2 + 1) as f32;
    let mut horizontal = vec![0f32; full * full];
    for y in 0..full {
        for x in 0..full as i32 {
            let mut sum = 0.0;
            for dx in -radius..=radius {
                let nx = x + dx;
                if nx >= 0 && nx < full as i32 {
                    sum += values[y * full + nx as usize];
                }
            }
            horizontal[y * full + x as usize] = sum / width;
        }
    }
    let mut result = vec![0f32; full * full];
    for y in 0..full as i32 {
        for x in 0..full {
            let mut sum = 0.0;
            for dy in -radius..=radius {
                let ny = y + dy;
                if ny >= 0 && ny < full as i32 {
                    sum += horizontal[ny as usize * full + x];
                }
            }
            result[y as usize * full + x] = sum / width;
        }
    }
    result
}

fn shifted(values: &[f32], full: usize, shift_y: usize) -> Vec<f32> {
    let mut result = vec![0f32; full * full];
    for y in shift_y..full {
        let source = y - shift_y;
        result[y * full..y * full + full].copy_from_slice(&values[source * full..source * full + full]);
    }
    result
}

fn to_srgb_byte(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let encoded = if c > 0.0031308 { 1.055 * c.powf(1.0 / 2.4) - 0.055 } else { 12.92 * c };
    (encoded * 255.0).round() as u8
}

/// Composites object over outline over shadow and averages the samples into one pixel.
fn resolve(canvas: &Canvas, size: usize, outline: f32, with_shadow: bool) -> MapImage {
    let full = canvas.full;
    let coverage: Vec<f32> = canvas.alpha.iter().map(|&a| if a > 0.0 { 1.0 } else { 0.0 }).collect();
    let halo = dilate(&coverage, full, (outline * SUPERSAMPLE as f32).round() as i32);
    let shadow = if with_shadow {
        let offset = shifted(&halo, full, (SHADOW_OFFSET_PIXELS * SUPERSAMPLE as f32).round() as usize);
        box_blur(&offset, full, (SHADOW_BLUR_PIXELS * SUPERSAMPLE as f32).round() as i32)
    } else {
        vec![0f32; full * full]
    };
    let mut rgba = vec![0u8; size * size * 4];
    let samples = (SUPERSAMPLE * SUPERSAMPLE) as f32;
    for y in 0..size {
        for x in 0..size {
            let (mut red, mut green, mut blue, mut alpha) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    let pixel = (y * SUPERSAMPLE + sy) * full + x * SUPERSAMPLE + sx;
                    let object_alpha = canvas.alpha[pixel];
                    let outline_alpha = halo[pixel] * OUTLINE_OPACITY;
                    let shadow_alpha = shadow[pixel] * SHADOW_OPACITY;
                    // premultiplied, from the bottom: shadow (black), outline, object
                    let mut r = OUTLINE_COLOR[0] * outline_alpha;
                    let mut g = OUTLINE_COLOR[1] * outline_alpha;
                    let mut b = OUTLINE_COLOR[2] * outline_alpha;
                    let mut a = shadow_alpha * (1.0 - outline_alpha) + outline_alpha;
                    r = r * (1.0 - object_alpha) + canvas.color[pixel][0] * object_alpha;
                    g = g * (1.0 - object_alpha) + canvas.color[pixel][1] * object_alpha;
                    b = b * (1.0 - object_alpha) + canvas.color[pixel][2] * object_alpha;
                    a = a * (1.0 - object_alpha) + object_alpha;
                    red += r;
                    green += g;
                    blue += b;
                    alpha += a;
                }
            }
            let at = (y * size + x) * 4;
            if alpha > 0.0 {
                rgba[at] = to_srgb_byte(red / alpha);
                rgba[at + 1] = to_srgb_byte(green / alpha);
                rgba[at + 2] = to_srgb_byte(blue / alpha);
            }
            rgba[at + 3] = (alpha / samples * 255.0).round() as u8;
        }
    }
    MapImage { width: size, height: size, rgba }
}

fn render_part(part: &Part, view: View, size: usize, margin: usize, outline: f32, shadow: bool) -> MapImage {
    let axes = camera_axes(view);
    let (centre, scale) = frame_of(part, &axes, size - 2 * margin);
    let mut canvas = Canvas::new(size, part, &axes, centre, scale);
    for mode in [Kind::Solid, Kind::Glow, Kind::Glass] {
        for (list, shading) in &part.lists {
            if let Some(shading) = shading {
                if shading.kind == mode {
                    canvas.draw_list(part, list, shading, mode);
                }
            }
        }
        if mode == Kind::Glow {
            canvas.apply_glow();
        }
    }
    resolve(&canvas, size, outline, shadow)
}

/// How much of the source pixel `index` lies in the span [from, to) of source coordinates.
fn overlap(index: usize, from: f32, to: f32) -> f32 {
    ((index as f32 + 1.0).min(to) - (index as f32).max(from)).max(0.0)
}

/// The texture scaled down to fit a `size` square, centred and keeping its aspect, each output
/// pixel the exact area average of the source pixels it covers, on premultiplied colours.
fn fit_square(texture: &Texture, size: usize) -> MapImage {
    let (width, height) = (texture.width, texture.height);
    let scale = width.max(height) as f32 / size as f32;
    let fitted_width = ((width as f32 / scale).round() as usize).max(1);
    let fitted_height = ((height as f32 / scale).round() as usize).max(1);
    let left = (size - fitted_width) / 2;
    let top = (size - fitted_height) / 2;
    let mut out = vec![0u8; size * size * 4];
    for y in 0..fitted_height {
        let from_y = y as f32 * height as f32 / fitted_height as f32;
        let to_y = (y + 1) as f32 * height as f32 / fitted_height as f32;
        for x in 0..fitted_width {
            let from_x = x as f32 * width as f32 / fitted_width as f32;
            let to_x = (x + 1) as f32 * width as f32 / fitted_width as f32;
            let (mut red, mut green, mut blue, mut alpha, mut weight_sum) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for sy in from_y.floor() as usize..(to_y.ceil() as usize).min(height) {
                let weight_y = overlap(sy, from_y, to_y);
                for sx in from_x.floor() as usize..(to_x.ceil() as usize).min(width) {
                    let weight = weight_y * overlap(sx, from_x, to_x);
                    let at = (sy * width + sx) * 4;
                    let coverage = texture.pixels[at + 3] as f32 / 255.0 * weight;
                    red += texture.pixels[at] as f32 * coverage;
                    green += texture.pixels[at + 1] as f32 * coverage;
                    blue += texture.pixels[at + 2] as f32 * coverage;
                    alpha += coverage;
                    weight_sum += weight;
                }
            }
            let target = ((top + y) * size + left + x) * 4;
            if alpha > 0.0 {
                out[target] = (red / alpha).round() as u8;
                out[target + 1] = (green / alpha).round() as u8;
                out[target + 2] = (blue / alpha).round() as u8;
            }
            if weight_sum > 0.0 {
                out[target + 3] = (alpha / weight_sum * 255.0).round() as u8;
            }
        }
    }
    MapImage { width: size, height: size, rgba: out }
}

/// Draws every icon from the game's models and textures: the marks, the level pads, the held
/// objects, then the texture icons (voice log, hero, area emblems, tower badges). An icon whose
/// model cannot be drawn is reported and left out.
pub fn render_icons(game_dir: &Path, pkg: &Package, held: &[HeldKind], progress: &mut dyn FnMut(&str)) -> Result<Vec<(String, MapImage)>, String> {
    progress("Reading the icons' entities");
    let types: HashSet<&str> = ENTITY_TYPES.into_iter().collect();
    let entities = pkg.level_with_defaults("overworld", &types).map_err(|e| e.to_string())?;
    let mesh_of: HashMap<u32, String> = pkg.level("overworld", None).map_err(|e| e.to_string())?.into_iter().map(|entity| (entity.pid, get_str(&entity.fields, "base.mesh", ""))).collect();
    let mut ctx = Context { game_dir, materials: Materials::open(game_dir)?, textures: TextureSet::new(game_dir), paint: PaintData::read(game_dir, "overworld")?, entities, mesh_of };

    progress("Reading the icons' models");
    let mut specs = icon_specs();
    specs.extend(held_specs(held));
    let mut scenes: Vec<(Spec, Part)> = Vec::new();
    for spec in specs {
        match build_scene(&spec, &mut ctx) {
            Ok(part) => scenes.push((spec, part)),
            Err(error) => progress(&format!("Icon left out: {error}")),
        }
    }

    progress(&format!("Drawing {} icons", scenes.len()));
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let chunk = scenes.len().div_ceil(threads).max(1);
    let mut icons: Vec<(String, MapImage)> = std::thread::scope(|scope| {
        let handles: Vec<_> = scenes
            .chunks(chunk)
            .map(|scenes| scope.spawn(move || scenes.iter().map(|(spec, part)| (spec.name.clone(), render_part(part, spec.view, ICON_SIZE, ICON_MARGIN, spec.outline, spec.shadow))).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|handle| handle.join().unwrap_or_default()).collect()
    });

    progress("Reading the icons' textures");
    let mut texture_icons: Vec<(String, String)> = vec![("voice-log".to_string(), "UI_Voice_Log_Activate".to_string()), ("hero".to_string(), "wheel_queen".to_string())];
    for emblem in AREA_EMBLEMS {
        texture_icons.push((format!("area-{}", emblem.to_lowercase().replace('_', "-")), format!("OverworldIcon_{emblem}")));
    }
    for worlds in TOWER_BADGES {
        texture_icons.push((format!("tower-{worlds}"), format!("tower_status_{worlds}")));
        texture_icons.push((format!("tower-{worlds}-gold"), format!("tower_status_{worlds}_gold")));
    }
    for (name, texture_name) in texture_icons {
        match read_texture(game_dir, &texture_name, usize::MAX) {
            Some(texture) => icons.push((name, fit_square(&texture, ICON_SIZE))),
            None => progress(&format!("Icon left out: no texture {texture_name} for {name}")),
        }
    }
    Ok(icons)
}
