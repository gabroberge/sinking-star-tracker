//! The map images: a top-down software render of the overworld, one image per map layer, drawn
//! from the game's own meshes, textures, materials and vertex paint in the player's installation.
//! Drawing at runtime means no game asset is redistributed. Lighting is a fixed key light from the
//! north-west plus a hemisphere term; shadows, normal maps and
//! reflections are not modelled, and skinned models (characters, monsters) are left out.

pub mod animation;
pub mod asset;
pub mod icons;
pub mod materials;
pub mod mesh;
pub mod paint;
pub mod texture;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use base64::Engine;

use crate::data::ProgressMap;
use crate::gamedata::map::Scenery;
use crate::gamedata::package::{get_f64, get_str, has_flag, Entity, Fields, Package, Value};
use materials::{mix, multiply, normalized, Color, Kind, Materials, Shading, TextureSet, WHITE};
use mesh::Mesh;
use paint::PaintData;

/// Bump when the renderer's output changes, so cached images are drawn again.
pub const RENDER_VERSION: u32 = 8;
/// Output pixels per map square.
pub const PIXELS_PER_SQUARE: usize = 32;
const SUPERSAMPLE: usize = 2;
/// Output rows one band of the image covers; a thread draws one band at a time.
const BAND_ROWS: usize = 32;
/// The share of the drawing's progress that placing the models takes.
const PLACING_SHARE: f32 = 0.15;
/// The light on a surface, relative to its albedo: the layer's sun (white unless the Sun entity
/// says otherwise) on what faces it, and the sky's colour on what faces up. Both strengths are
/// calibrated against the game's own view of the map, where a flat, untinted surface shows at
/// about 1.4 times its albedo with the sky's blue in it.
const SUN_STRENGTH: f32 = 1.0;
const SKY_STRENGTH: f32 = 0.64;
/// The sky's colour where a layer has no Sky entity with a colour band: the overworld's.
const DEFAULT_SKY_BAND: Color = [0.306, 0.41, 0.523];
const GLASS_OPACITY: f32 = 0.4;
const GLOW_STRENGTH: f32 = 0.8;
/// A model wider than this on the supersampled image is drawn with its full-detail LOD.
const LOD_DETAIL_PIXELS: f32 = 160.0;
const LOD_MEDIUM_PIXELS: f32 = 48.0;
/// A drop of this many metres to a neighbouring pixel darkens it: the map's edge shading.
const EDGE_DROP: f32 = 0.75;
const EDGE_RANGE: f32 = 2.5;
const EDGE_DARKEN: f32 = 0.45;
/// Seen from above, the water's body shows this far from the ocean material's base colour towards
/// its depth colour (calibrated against the game's own view of deep water).
const WATER_BODY_MIX: f32 = 0.15;
/// The share of the material's fresnel bias that reflects the sky's colour band at the surface
/// (calibrated the same way).
const WATER_REFLECTION: f32 = 0.25;
/// The ocean material's values where a square's material gives none (the overworld's ocean).
const DEFAULT_OCEAN: OceanLook = OceanLook { base: [0.0, 0.0245, 0.0638], depth: [0.0, 0.2305, 0.4606], fade_distance: 2.4867, fade_exponent: 5.0, fresnel: 0.2 };

/// Entity types the map never draws: sound, light, particle, fog and editor-only objects, the hero.
const SKIPPED_TYPES: &[&str] = &[
    "Per_Screen_Audio",
    "Audio_Marker",
    "Particle_Source",
    "Light_Probe",
    "Point_Light",
    "Decal",
    "Shadow_Decal",
    "Fog_Volume",
    "Fog_Of_War",
    "Fog_Of_War_Z",
    "Fog_Of_War_Clear",
    "Fog",
    "Camera_Control",
    "Camera_Marker",
    "Marker",
    "Group",
    "Settings",
    "Sky",
    "Sun",
    "Wind",
    "Level_State",
    "Guy",
    "Wall_Set",
    "Ocean_Map",
    "Annihilator",
];

/// One rendered layer, RGBA8 rows, row 0 the north edge, `PIXELS_PER_SQUARE` pixels per square;
/// alpha 0 where nothing is drawn.
#[derive(Debug, Clone)]
pub struct MapImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// A model placed on a layer: one copy; a model across the map's edge has one per side.
struct Placed {
    mesh: Arc<Mesh>,
    lod: usize,
    q: [f32; 4],
    scale: [f32; 3],
    pos: [f32; 3],
    mirrored: bool,
    /// By material index.
    shadings: Arc<Vec<Option<Arc<Shading>>>>,
    paint: Option<std::ops::Range<usize>>,
    /// Supersampled pixel box: x0, y0, x1, y1 (inclusive).
    bbox: [i32; 4],
}

