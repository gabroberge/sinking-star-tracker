//! The game's materials (`data/materials.package`) turned into a colour function per material and
//! entity, for the map and icon renderers, including the `ground_general` world-space tint maps.
//! Lighting, normal maps
//! and reflections are not modelled.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::gamedata::archive::Archive;

use super::texture::{read_texture, Texture, MAX_TEXELS};

pub type Color = [f32; 3];
pub const WHITE: Color = [1.0, 1.0, 1.0];

#[derive(Debug, Clone)]
pub enum MatValue {
    Str(String),
    Num(f64),
    Bool(bool),
    Vec(Vec<f64>),
}

pub type Keys = HashMap<String, MatValue>;

/// The entity a material is drawn on: its tint colours, its runtime (effect) colour, whether its
/// glowing parts are left out, and which accessory parts it shows.
#[derive(Debug, Clone, Copy)]
pub struct ShadingEntity {
    pub tint_a: Color,
    pub tint_b: Color,
    pub effect: Option<Color>,
    pub no_glow: bool,
    pub accessory_mask: Option<u32>,
}

fn parse_value(text: &str) -> MatValue {
    if let Some(inner) = text.strip_prefix('"') {
        return MatValue::Str(inner.trim_end_matches('"').to_string());
    }
    if let Some(inner) = text.strip_prefix('(') {
        return MatValue::Vec(inner.trim_end_matches(')').split_whitespace().filter_map(|n| n.parse().ok()).collect());
    }
    match text {
        "true" => MatValue::Bool(true),
        "false" => MatValue::Bool(false),
        _ => MatValue::Num(text.parse().unwrap_or(0.0)),
    }
}

fn base_name(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".material").unwrap_or(file).to_string()
}

pub fn str_key<'a>(keys: &'a Keys, key: &str) -> Option<&'a str> {
    match keys.get(key) {
        Some(MatValue::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn bool_key(keys: &Keys, key: &str) -> bool {
    matches!(keys.get(key), Some(MatValue::Bool(true)))
}

pub fn num_key(keys: &Keys, key: &str, fallback: f64) -> f64 {
    match keys.get(key) {
        Some(MatValue::Num(n)) => *n,
        _ => fallback,
    }
}

pub fn rgb_key(keys: &Keys, key: &str, fallback: Color) -> Color {
    match keys.get(key) {
        Some(MatValue::Vec(v)) if v.len() >= 3 => [v[0] as f32, v[1] as f32, v[2] as f32],
        _ => fallback,
    }
}

pub fn multiply(a: Color, b: Color) -> Color {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

pub fn mix(a: Color, b: Color, weight: f32) -> Color {
    [a[0] + (b[0] - a[0]) * weight, a[1] + (b[1] - a[1]) * weight, a[2] + (b[2] - a[2]) * weight]
}

/// The largest channel scaled to 1: the hue of a colour whose brightness is an intensity.
pub fn normalized(color: Color) -> Color {
    let largest = color[0].max(color[1]).max(color[2]).max(1e-6);
    [color[0] / largest, color[1] / largest, color[2] / largest]
}

/// Linear light of an sRGB value in 0..255, between the table's entries.
fn srgb_to_linear_f(value: f32) -> f32 {
    let clamped = value.clamp(0.0, 255.0);
    let low = clamped.floor();
    let t = clamped - low;
    let a = srgb_to_linear(low as u8);
    let b = srgb_to_linear((low as u8).saturating_add(1));
    a + (b - a) * t
}

pub fn srgb_to_linear(byte: u8) -> f32 {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0f32; 256];
        for (value, slot) in table.iter_mut().enumerate() {
            let encoded = value as f32 / 255.0;
            *slot = if encoded <= 0.04045 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) };
        }
        table
    })[byte as usize]
}

pub type Tex = Option<Arc<Texture>>;

/// The textures the materials name, decoded once each at map resolution.
pub struct TextureSet {
    game_dir: PathBuf,
    cache: HashMap<String, Tex>,
}