struct WaterSquare {
    i: usize,
    j: usize,
    zw: f32,
    /// The lit colour of the water's body, with the sky's reflection.
    body: Color,
    /// How the floor fades below the surface: gone after this many metres, by this power.
    fade_distance: f32,
    fade_exponent: f32,
}

/// What an ocean's material says about its water.
#[derive(Clone, Copy)]
struct OceanLook {
    base: Color,
    depth: Color,
    fade_distance: f32,
    fade_exponent: f32,
    fresnel: f32,
}

impl OceanLook {
    fn from_keys(keys: &materials::Keys) -> OceanLook {
        OceanLook {
            base: materials::rgb_key(keys, "base_color", DEFAULT_OCEAN.base),
            depth: materials::rgb_key(keys, "depth_color", DEFAULT_OCEAN.depth),
            fade_distance: materials::num_key(keys, "depth_fade_distance", DEFAULT_OCEAN.fade_distance as f64).max(0.01) as f32,
            fade_exponent: materials::num_key(keys, "depth_fade_exponent", DEFAULT_OCEAN.fade_exponent as f64).max(0.1) as f32,
            fresnel: materials::num_key(keys, "fresnel_bias", DEFAULT_OCEAN.fresnel as f64) as f32,
        }
    }
}

/// A layer's light: the direction to its sun, the sun's colour, the sky's colour (normalized, for
/// the light it gives) and the sky's colour band as it is (for reflections).
#[derive(Clone, Copy)]
struct Lighting {
    to_sun: [f32; 3],
    sun_color: Color,
    sky_color: Color,
    sky_band: Color,
}

impl Lighting {
    /// Straight overhead white sun under the overworld's sky.
    fn default() -> Lighting {
        Lighting { to_sun: [0.0, 0.0, 1.0], sun_color: WHITE, sky_color: normalized(DEFAULT_SKY_BAND), sky_band: DEFAULT_SKY_BAND }
    }

    /// The light on a surface with this normal, relative to its albedo.
    fn on(&self, normal: [f32; 3]) -> Color {
        let sun = SUN_STRENGTH * dot(normal, self.to_sun).max(0.0);
        let sky = SKY_STRENGTH * (0.5 + 0.5 * normal[2]);
        [sun * self.sun_color[0] + sky * self.sky_color[0], sun * self.sun_color[1] + sky * self.sky_color[1], sun * self.sun_color[2] + sky * self.sky_color[2]]
    }

    /// The water's body as seen from above: the ocean material's colour under this light plus the
    /// sky's reflection.
    fn water_body(&self, look: &OceanLook) -> Color {
        let lit = multiply(mix(look.base, look.depth, WATER_BODY_MIX), self.on([0.0, 0.0, 1.0]));
        let reflect = WATER_REFLECTION * look.fresnel;
        [lit[0] + reflect * self.sky_band[0], lit[1] + reflect * self.sky_band[1], lit[2] + reflect * self.sky_band[2]]
    }
}

fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let tx = 2.0 * (y * v[2] - z * v[1]);
    let ty = 2.0 * (z * v[0] - x * v[2]);
    let tz = 2.0 * (x * v[1] - y * v[0]);
    [v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx)]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / length, v[1] / length, v[2] / length]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn to_srgb_byte(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let encoded = if c > 0.0031308 { 1.055 * c.powf(1.0 / 2.4) - 0.055 } else { 12.92 * c };
    (encoded * 255.0).round() as u8
}

pub(super) fn tint_field(fields: &Fields, prefix: &str) -> Color {
    if !fields.contains_key(&format!("{prefix}.x")) {
        return WHITE;
    }
    [get_f64(fields, &format!("{prefix}.x"), 1.0) as f32, get_f64(fields, &format!("{prefix}.y"), 1.0) as f32, get_f64(fields, &format!("{prefix}.z"), 1.0) as f32]
}

/// An entity's orientation quaternion (x, y, z, w).
fn orientation(fields: &Fields) -> [f32; 4] {
    [
        get_f64(fields, "base.orientation.x", 0.0) as f32,
        get_f64(fields, "base.orientation.y", 0.0) as f32,
        get_f64(fields, "base.orientation.z", 0.0) as f32,
        get_f64(fields, "base.orientation.w", 1.0) as f32,
    ]
}

pub(super) fn material_overrides(fields: &Fields) -> Vec<String> {
    match fields.get("base.materials") {
        Some(Value::List(items)) => items.iter().map(|item| item.as_str().unwrap_or("").to_string()).collect(),
        _ => Vec::new(),
    }
}

struct Frame {
    corner: [f32; 2],
    squares: [usize; 2],
    /// Supersampled pixels per square.
    s: f32,
}

impl Frame {
    fn screen_x(&self, x: f32) -> f32 {
        (x - self.corner[0] + 0.5) * self.s
    }

    fn screen_y(&self, y: f32) -> f32 {
        (self.squares[1] as f32 - (y - self.corner[1]) - 0.5) * self.s
    }
}

/// The supersampled canvas of one band of rows, and the per-vertex scratch of the model being drawn.
struct Canvas {
    width: usize,
    rows: usize,
    row0: usize,
    depth: Vec<f32>,
    color: Vec<[f32; 3]>,
    alpha: Vec<f32>,
    screen: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    world: Vec<[f32; 2]>,
    light: Lighting,
}

impl Canvas {
    fn new(width: usize, rows: usize, light: Lighting) -> Canvas {
        Canvas {
            width,
            rows,
            row0: 0,
            depth: vec![f32::NEG_INFINITY; width * rows],
            color: vec![[0.0; 3]; width * rows],
            alpha: vec![0.0; width * rows],
            screen: Vec::new(),
            normals: Vec::new(),
            world: Vec::new(),
            light,
        }
    }

    fn reset(&mut self, row0: usize, rows: usize) {
        self.row0 = row0;
        self.rows = rows;
        let n = self.width * rows;
        self.depth.clear();
        self.depth.resize(n, f32::NEG_INFINITY);
        self.color.clear();
        self.color.resize(n, [0.0; 3]);
        self.alpha.clear();
        self.alpha.resize(n, 0.0);
    }

    fn lit(&self, albedo: Color, normal: [f32; 3]) -> Color {
        multiply(albedo, self.light.on(normal))
    }

    fn blend(&mut self, pixel: usize, color: Color, opacity: f32) {
        let below = self.color[pixel];
        self.color[pixel] = mix(below, color, opacity);
        self.alpha[pixel] += (1.0 - self.alpha[pixel]) * opacity;
    }

    /// Draws one placed model into the band.
    fn draw(&mut self, placed: &Placed, paint: &[u8], frame: &Frame) {
        let mesh = &placed.mesh;
        let n = mesh.vertex_count;
        self.screen.clear();
        self.normals.clear();
        self.world.clear();
        for k in 0..n {
            let p = [mesh.positions[k * 3] * placed.scale[0], mesh.positions[k * 3 + 1] * placed.scale[1], mesh.positions[k * 3 + 2] * placed.scale[2]];
            let r = rotate(placed.q, p);
            let world = [r[0] + placed.pos[0], r[1] + placed.pos[1], r[2] + placed.pos[2]];
            self.screen.push([frame.screen_x(world[0]), frame.screen_y(world[1]), world[2]]);
            self.normals.push(rotate(placed.q, [mesh.normals[k * 3], mesh.normals[k * 3 + 1], mesh.normals[k * 3 + 2]]));
            self.world.push([world[0], world[1]]);
        }
        let lod = &mesh.lods[placed.lod.min(mesh.lods.len() - 1)];
        for pass in [Kind::Solid, Kind::Glow, Kind::Glass] {
            for list in &lod.lists {
                let Some(shading) = placed.shadings.get(list.material).and_then(|s| s.as_ref()) else { continue };
                if shading.kind != pass {
                    continue;
                }
                self.draw_list(&lod.indices[list.first..list.first + list.count], mesh, paint, placed.mirrored, shading);
            }
        }
    }