impl TextureSet {
    pub fn new(game_dir: &Path) -> TextureSet {
        TextureSet { game_dir: game_dir.to_path_buf(), cache: HashMap::new() }
    }

    /// The texture, or None for `white`, a missing file and a format that is not decoded.
    pub fn get(&mut self, name: &str) -> Tex {
        if name.is_empty() || name == "white" {
            return None;
        }
        if let Some(cached) = self.cache.get(name) {
            return cached.clone();
        }
        let texture = read_texture(&self.game_dir, name, MAX_TEXELS).map(Arc::new);
        self.cache.insert(name.to_string(), texture.clone());
        texture
    }

    /// Reads textures ahead on several threads, so that `get` finds them.
    pub fn preload(&mut self, names: &[String], threads: usize) {
        let wanted: Vec<&String> = names.iter().filter(|name| !name.is_empty() && *name != "white" && !self.cache.contains_key(*name)).collect();
        if wanted.is_empty() {
            return;
        }
        let game_dir = &self.game_dir;
        let chunk = wanted.len().div_ceil(threads.max(1)).max(1);
        let loaded: Vec<(String, Tex)> = std::thread::scope(|scope| {
            let handles: Vec<_> = wanted
                .chunks(chunk)
                .map(|names| scope.spawn(move || names.iter().map(|name| (name.to_string(), read_texture(game_dir, name, MAX_TEXELS).map(Arc::new))).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|handle| handle.join().unwrap_or_default()).collect()
        });
        self.cache.extend(loaded);
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }
}

fn texel_color(tex: &Tex, u: f32, v: f32) -> Color {
    match tex {
        Some(texture) => {
            let t = texture.texel(u, v);
            [srgb_to_linear(t[0]), srgb_to_linear(t[1]), srgb_to_linear(t[2])]
        }
        None => WHITE,
    }
}

fn mask_at(mask: &Option<(Arc<Texture>, usize)>, u: f32, v: f32) -> f32 {
    match mask {
        Some((texture, channel)) => texture.texel(u, v)[*channel] as f32 / 255.0,
        None => 1.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Solid,
    Glow,
    Glass,
}

/// A `ground_general` world-space tint map: where world (x, y) reads its tint.
#[derive(Debug)]
pub struct TintMap {
    pub a: Tex,
    pub b: Tex,
    pub offset: [f32; 2],
    pub size: f32,
    pub rotation: i32,
    pub align: i32,
}

impl TintMap {
    /// The map's texture coordinates at a world position: the map covers `size` squares from its
    /// offset, u along x and v along y (v = 0 at the offset's y, growing northwards).
    fn uv(&self, world: [f32; 2]) -> (f32, f32) {
        match self.align {
            1 => ((world[0] + 0.5) / 24.0, (world[1] + 0.5) / 24.0),
            2 => ((world[0] + 5.0) / 84.667, (world[1] + 5.0) / 84.667),
            _ => {
                let (mut x, mut y) = (world[0], world[1]);
                for _ in 0..self.rotation.rem_euclid(4) {
                    let turned = (-y, x);
                    x = turned.0;
                    y = turned.1;
                }
                let size = if self.size.abs() < 1e-3 { 1.0 } else { self.size };
                ((x - self.offset[0]) / size, (y - self.offset[1]) / size)
            }
        }
    }

    /// The two maps' colours at a world position, filtered: a map's texel spans a third of a square.
    fn colors(&self, world: [f32; 2]) -> (Color, Color) {
        let (u, v) = self.uv(world);
        let read = |tex: &Tex| -> Color {
            match tex {
                Some(texture) => {
                    let s = texture.sample(u, v);
                    [srgb_to_linear_f(s[0]), srgb_to_linear_f(s[1]), srgb_to_linear_f(s[2])]
                }
                None => WHITE,
            }
        };
        (read(&self.a), read(&self.b))
    }
}

#[derive(Debug)]
pub enum Albedo {
    Blended {
        a: Tex,
        b: Tex,
        tint_a: Color,
        tint_b: Color,
        /// Whether each layer takes the entity's colour.
        ent_a: bool,
        ent_b: bool,
        entity: EntityTint,
        map: Option<TintMap>,
        /// How sharply the layers part: the weight of A is `(mask - paint) * hardness + 0.5`,
        /// clamped, the mask a half without a blend mask texture.
        hardness: f32,
        blend_mask: Option<BlendMask>,
    },
    Textured {
        tex: Tex,
        tint: Color,
        entity: EntityTint,
        /// An opacity texture and channel: texels under a half are cut out (a translucent
        /// material's shape, such as the carved titles of the areas).
        opacity: Option<(Arc<Texture>, usize)>,
    },
    Flat(Color),
}

/// A material's blend mask between its layers A and B: a texture channel read with the mesh's
/// texture coordinates or laid over the world, four squares to a repeat.
#[derive(Clone, Debug)]
pub struct BlendMask {
    pub tex: Arc<Texture>,
    pub channel: usize,
    pub mesh_uvs: bool,
    pub scale: f32,
    pub offset: [f32; 2],
}

impl BlendMask {
    fn at(&self, u: f32, v: f32, world: [f32; 2]) -> f32 {
        let (mu, mv) = if self.mesh_uvs { (u, v) } else { ((world[0] + self.offset[0]) * self.scale / WORLD_MASK_SQUARES, (world[1] + self.offset[1]) * self.scale / WORLD_MASK_SQUARES) };
        self.tex.texel(mu, mv)[self.channel] as f32 / 255.0
    }
}

/// Squares one repeat of a world-laid blend mask covers: its grid channel draws one cell per square.
const WORLD_MASK_SQUARES: f32 = 4.0;

/// How an entity's two colours reach a material: the choice mask picks colour A (1) or B (0) per
/// texel, the apply mask where the colour applies at all; without masks, A applies everywhere.
#[derive(Clone, Debug)]
pub struct EntityTint {
    pub a: Color,
    pub b: Color,
    pub choice: Option<(Arc<Texture>, usize)>,
    pub apply: Option<(Arc<Texture>, usize)>,
}

impl EntityTint {
    fn plain(a: Color, b: Color) -> EntityTint {
        EntityTint { a, b, choice: None, apply: None }
    }

    fn at(&self, u: f32, v: f32) -> Color {
        let chosen = mix(self.b, self.a, mask_at(&self.choice, u, v));
        mix(WHITE, chosen, mask_at(&self.apply, u, v))
    }
}

/// How one triangle list is drawn: a solid colour is the albedo, a glow is emitted light, glass a
/// translucent solid. `cutout` drops the texels whose alpha is under a half.
#[derive(Debug)]
pub struct Shading {
    pub kind: Kind,
    pub albedo: Albedo,
    pub cutout: bool,
}

impl Shading {
    /// The albedo at a texture coordinate, paint weight and world position; None where cut out.
    pub fn color(&self, u: f32, v: f32, paint: f32, world: [f32; 2]) -> Option<Color> {
        match &self.albedo {
            Albedo::Flat(color) => Some(*color),
            Albedo::Textured { tex, tint, entity, opacity } => {
                if let Some((texture, channel)) = opacity {
                    if texture.texel(u, v)[*channel] < 128 {
                        return None;
                    }
                }
                if self.cutout {
                    if let Some(texture) = tex {
                        if texture.texel(u, v)[3] < 128 {
                            return None;
                        }
                    }
                }
                Some(multiply(multiply(texel_color(tex, u, v), *tint), entity.at(u, v)))
            }
            Albedo::Blended { a, b, tint_a, tint_b, ent_a, ent_b, entity, map, hardness, blend_mask } => {
                let tint = entity.at(u, v);
                let mut color_a = multiply(texel_color(a, u, v), *tint_a);
                let mut color_b = multiply(texel_color(b, u, v), *tint_b);
                if *ent_a {
                    color_a = multiply(color_a, tint);
                }
                if *ent_b {
                    color_b = multiply(color_b, tint);
                }
                if let Some(map) = map {
                    let (map_a, map_b) = map.colors(world);
                    color_a = multiply(color_a, map_a);
                    color_b = multiply(color_b, map_b);
                }
                // the vertex paint weighs layer B (unpainted vertices show A), the blend mask
                // parting the layers along its own shapes
                let mask = blend_mask.as_ref().map_or(0.5, |m| m.at(u, v, world));
                let weight_a = ((mask - paint) * hardness + 0.5).clamp(0.0, 1.0);
                Some(mix(color_b, color_a, weight_a))
            }
        }
    }
}

/// Shaders whose triangles the map leaves out: sky, clouds, particles, editor widgets.
fn skipped_shader(shader: &str) -> bool {
    const SKIPPED: &[&str] = &[
        "sky_atmosphere",
        "sky_general",
        "cloud",
        "particles",
        "translucent_shadows_editor",
        "editor_widget",
        "entity_outline",
        "selection",
        "selection_no_depth",
        "fog_marker",
        "godray_quad",
        "marker",
        "decal_island_blendmask",
        "decal_sticker",
        "vertex_paint",
        "editor_light_probe",
        "wind_widget",
        "simulate_particles",
        "simulate_bard_traveling_particles",
        "spawn_particles",
        "particle_splash",
        "gem_aura",
        "entity_flash",
        "druid_transmute",
        "world_merge",
        "inside_matter",
        "level_entry_viewer",
    ];
    SKIPPED.contains(&shader)
}

fn is_water_shader(shader: &str) -> bool {
    matches!(shader, "ocean_D" | "water_flow" | "water_simple" | "water_ripple" | "water_spout")
}

fn is_blended_shader(shader: &str) -> bool {
    matches!(shader, "blended" | "blended2" | "blended2_dissolve" | "blended3" | "freezer" | "ground_general" | "ground_general_dissolve")
}

/// The water of the river and waterfall meshes, where the map draws no Ocean_Map square.
pub const MESH_WATER: Color = [0.10, 0.30, 0.42];

pub struct Materials {
    archive: Archive,
    paths: HashMap<String, String>,
    cache: HashMap<String, Arc<Keys>>,
}

impl Materials {
    pub fn open(game_dir: &Path) -> Result<Materials, String> {
        let archive = Archive::open(&game_dir.join("data").join("materials.package")).map_err(|e| e.to_string())?;
        let mut paths = HashMap::with_capacity(archive.files.len());
        for name in archive.files.keys() {
            paths.entry(base_name(name)).or_insert_with(|| name.clone());
        }
        Ok(Materials { archive, paths, cache: HashMap::new() })
    }

    /// The keys of a material with its parents' keys it does not set; empty for an unknown name.
    pub fn get(&mut self, name: &str) -> Arc<Keys> {
        if let Some(cached) = self.cache.get(name) {
            return cached.clone();
        }
        let mut keys = Keys::new();
        if let Some(path) = self.paths.get(name).cloned() {
            if let Ok(bytes) = self.archive.read(&path) {
                let text = String::from_utf8_lossy(&bytes);
                let mut own = Keys::new();
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    let Some(space) = trimmed.find(' ') else { continue };
                    own.insert(trimmed[..space].to_string(), parse_value(trimmed[space + 1..].trim()));
                }
                if let Some(parent) = str_key(&own, "parent").map(base_name) {
                    if parent != name {
                        keys = (*self.get(&parent)).clone();
                    }
                }
                keys.extend(own);
            }
        }
        let keys = Arc::new(keys);
        self.cache.insert(name.to_string(), keys.clone());
        keys
    }

    /// The textures `shading` may read for a material, to load ahead.
    pub fn texture_names(&mut self, material: &str) -> Vec<String> {
        let keys = self.get(material);
        ["color_map", "COLOR_tex", "tint_mask_tex", "DIFFR_A", "DIFFR_B", "tint_map_A", "tint_map_B", "DIFFR_tex"]
            .iter()
            .filter_map(|key| str_key(&keys, key))
            .filter(|name| !name.is_empty() && *name != "white" && *name != "default")
            .map(str::to_string)
            .collect()
    }

    /// How a triangle list of `material` is drawn on an entity with the given tint colours, or None
    /// to leave it out.
    pub fn shading(&mut self, material: &str, tint_a: Color, tint_b: Color, textures: &mut TextureSet) -> Option<Shading> {
        self.shading_for(material, &ShadingEntity { tint_a, tint_b, effect: None, no_glow: false, accessory_mask: None }, textures)
    }

    /// How a triangle list of `material` is drawn on `entity`, or None to leave it out: its glowing
    /// parts take the entity's effect colour, and are left out when it asks for no glow; a part
    /// with an accessory mask shows only when the entity's mask selects it.
    pub fn shading_for(&mut self, material: &str, entity: &ShadingEntity, textures: &mut TextureSet) -> Option<Shading> {
        let keys = self.get(material);
        let shader = str_key(&keys, "shader").unwrap_or("").to_string();
        if skipped_shader(&shader) {
            return None;
        }
        let (tint_a, tint_b) = (entity.tint_a, entity.tint_b);
        let glows = shader == "additive" || shader == "unlit_additive" || shader == "crystal_general";
        if glows && entity.no_glow {
            return None;
        }
        if let Some(mask) = entity.accessory_mask {
            let part_mask = num_key(&keys, "mask", -1.0);
            if part_mask >= 0.0 && (part_mask as u32) & mask == 0 {
                return None;
            }
        }
        if shader == "additive" || shader == "unlit_additive" {
            let hue = entity.effect.map(normalized).unwrap_or_else(|| normalized(rgb_key(&keys, "tint_color", WHITE)));
            return Some(Shading { kind: Kind::Glow, albedo: Albedo::Flat(hue), cutout: false });
        }
        if shader == "crystal_general" {
            let core = entity.effect.map(normalized).unwrap_or_else(|| rgb_key(&keys, "color_core", WHITE));
            return Some(Shading { kind: Kind::Glass, albedo: Albedo::Flat(core), cutout: false });
        }
        if is_water_shader(&shader) {
            return Some(Shading { kind: Kind::Glass, albedo: Albedo::Flat(MESH_WATER), cutout: false });
        }
        if shader == "guy" {
            let palette = textures.get(str_key(&keys, "color_map").unwrap_or("white"));
            let modulate = rgb_key(&keys, "color_modulate", WHITE);
            return Some(Shading { kind: Kind::Solid, albedo: Albedo::Textured { tex: palette, tint: modulate, entity: EntityTint::plain(WHITE, WHITE), opacity: None }, cutout: false });
        }
        if shader == "dragon_iridescent_scales" {
            let tex = textures.get(str_key(&keys, "COLOR_tex").unwrap_or("white"));
            return Some(Shading { kind: Kind::Solid, albedo: Albedo::Textured { tex, tint: WHITE, entity: EntityTint::plain(WHITE, WHITE), opacity: None }, cutout: false });
        }
        if shader == "dragon_iridescent_solid" {
            return Some(Shading { kind: Kind::Solid, albedo: Albedo::Flat(normalized(rgb_key(&keys, "base_color", WHITE))), cutout: false });
        }

        let (mut own_a, mut own_b) = (tint_a, tint_b);
        if bool_key(&keys, "swap_entity_colors") {
            std::mem::swap(&mut own_a, &mut own_b);
        }
        let mat_tint_a = rgb_key(&keys, "tint_color_A", WHITE);
        let mat_tint_b = rgb_key(&keys, "tint_color_B", WHITE);
        let masked = |textures: &mut TextureSet, flag: &str, tex_key: &str, channel_key: &str| -> Option<(Arc<Texture>, usize)> {
            if !bool_key(&keys, flag) {
                return None;
            }
            let channel = (num_key(&keys, channel_key, 0.0) as usize).min(3);
            textures.get(str_key(&keys, tex_key).unwrap_or("white")).map(|t| (t, channel))
        };
        let tint = EntityTint {
            a: own_a,
            b: own_b,
            choice: masked(textures, "use_tint_mask", "tint_mask_tex", "tint_mask_channel"),
            apply: masked(textures, "use_tint_color_mask", "tint_color_mask_tex", "tint_color_mask_channel"),
        };
        // a translucent material with an opacity texture is a shape cut out of it (the carved
        // area titles), drawn solid; one without is glass
        let opacity = if shader == "basic_translucent" {
            str_key(&keys, "OPAC_tex").filter(|name| *name != "white" && !name.is_empty()).map(str::to_string).and_then(|name| {
                let channel = (num_key(&keys, "opacity_channel", 0.0) as usize).min(3);
                textures.get(&name).map(|t| (t, channel))
            })
        } else {
            None
        };
        let kind = if shader == "basic_translucent" && opacity.is_none() { Kind::Glass } else { Kind::Solid };
        let cutout = shader.ends_with("_masked");

        if is_blended_shader(&shader) {
            let a = textures.get(str_key(&keys, "DIFFR_A").unwrap_or("white"));
            let b = textures.get(str_key(&keys, "DIFFR_B").unwrap_or("white"));
            let (ent_a, ent_b, map) = if shader.starts_with("ground_general") {
                let ent_a = bool_key(&keys, "use_tint_colors_A");
                let ent_b = bool_key(&keys, "use_tint_colors_B");
                let map_name = |key: &str| -> Option<String> {
                    let name = str_key(&keys, key)?;
                    (!name.is_empty() && name != "default" && name != "white").then(|| name.to_string())
                };
                let (name_a, name_b) = (map_name("tint_map_A"), map_name("tint_map_B"));
                let map = if name_a.is_some() || name_b.is_some() {
                    Some(TintMap {
                        a: name_a.and_then(|n| textures.get(&n)),
                        b: name_b.and_then(|n| textures.get(&n)),
                        offset: [num_key(&keys, "tint_map_offset_X", 0.0) as f32, num_key(&keys, "tint_map_offset_Y", 0.0) as f32],
                        size: num_key(&keys, "tint_map_size_XY", 1.0) as f32,
                        rotation: num_key(&keys, "tint_map_rotation", 0.0) as i32,
                        align: num_key(&keys, "tint_align_mode", 0.0) as i32,
                    })
                } else {
                    None
                };
                (ent_a, ent_b, map)
            } else {
                (true, true, None)
            };
            let hardness = num_key(&keys, "blend_hardness", 1.0).max(0.01) as f32;
            let blend_mask = str_key(&keys, "MASKS_tex").filter(|name| !name.is_empty() && *name != "white" && *name != "default").and_then(|name| textures.get(name)).map(|tex| BlendMask {
                tex,
                channel: (num_key(&keys, "MASKS_blend_channel", 0.0) as usize).min(3),
                mesh_uvs: bool_key(&keys, "MASKS_use_mesh_uvs"),
                scale: num_key(&keys, "MASKS_scale_XY", 1.0) as f32,
                offset: [num_key(&keys, "MASKS_offset_X", 0.0) as f32, num_key(&keys, "MASKS_offset_Y", 0.0) as f32],
            });
            return Some(Shading { kind, albedo: Albedo::Blended { a, b, tint_a: mat_tint_a, tint_b: mat_tint_b, ent_a, ent_b, entity: tint, map, hardness, blend_mask }, cutout });
        }

        let mut texture_name = str_key(&keys, "DIFFR_tex").unwrap_or("white").to_string();
        // an untextured part coloured relative to the entity's effect colour glows with it
        if let Some(effect) = entity.effect {
            if bool_key(&keys, "relative_to_ec") && texture_name == "white" {
                return Some(Shading { kind: Kind::Glow, albedo: Albedo::Flat(normalized(effect)), cutout: false });
            }
        }
        if let Some(color_map) = str_key(&keys, "color_map") {
            texture_name = color_map.to_string();
        }
        let tex = textures.get(&texture_name);
        Some(Shading { kind, albedo: Albedo::Textured { tex, tint: mat_tint_a, entity: tint, opacity }, cutout })
    }

    pub fn known_shaders(&self) -> HashSet<String> {
        self.cache.values().filter_map(|keys| str_key(keys, "shader").map(str::to_string)).collect()
    }
}