    fn draw_list(&mut self, indices: &[u32], mesh: &Mesh, paint: &[u8], mirrored: bool, shading: &Shading) {
        let width = self.width as i32;
        let band_top = self.row0 as i32;
        let band_bottom = (self.row0 + self.rows) as i32 - 1;
        for tri in indices.chunks_exact(3) {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let [ax, ay, az] = self.screen[ia];
            let [bx, by, bz] = self.screen[ib];
            let [cx, cy, cz] = self.screen[ic];
            // image y points down, so a counter-clockwise front face has a negative area
            let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
            if (!mirrored && area >= 0.0) || (mirrored && area <= 0.0) || area.abs() < 1e-12 {
                continue;
            }
            let left = (ax.min(bx).min(cx).floor() as i32).max(0);
            let right = (ax.max(bx).max(cx).ceil() as i32).min(width - 1);
            let top = (ay.min(by).min(cy).floor() as i32).max(band_top);
            let bottom = (ay.max(by).max(cy).ceil() as i32).min(band_bottom);
            if left > right || top > bottom {
                continue;
            }
            let (ua, va) = (mesh.uvs[ia * 2], mesh.uvs[ia * 2 + 1]);
            let (ub, vb) = (mesh.uvs[ib * 2], mesh.uvs[ib * 2 + 1]);
            let (uc, vc) = (mesh.uvs[ic * 2], mesh.uvs[ic * 2 + 1]);
            let (pa, pb, pc) = (paint[ia * 4] as f32 / 255.0, paint[ib * 4] as f32 / 255.0, paint[ic * 4] as f32 / 255.0);
            let (na, nb, nc) = (self.normals[ia], self.normals[ib], self.normals[ic]);
            let (wa, wb, wc) = (self.world[ia], self.world[ib], self.world[ic]);
            for y in top..=bottom {
                let py = y as f32 + 0.5;
                let row = (y - band_top) as usize * self.width;
                for x in left..=right {
                    let px = x as f32 + 0.5;
                    let wa_ = ((bx - px) * (cy - py) - (by - py) * (cx - px)) / area;
                    let wb_ = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) / area;
                    let wc_ = 1.0 - wa_ - wb_;
                    if wa_ < 0.0 || wb_ < 0.0 || wc_ < 0.0 {
                        continue;
                    }
                    let z = wa_ * az + wb_ * bz + wc_ * cz;
                    let pixel = row + x as usize;
                    if z <= self.depth[pixel] {
                        continue;
                    }
                    let u = wa_ * ua + wb_ * ub + wc_ * uc;
                    let v = wa_ * va + wb_ * vb + wc_ * vc;
                    let paint_weight = wa_ * pa + wb_ * pb + wc_ * pc;
                    let world = [wa_ * wa[0] + wb_ * wb[0] + wc_ * wc[0], wa_ * wa[1] + wb_ * wb[1] + wc_ * wc[1]];
                    let Some(albedo) = shading.color(u, v, paint_weight, world) else { continue };
                    match shading.kind {
                        Kind::Glow => self.blend(pixel, albedo, GLOW_STRENGTH),
                        kind => {
                            self.depth[pixel] = z;
                            let normal = normalize([
                                wa_ * na[0] + wb_ * nb[0] + wc_ * nc[0],
                                wa_ * na[1] + wb_ * nb[1] + wc_ * nc[1],
                                wa_ * na[2] + wb_ * nb[2] + wc_ * nc[2],
                            ]);
                            let shaded = self.lit(albedo, normal);
                            if kind == Kind::Glass {
                                self.blend(pixel, shaded, GLASS_OPACITY);
                            } else {
                                self.color[pixel] = shaded;
                                self.alpha[pixel] = 1.0;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Fills the water squares of the band: a square's water lies at its surface over everything
    /// below it, the floor showing through where it lies near the surface.
    fn water(&mut self, squares: &[WaterSquare], s: usize) {
        let band_top = self.row0;
        let band_bottom = self.row0 + self.rows;
        for square in squares {
            let y0 = square.j * s;
            let y1 = y0 + s;
            if y1 <= band_top || y0 >= band_bottom {
                continue;
            }
            for y in y0.max(band_top)..y1.min(band_bottom) {
                let row = (y - band_top) * self.width;
                for x in square.i * s..(square.i * s + s).min(self.width) {
                    let pixel = row + x;
                    let below = self.depth[pixel];
                    if below >= square.zw {
                        continue;
                    }
                    if self.alpha[pixel] > 0.0 && below.is_finite() {
                        // the floor shows through, fading out over the material's fade distance
                        let t = ((square.zw - below) / square.fade_distance).clamp(0.0, 1.0);
                        let through = (1.0 - t).powf(square.fade_exponent);
                        self.color[pixel] = mix(square.body, self.color[pixel], through);
                    } else {
                        self.color[pixel] = square.body;
                    }
                    self.alpha[pixel] = 1.0;
                    self.depth[pixel] = square.zw;
                }
            }
        }
    }

    /// Averages the band's samples into output pixels: RGBA8 and the highest depth of each.
    fn resolve(&self, rgba: &mut [u8], depth: &mut [f32], out_width: usize) {
        let out_rows = self.rows / SUPERSAMPLE;
        let samples = (SUPERSAMPLE * SUPERSAMPLE) as f32;
        for y in 0..out_rows {
            for x in 0..out_width {
                let mut sum = [0f32; 3];
                let mut weight = 0.0;
                let mut top = f32::NEG_INFINITY;
                for sy in 0..SUPERSAMPLE {
                    for sx in 0..SUPERSAMPLE {
                        let pixel = (y * SUPERSAMPLE + sy) * self.width + x * SUPERSAMPLE + sx;
                        let a = self.alpha[pixel];
                        if a > 0.0 {
                            sum[0] += self.color[pixel][0] * a;
                            sum[1] += self.color[pixel][1] * a;
                            sum[2] += self.color[pixel][2] * a;
                            weight += a;
                        }
                        top = top.max(self.depth[pixel]);
                    }
                }
                let at = (y * out_width + x) * 4;
                if weight > 0.0 {
                    rgba[at] = to_srgb_byte(sum[0] / weight);
                    rgba[at + 1] = to_srgb_byte(sum[1] / weight);
                    rgba[at + 2] = to_srgb_byte(sum[2] / weight);
                    rgba[at + 3] = (weight / samples * 255.0).round() as u8;
                }
                depth[y * out_width + x] = top;
            }
        }
    }
}

/// Darkens a pixel that lies well below a neighbour: the foot of walls, cliffs and objects.
fn shade_edges(rgba: &mut [u8], depth: &[f32], width: usize, height: usize) {
    for y in 0..height {
        for x in 0..width {
            let own = depth[y * width + x];
            if !own.is_finite() {
                continue;
            }
            let mut drop = 0f32;
            let mut look = |nx: usize, ny: usize| {
                let other = depth[ny * width + nx];
                if other.is_finite() {
                    drop = drop.max(other - own);
                }
            };
            if x > 0 {
                look(x - 1, y);
            }
            if x + 1 < width {
                look(x + 1, y);
            }
            if y > 0 {
                look(x, y - 1);
            }
            if y + 1 < height {
                look(x, y + 1);
            }
            if drop > EDGE_DROP {
                let factor = 1.0 - EDGE_DARKEN * ((drop - EDGE_DROP) / EDGE_RANGE).min(1.0);
                let at = (y * width + x) * 4;
                for channel in 0..3 {
                    rgba[at + channel] = (rgba[at + channel] as f32 * factor).round() as u8;
                }
            }
        }
    }
}

type ShadingKey = (String, String, [u32; 3], [u32; 3]);

fn bits(color: Color) -> [u32; 3] {
    [color[0].to_bits(), color[1].to_bits(), color[2].to_bits()]
}

/// Renders every map layer of the overworld. `progress` hears what is being done.
/// The map images per layer key, in the map's layer order.
pub type LayerImages = Vec<(String, Arc<MapImage>)>;

/// Whether an entity is part of the full game. A Sign carries the demo phase it is shown in; one placed
/// for a demo phase (the plaques that closed the demo's areas) never appears in the full game.
fn in_full_game(entity: &Entity) -> bool {
    entity.type_name != "Sign" || get_str(&entity.fields, "demo_phase", "FULL_GAME") == "FULL_GAME"
}

/// Whether an entity is a model the map draws: its mesh name and output layer.
fn placeable(entity: &Entity, scenery: &Scenery, layer_count: usize) -> Option<(String, usize)> {
    let fields = &entity.fields;
    if entity.type_name == "Ocean_Map" || SKIPPED_TYPES.contains(&entity.type_name.as_str()) {
        return None;
    }
    let mesh_name = get_str(fields, "base.mesh", "");
    if mesh_name.is_empty() || mesh_name.starts_with("editorUI") {
        return None;
    }
    if has_flag(fields, "base.entity_flags", "INVISIBLE") || has_flag(fields, "base.entity_flags", "INVISIBLE_IN_A_TOGGLABLE_WAY") {
        return None;
    }
    if !scenery.exists_at_load(fields) {
        return None;
    }
    if !in_full_game(entity) {
        return None;
    }
    let layer = scenery.output_layer(fields)?;
    (layer < layer_count).then_some((mesh_name, layer))
}

/// Draws the map layers from the game's models, `first` (a layer key) before the others, giving
/// each to `on_layer` as it is done; the result holds them all in the map's layer order.
pub fn render_map(
    game_dir: &Path,
    pkg: &Package,
    map: &ProgressMap,
    first: Option<&str>,
    progress: &mut dyn FnMut(&str),
    fraction: &mut dyn FnMut(f32),
    on_layer: &mut dyn FnMut(&str, Arc<MapImage>),
) -> Result<LayerImages, String> {
    progress("Opening the overworld for the map");
    let scenery = Scenery::new(pkg).map_err(|e| e.to_string())?;
    let entities = pkg.level("overworld", None).map_err(|e| e.to_string())?;
    progress("Reading the overworld's paint and materials");
    let paint = PaintData::read(game_dir, "overworld")?;
    let mut materials = Materials::open(game_dir)?;
    let mut textures = TextureSet::new(game_dir);
    let mut meshes: HashMap<String, Option<Arc<Mesh>>> = HashMap::new();
    let mut shadings: HashMap<ShadingKey, Arc<Vec<Option<Arc<Shading>>>>> = HashMap::new();
    let [w, h] = map.size;
    let frame = Frame { corner: [map.corner[0] as f32, map.corner[1] as f32], squares: [w, h], s: (PIXELS_PER_SQUARE * SUPERSAMPLE) as f32 };
    let width_ss = w * PIXELS_PER_SQUARE * SUPERSAMPLE;
    let height_ss = h * PIXELS_PER_SQUARE * SUPERSAMPLE;
    let mut layers: Vec<Vec<Placed>> = map.layers.iter().map(|_| Vec::new()).collect();
    let mut ocean_looks: HashMap<u32, OceanLook> = HashMap::new();
    let mut lightings: Vec<Lighting> = Vec::new();
    let mut failed_meshes = 0;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);

    // the meshes and textures the models need, read ahead on every core
    progress("Reading the models' meshes");
    let mut mesh_names: Vec<String> = Vec::new();
    let mut seen_meshes: HashSet<String> = HashSet::new();
    let mut material_names: HashSet<String> = HashSet::new();
    for entity in entities.iter() {
        if let Some((mesh_name, _)) = placeable(entity, &scenery, layers.len()) {
            if seen_meshes.insert(mesh_name.clone()) {
                mesh_names.push(mesh_name);
            }
            material_names.extend(material_overrides(&entity.fields).into_iter().filter(|name| !name.is_empty()));
        }
    }
    {
        let chunk = mesh_names.len().div_ceil(threads).max(1);
        let loaded: Vec<(String, Option<Arc<Mesh>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = mesh_names
                .chunks(chunk)
                .map(|names| scope.spawn(move || names.iter().map(|name| (name.clone(), mesh::read_mesh(game_dir, name).ok().map(Arc::new))).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|handle| handle.join().unwrap_or_default()).collect()
        });
        for (name, mesh) in loaded {
            if let Some(mesh) = &mesh {
                material_names.extend(mesh.materials.iter().cloned());
            } else {
                failed_meshes += 1;
            }
            meshes.insert(name, mesh);
        }
    }
    progress("Reading the models' textures");
    let mut texture_names: HashSet<String> = HashSet::new();
    for name in &material_names {
        texture_names.extend(materials.texture_names(name));
    }
    let texture_names: Vec<String> = texture_names.into_iter().collect();
    textures.preload(&texture_names, threads);

    for (n, entity) in entities.iter().enumerate() {
        if n % 25_000 == 0 {
            progress(&format!("Placing the overworld's models ({n} of {})", entities.len()));
            fraction(PLACING_SHARE * n as f32 / entities.len().max(1) as f32);
        }
        let fields = &entity.fields;
        if entity.type_name == "Ocean_Map" {
            let mut look = material_overrides(fields).first().filter(|name| !name.is_empty()).map(|name| OceanLook::from_keys(&materials.get(name))).unwrap_or(DEFAULT_OCEAN);
            if fields.contains_key("deep_color.x") {
                look.depth = tint_field(fields, "deep_color");
            }
            ocean_looks.insert(entity.pid, look);
            continue;
        }
        let Some((mesh_name, layer)) = placeable(entity, &scenery, layers.len()) else { continue };
        let mesh = match meshes.get(&mesh_name) {
            Some(mesh) => mesh.clone(),
            None => {
                let loaded = match mesh::read_mesh(game_dir, &mesh_name) {
                    Ok(mesh) => Some(Arc::new(mesh)),
                    Err(_) => {
                        failed_meshes += 1;
                        None
                    }
                };
                meshes.insert(mesh_name.clone(), loaded.clone());
                loaded
            }
        };
        let Some(mesh) = mesh else { continue };
        if mesh.skinned {
            continue;
        }
        let q = orientation(fields);
        let scale = [get_f64(fields, "base.scale.x", 1.0) as f32, get_f64(fields, "base.scale.y", 1.0) as f32, get_f64(fields, "base.scale.z", 1.0) as f32];
        let pos = [get_f64(fields, "base.position.x", 0.0) as f32, get_f64(fields, "base.position.y", 0.0) as f32, get_f64(fields, "base.position.z", 0.0) as f32];
        let mirrored = (scale[0] * scale[1] * scale[2]) < 0.0;
        let tint_a = tint_field(fields, "base.tint_color_a");
        let tint_b = tint_field(fields, "base.tint_color_b");
        let overrides = material_overrides(fields);
        let key: ShadingKey = (mesh_name.clone(), overrides.join("|"), bits(tint_a), bits(tint_b));
        let list_shadings = match shadings.get(&key) {
            Some(found) => found.clone(),
            None => {
                let built: Vec<Option<Arc<Shading>>> = mesh
                    .materials
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        let name = overrides.get(index).filter(|o| !o.is_empty()).unwrap_or(name);
                        materials.shading(name, tint_a, tint_b, &mut textures).map(Arc::new)
                    })
                    .collect();
                let built = Arc::new(built);
                shadings.insert(key, built.clone());
                built
            }
        };
        if list_shadings.iter().all(|s| s.is_none()) {
            continue;
        }
        // the placed bounding box, from the mesh's corners
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for corner in 0..8 {
            let p = [
                mesh.bounds[corner & 1][0] * scale[0],
                mesh.bounds[(corner >> 1) & 1][1] * scale[1],
                mesh.bounds[(corner >> 2) & 1][2] * scale[2],
            ];
            let r = rotate(q, p);
            for axis in 0..3 {
                let value = r[axis] + pos[axis];
                lo[axis] = lo[axis].min(value);
                hi[axis] = hi[axis].max(value);
            }
        }
        if !lo.iter().chain(hi.iter()).all(|v| v.is_finite()) {
            continue;
        }
        let extent = ((hi[0] - lo[0]).max(hi[1] - lo[1])) * frame.s;
        let lod = if extent > LOD_DETAIL_PIXELS {
            0
        } else if extent > LOD_MEDIUM_PIXELS {
            mesh.lods.len() / 2
        } else {
            mesh.lods.len() - 1
        };
        let paint_range = paint.range_for_mesh(entity.pid, &mesh);
        // copies across the map's edges
        let world_w = w as f32;
        let world_h = h as f32;
        let x_offsets: Vec<f32> = [0.0, world_w, -world_w].into_iter().filter(|&dx| dx == 0.0 || frame.screen_x(hi[0] + dx) >= 0.0 && frame.screen_x(lo[0] + dx) < width_ss as f32).collect();
        let y_offsets: Vec<f32> = [0.0, world_h, -world_h].into_iter().filter(|&dy| dy == 0.0 || frame.screen_y(lo[1] + dy) >= 0.0 && frame.screen_y(hi[1] + dy) < height_ss as f32).collect();
        for &dx in &x_offsets {
            for &dy in &y_offsets {
                let x0 = frame.screen_x(lo[0] + dx).floor() as i32;
                let x1 = frame.screen_x(hi[0] + dx).ceil() as i32;
                let y0 = frame.screen_y(hi[1] + dy).floor() as i32;
                let y1 = frame.screen_y(lo[1] + dy).ceil() as i32;
                if x1 < 0 || y1 < 0 || x0 >= width_ss as i32 || y0 >= height_ss as i32 {
                    continue;
                }
                layers[layer].push(Placed {
                    mesh: mesh.clone(),
                    lod,
                    q,
                    scale,
                    pos: [pos[0] + dx, pos[1] + dy, pos[2]],
                    mirrored,
                    shadings: list_shadings.clone(),
                    paint: paint_range.clone(),
                    bbox: [x0, y0, x1, y1],
                });
            }
        }
    }
    progress(&format!("Placed {} models, {} meshes and {} textures loaded", layers.iter().map(Vec::len).sum::<usize>(), meshes.len(), textures.len()));
    if failed_meshes > 0 {
        progress(&format!("{failed_meshes} meshes could not be read"));
    }

    // each layer's light: its Sun and Sky entities (one outside any group before one in a group)
    let mut suns: Vec<Option<(bool, [f32; 3], Color)>> = map.layers.iter().map(|_| None).collect();
    let mut skies: Vec<Option<(bool, Color)>> = map.layers.iter().map(|_| None).collect();
    for entity in &entities {
        let fields = &entity.fields;
        if entity.type_name != "Sun" && entity.type_name != "Sky" {
            continue;
        }
        let Some(layer) = scenery.output_layer(fields) else { continue };
        if layer >= suns.len() {
            continue;
        }
        let grouped = fields.contains_key("base.group_id");
        if entity.type_name == "Sun" {
            if suns[layer].map_or(true, |(was_grouped, ..)| was_grouped && !grouped) {
                let q = orientation(fields);
                let shines = rotate(q, [0.0, 0.0, -1.0]);
                suns[layer] = Some((grouped, normalize([-shines[0], -shines[1], -shines[2]]), normalized(tint_field(fields, "sun_color"))));
            }
        } else if skies[layer].map_or(true, |(was_grouped, _)| was_grouped && !grouped) {
            let band = material_overrides(fields).first().filter(|name| !name.is_empty()).map(|name| materials::rgb_key(&materials.get(name), "band_color", DEFAULT_SKY_BAND)).unwrap_or(DEFAULT_SKY_BAND);
            skies[layer] = Some((grouped, band));
        }
    }
    for index in 0..map.layers.len() {
        let mut lighting = Lighting::default();
        if let Some((_, to_sun, color)) = suns[index] {
            lighting.to_sun = to_sun;
            lighting.sun_color = color;
        }
        if let Some((_, band)) = skies[index] {
            lighting.sky_band = band;
            lighting.sky_color = normalized(band);
        }
        lightings.push(lighting);
    }

    // the water squares per layer
    let mut water: Vec<Vec<WaterSquare>> = map.layers.iter().map(|_| Vec::new()).collect();
    for ocean in &map.oceans {
        if ocean.layer >= water.len() {
            continue;
        }
        let Ok(mask) = base64::engine::general_purpose::STANDARD.decode(&ocean.water) else { continue };
        let look = ocean_looks.get(&ocean.pid).copied().unwrap_or(DEFAULT_OCEAN);
        let body = lightings[ocean.layer].water_body(&look);
        for k in 0..ocean.sx * ocean.sy {
            if mask.get(k >> 3).map_or(false, |byte| byte & (1 << (k & 7)) != 0) {
                let x = ocean.x0 as i64 + (k % ocean.sx) as i64;
                let y = ocean.y0 as i64 + (k / ocean.sx) as i64;
                let i = (x - map.corner[0] as i64).rem_euclid(w as i64) as usize;
                let j = (h as i64 - 1 - (y - map.corner[1] as i64).rem_euclid(h as i64)) as usize;
                water[ocean.layer].push(WaterSquare { i, j, zw: ocean.zw as f32, body, fade_distance: look.fade_distance, fade_exponent: look.fade_exponent });
            }
        }
    }

    let out_w = w * PIXELS_PER_SQUARE;
    let out_h = h * PIXELS_PER_SQUARE;
    let mut images: Vec<Option<(String, Arc<MapImage>)>> = map.layers.iter().map(|_| None).collect();
    let mut order: Vec<usize> = (0..map.layers.len()).collect();
    if let Some(first) = first {
        order.sort_by_key(|&index| map.layers[index].key != first);
    }
    let layer_count = map.layers.len().max(1);
    // the progress text names no layer: which layers the world has is a spoiler
    progress("Drawing the map");
    for (done_layers, index) in order.into_iter().enumerate() {
        let layer = &map.layers[index];
        let layer_base = PLACING_SHARE + (1.0 - PLACING_SHARE) * done_layers as f32 / layer_count as f32;
        let layer_share = (1.0 - PLACING_SHARE) / layer_count as f32;
        let band_count = out_h.div_ceil(BAND_ROWS);
        let bands_done = std::sync::atomic::AtomicUsize::new(0);
        let bands_done = &bands_done;
        let mut rgba = vec![0u8; out_w * out_h * 4];
        let mut depth = vec![f32::NEG_INFINITY; out_w * out_h];
        let mut per_thread: Vec<Vec<(usize, &mut [u8], &mut [f32])>> = (0..threads).map(|_| Vec::new()).collect();
        for (band, (rows, depth_rows)) in rgba.chunks_mut(BAND_ROWS * out_w * 4).zip(depth.chunks_mut(BAND_ROWS * out_w)).enumerate() {
            per_thread[band % threads].push((band, rows, depth_rows));
        }
        let placed = &layers[index];
        let squares = &water[index];
        let lighting = lightings[index];
        let paint = &paint;
        let frame = &frame;
        std::thread::scope(|scope| {
            for bands in per_thread {
                scope.spawn(move || {
                    let mut canvas = Canvas::new(width_ss, BAND_ROWS * SUPERSAMPLE, lighting);
                    for (band, rows, depth_rows) in bands {
                        let row0 = band * BAND_ROWS * SUPERSAMPLE;
                        let out_rows = depth_rows.len() / out_w;
                        canvas.reset(row0, out_rows * SUPERSAMPLE);
                        let band_bottom = (row0 + out_rows * SUPERSAMPLE) as i32;
                        for model in placed {
                            if model.bbox[3] < row0 as i32 || model.bbox[1] >= band_bottom {
                                continue;
                            }
                            let paint_bytes: &[u8] = match &model.paint {
                                Some(range) => paint.bytes(range),
                                None => &model.mesh.colors,
                            };
                            canvas.draw(model, paint_bytes, frame);
                        }
                        canvas.water(squares, PIXELS_PER_SQUARE * SUPERSAMPLE);
                        canvas.resolve(rows, depth_rows, out_w);
                        bands_done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
            // the bands drawn so far, while the threads work
            loop {
                let done = bands_done.load(std::sync::atomic::Ordering::Relaxed);
                fraction(layer_base + layer_share * done as f32 / band_count.max(1) as f32);
                if done >= band_count {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        shade_edges(&mut rgba, &depth, out_w, out_h);
        let image = Arc::new(MapImage { width: out_w, height: out_h, rgba });
        on_layer(&layer.key, image.clone());
        images[index] = Some((layer.key.clone(), image));
    }
    Ok(images.into_iter().flatten().collect())
}

