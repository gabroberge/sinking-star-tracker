//! The interactive map: a torus (the overworld wraps on both axes) panned and zoomed by hand, one map layer at a time,
//! with the terrain, the fog, the Reachable overlay, the marks and the lines of the open panel drawn on it.

pub mod geometry;
pub mod textures;

use std::collections::HashMap;

use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2};
use sinking_star_tracker_core::data::Position;
use sinking_star_tracker_core::model::layers::layer_name;
use sinking_star_tracker_core::render::MapImage;
use std::sync::Arc;

use self::geometry::{wrap_delta, MapBox, MapGeometry, View};
use crate::context::ViewContext;
use crate::doc::{LinkEnd, LinkKind, Selection};
use crate::icons::{draw_icon, Icon};
use crate::markers::{marker_shown, Accent, MapLabel, MapOverlay, MapTower, MarkerStyle};
use crate::state::{Action, MapKeep, PanelKey, Prefs};
use crate::theme;

pub const ZOOM_STEP: f64 = 1.5;
const MIN_BOX: f64 = 24.0;
const MIN_CHAIN_BOX: f64 = 8.0;
const FRAME_MARGIN: f32 = 28.0;
/// The squares one mark unit spans at the closest zooms.
const MARK_SCALE: f64 = 0.09;
/// A mark never shrinks under this many pixels per mark unit.
const MARK_MIN_PIXELS: f64 = 0.7;
/// Object images and cage-held icons show only when the map is zoomed in past this many squares per pixel.
const CAGE_LABEL_MAX_SCALE: f64 = 0.05;
const AREA_LABEL_FADE_ZOOM: f64 = 2.5;
const DISC_RADIUS: f64 = 8.0;
const TOWER_RADIUS: f64 = 8.5;
const EASE_SECONDS: f64 = 0.28;

/// The squares one mark unit spans at a zoom.
fn mark_scale(squares_per_pixel: f64) -> f64 {
    MARK_SCALE.max(MARK_MIN_PIXELS * squares_per_pixel)
}

/// Everything the map draws for one frame.
pub struct Scene<'a> {
    pub context: &'a ViewContext,
    pub styles: &'a [MarkerStyle],
    pub overlays: &'a [MapOverlay],
    pub towers: &'a [MapTower],
    pub labels: &'a [MapLabel],
    pub selection: Option<&'a Selection>,
    pub prefs: &'a Prefs,
    pub ocean: &'a HashMap<String, Vec<(f64, f64)>>,
    pub solved_shown: bool,
    pub completionist: bool,
    /// The level whose row is marked in the list.
    pub selected: Option<usize>,
}

/// What a frame of the map asks the app for.
#[derive(Default)]
pub struct MapEvents {
    pub actions: Vec<Action>,
    pub layer_changed: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Level(usize),
    Overlay(usize),
    Tower(usize),
}

struct DrawnMark {
    hit: Hit,
    /// Map position.
    x: f64,
    y: f64,
    /// Radius in mark units.
    radius: f64,
}

/// Where a layer's terrain pixels come from.
enum TileSource {
    /// The layer drawn from the game's models.
    Rendered(Arc<MapImage>),
    /// The schematic terrain, as RGBA bytes.
    Schematic(Vec<u8>),
}

impl TileSource {
    fn rgba(&self) -> &[u8] {
        match self {
            TileSource::Rendered(image) => &image.rgba,
            TileSource::Schematic(bytes) => bytes,
        }
    }
}

/// A layer's terrain image cut into square tiles, each uploaded when it first comes into view.
struct LayerTiles {
    pps: f64,
    tile: usize,
    cols: usize,
    rows: usize,
    width: usize,
    height: usize,
    source: TileSource,
    tiles: Vec<Option<TextureHandle>>,
}

/// The side of a terrain tile in pixels.
const TILE_PIXELS: usize = 1024;

struct Textures {
    terrain: HashMap<String, LayerTiles>,
    reach: Option<(u64, String, bool, Option<TextureHandle>)>,
}

pub struct MapView {
    pub geometry: MapGeometry,
    pub layer: String,
    view: Option<View>,
    pub moved: bool,
    target: Option<(View, View, f64)>,
    textures: Textures,
    /// The map layers drawn from the game's models, as the loader delivers them.
    images: HashMap<String, Arc<MapImage>>,
    marks: Vec<DrawnMark>,
    hover: Option<Hit>,
    pub last_rect: Rect,
    /// Points to frame once the map has a size (a selection made before the first frame).
    pending_frame: Option<Frame>,
}

#[derive(Clone)]
enum Frame {
    Selection(Selection),
    Points(Vec<Position>, bool),
    Home,
}

impl MapView {
    pub fn new(geometry: MapGeometry, layer: String, keep: &MapKeep) -> MapView {
        let mut map = MapView {
            geometry,
            layer,
            view: None,
            moved: keep.moved,
            target: None,
            images: HashMap::new(),
            textures: Textures { terrain: HashMap::new(), reach: None },
            marks: Vec::new(),
            hover: None,
            last_rect: Rect::NOTHING,
            pending_frame: None,
        };
        if let Some((x0, y0, scale)) = keep.view {
            map.view = Some(View { x0, y0, scale });
        }
        map
    }

    /// Takes another campaign's kept view: its layer and, when moved by hand, its view; else the map goes home.
    pub fn restore(&mut self, keep: &MapKeep, default_layer: &str) {
        let layer = keep.layer.clone().unwrap_or_else(|| default_layer.to_string());
        self.set_layer(&layer);
        self.moved = keep.moved;
        self.target = None;
        match keep.view {
            Some((x0, y0, scale)) if keep.moved => self.view = Some(View { x0, y0, scale }),
            _ => {
                self.view = None;
                self.moved = false;
            }
        }
    }

    pub fn keep(&self) -> MapKeep {
        MapKeep { layer: Some(self.layer.clone()), view: self.view.map(|v| (v.x0, v.y0, v.scale)), moved: self.moved }
    }

    pub fn set_layer(&mut self, layer: &str) {
        if self.layer != layer {
            self.layer = layer.to_string();
            self.textures.reach = None;
            // one layer's tiles at a time on the GPU
            self.textures.terrain.retain(|key, _| key == layer);
        }
    }

    /// Drops the kept view; the next frame goes home.
    pub fn go_home(&mut self) {
        self.moved = false;
        self.pending_frame = Some(Frame::Home);
    }

    pub fn frame_selection(&mut self, selection: &Selection) {
        self.pending_frame = Some(Frame::Selection(selection.clone()));
    }

    /// Frames points on their layer: pans when they fit at this zoom, zooms otherwise.
    pub fn fit_points(&mut self, points: Vec<Position>) {
        self.pending_frame = Some(Frame::Points(points, false));
    }

    /// Centres on a point, zooming in to a close view.
    pub fn frame_at(&mut self, layer: &str, x: f64, y: f64) {
        self.set_layer(layer);
        self.pending_frame = Some(Frame::Points(vec![[x, y, 0.0]], true));
    }

    fn ease_to(&mut self, to: View, now: f64) {
        match self.view {
            Some(from) if from != to => self.target = Some((from, to, now)),
            _ => self.view = Some(to),
        }
    }

    fn closest_scale(&self, rect: Rect, screen: [f64; 2]) -> f64 {
        (screen[0] / rect.width().max(1.0) as f64).max(screen[1] / rect.height().max(1.0) as f64)
    }

    fn cap_box(&self, context: &ViewContext) -> Option<MapBox> {
        let camera = context.game.prog.map.main_box.as_ref()?.get(&self.layer)?;
        let (mx, my) = self.geometry.raw_xy(camera.c[0], camera.c[1]);
        Some(MapBox { x: mx - camera.e[0], y: my - camera.e[1], w: 2.0 * camera.e[0], h: 2.0 * camera.e[1] })
    }

    fn farthest_scale(&self, rect: Rect, context: &ViewContext) -> f64 {
        match self.cap_box(context) {
            Some(cap) => (cap.w / rect.width().max(1.0) as f64).max(cap.h / rect.height().max(1.0) as f64),
            None => (self.geometry.size[0] / rect.width().max(1.0) as f64).max(self.geometry.size[1] / rect.height().max(1.0) as f64),
        }
    }

    /// Keeps a view inside the zoom limits and its centre inside the first copy; at the farthest zoom it centres on
    /// the cap box.
    fn clamp(&self, mut view: View, rect: Rect, scene: &Scene) -> View {
        let closest = self.closest_scale(rect, scene.context.game.prog.fog.grid.screen);
        let farthest = self.farthest_scale(rect, scene.context).max(closest);
        if view.scale > farthest {
            view.scale = farthest;
        }
        if view.scale < closest {
            view.scale = closest;
        }
        if view.scale >= farthest * 0.999 {
            if let Some(cap) = self.cap_box(scene.context) {
                let (cx, cy) = cap.centre();
                view = View::centred(rect, cx, cy, view.scale);
            }
        }
        let [w, h] = self.geometry.size;
        let cx = view.x0 + view.width(rect) / 2.0;
        let cy = view.y0 + view.height(rect) / 2.0;
        view.x0 -= (cx / w).floor() * w;
        view.y0 -= (cy / h).floor() * h;
        view
    }

    /// The home view: the fog's cleared screens and the shown marks, else the cap box.
    fn home_view(&self, rect: Rect, scene: &Scene) -> View {
        let context = scene.context;
        let mut rects: Vec<MapBox> = Vec::new();
        if context.model.hide && !context.model.fog.none {
            for r in context.model.fog.open(&self.layer) {
                rects.push(self.geometry.world_rect(r));
            }
            for (i, style) in scene.styles.iter().enumerate() {
                if style.gone || context.layer_of(i) != self.layer {
                    continue;
                }
                let (x, y) = self.geometry.map_xy(context.game.prog.levels[i].p[0], context.game.prog.levels[i].p[1]);
                rects.push(MapBox { x: x - 2.0, y: y - 2.0, w: 4.0, h: 4.0 });
            }
            for tower in scene.towers {
                if context.game.map_layer_of(tower.position[2]) != self.layer {
                    continue;
                }
                let (x, y) = self.geometry.map_xy(tower.position[0], tower.position[1]);
                rects.push(MapBox { x: x - 2.0, y: y - 2.0, w: 4.0, h: 4.0 });
            }
        }
        let b = if rects.is_empty() { self.cap_box(context).unwrap_or(MapBox { x: 0.0, y: 0.0, w: self.geometry.size[0], h: self.geometry.size[1] }) } else { self.geometry.torus_box(&rects).padded(MIN_BOX) };
        self.clamp(View::fitting(rect, b, FRAME_MARGIN), rect, scene)
    }

    fn fits(&self, view: View, rect: Rect, b: MapBox, margin: f32) -> bool {
        let free_w = view.width(rect) - 2.0 * margin as f64 * view.scale;
        let free_h = view.height(rect) - 2.0 * margin as f64 * view.scale;
        b.w <= free_w && b.h <= free_h
    }

    /// The view panned the least that shows the box (its nearest copy), at the same zoom.
    fn revealing(&self, view: View, rect: Rect, b: MapBox, margin: f32) -> View {
        let [w, h] = self.geometry.size;
        let m = margin as f64 * view.scale;
        let vw = view.width(rect);
        let vh = view.height(rect);
        // the copy of the box nearest the view's centre
        let (vcx, vcy) = (view.x0 + vw / 2.0, view.y0 + vh / 2.0);
        let (bcx, bcy) = b.centre();
        let bx = b.x + (vcx - bcx) - wrap_delta(vcx - bcx, w);
        let by = b.y + (vcy - bcy) - wrap_delta(vcy - bcy, h);
        let mut x0 = view.x0;
        let mut y0 = view.y0;
        if b.w + 2.0 * m > vw {
            x0 = bx + b.w / 2.0 - vw / 2.0;
        } else if bx - m < x0 {
            x0 = bx - m;
        } else if bx + b.w + m > x0 + vw {
            x0 = bx + b.w + m - vw;
        }
        if b.h + 2.0 * m > vh {
            y0 = by + b.h / 2.0 - vh / 2.0;
        } else if by - m < y0 {
            y0 = by - m;
        } else if by + b.h + m > y0 + vh {
            y0 = by + b.h + m - vh;
        }
        View { x0, y0, scale: view.scale }
    }

    /// Brings the box into view: pans when it fits at the current zoom, zooms out when it does not.
    fn fitting_view(&self, view: View, rect: Rect, b: MapBox, margin: f32) -> View {
        if self.fits(view, rect, b, margin) {
            return self.revealing(view, rect, b, margin);
        }
        View::fitting(rect, b, margin)
    }

    fn apply_frame(&mut self, frame: Frame, rect: Rect, scene: &Scene, now: f64) {
        let Some(view) = self.view else { return };
        match frame {
            Frame::Home => {
                let home = self.home_view(rect, scene);
                self.ease_to(home, now);
            }
            Frame::Points(points, close) => {
                let pts: Vec<(f64, f64)> = points.iter().filter(|p| close || scene.context.game.map_layer_of(p[2]) == self.layer).map(|p| self.geometry.map_xy(p[0], p[1])).collect();
                if pts.is_empty() {
                    return;
                }
                let b = self.geometry.box_of_points(&pts).padded(MIN_BOX);
                let mut target = self.fitting_view(view, rect, b, FRAME_MARGIN);
                let fitted = View::fitting(rect, b, FRAME_MARGIN);
                // a far-out view zooms in on the points
                if close || view.scale > fitted.scale * 3.0 {
                    target = fitted;
                }
                let target = self.clamp(target, rect, scene);
                self.moved = true;
                self.ease_to(target, now);
            }
            Frame::Selection(selection) => {
                let pts: Vec<(f64, f64)> = selection.points.iter().filter(|p| scene.context.game.map_layer_of(p[2]) == self.layer).map(|p| self.geometry.map_xy(p[0], p[1])).collect();
                if pts.is_empty() {
                    return;
                }
                let zooms_to_box = !selection.links.is_empty() && (selection.exact || view.width(rect) > MIN_BOX * 2.5);
                let mut b = self.geometry.box_of_points(&pts);
                if zooms_to_box {
                    let min = if !selection.steps.is_empty() && !selection.exact { MIN_CHAIN_BOX } else { MIN_BOX };
                    b = b.padded(min);
                }
                let is_level = selection.focus.is_some();
                let target = if is_level && !self.fits(view, rect, b, FRAME_MARGIN) {
                    self.revealing(view, rect, self.geometry.box_of_points(&pts[..1]), FRAME_MARGIN)
                } else if zooms_to_box {
                    self.fitting_view(view, rect, b, FRAME_MARGIN)
                } else {
                    self.revealing(view, rect, b, FRAME_MARGIN)
                };
                let target = self.clamp(target, rect, scene);
                self.moved = true;
                self.ease_to(target, now);
            }
        }
    }

    /// Takes a map layer drawn from the game's models; until one arrives its schematic terrain shows.
    pub fn set_image(&mut self, layer: &str, image: Arc<MapImage>) {
        if self.images.get(layer).map_or(true, |have| !Arc::ptr_eq(have, &image)) {
            self.images.insert(layer.to_string(), image);
            self.textures.terrain.remove(layer);
        }
    }

    /// Makes sure the layer's terrain tiles are set up: from the rendered map layer when there is
    /// one, else from the schematic terrain. False when the layer has neither.
    fn ensure_tiles(&mut self, scene: &Scene) -> bool {
        if self.textures.terrain.contains_key(&self.layer) {
            return true;
        }
        let (source, width, height, pps) = match self.images.get(&self.layer) {
            Some(image) => {
                let (width, height) = (image.width, image.height);
                (TileSource::Rendered(image.clone()), width, height, width as f64 / self.geometry.size[0])
            }
            None => {
                let game = &scene.context.game;
                let Some(layer) = game.prog.map.layers.iter().find(|l| l.key == self.layer) else { return false };
                let Some(terrain) = game.world.layer(&self.layer) else { return false };
                let image = textures::terrain_image(game, layer, terrain);
                (TileSource::Schematic(image.as_raw().to_vec()), image.width(), image.height(), textures::PIXELS_PER_SQUARE as f64)
            }
        };
        let cols = width.div_ceil(TILE_PIXELS);
        let rows = height.div_ceil(TILE_PIXELS);
        self.textures.terrain.insert(self.layer.clone(), LayerTiles { pps, tile: TILE_PIXELS, cols, rows, width, height, source, tiles: vec![None; cols * rows] });
        true
    }

    /// One tile's texture, uploaded on first use, filtered smoothly with mipmaps.
    fn tile_texture(&mut self, ui: &Ui, layer: &str, index: usize) -> Option<TextureHandle> {
        let tiles = self.textures.terrain.get_mut(layer)?;
        if tiles.tiles.get(index)?.is_none() {
            let c = index % tiles.cols;
            let r = index / tiles.cols;
            let x0 = c * tiles.tile;
            let y0 = r * tiles.tile;
            let tw = tiles.tile.min(tiles.width - x0);
            let th = tiles.tile.min(tiles.height - y0);
            let rgba = tiles.source.rgba();
            let mut buffer = Vec::with_capacity(tw * th * 4);
            for y in y0..y0 + th {
                let start = (y * tiles.width + x0) * 4;
                buffer.extend_from_slice(&rgba[start..start + tw * 4]);
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([tw, th], &buffer);
            let options = TextureOptions {
                magnification: egui::TextureFilter::Linear,
                minification: egui::TextureFilter::Linear,
                wrap_mode: egui::TextureWrapMode::ClampToEdge,
                mipmap_mode: Some(egui::TextureFilter::Linear),
            };
            tiles.tiles[index] = Some(ui.ctx().load_texture(format!("terrain-{layer}-{index}"), image, options));
        }
        tiles.tiles[index].clone()
    }

    /// Draws the layer's tiles that fall into the viewport for one copy of the map at (sx, sy).
    fn draw_tiles(&mut self, ui: &Ui, painter: &Painter, rect: Rect, view: View, sx: f64, sy: f64) {
        let Some(tiles) = self.textures.terrain.get(&self.layer) else { return };
        let (pps, tile, cols, rows, width, height) = (tiles.pps, tiles.tile, tiles.cols, tiles.rows, tiles.width, tiles.height);
        let layer = self.layer.clone();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for r in 0..rows {
            for c in 0..cols {
                let x0 = (c * tile) as f64 / pps;
                let y0 = (r * tile) as f64 / pps;
                let x1 = (c * tile + tile).min(width) as f64 / pps;
                let y1 = (r * tile + tile).min(height) as f64 / pps;
                let tile_rect = Rect::from_min_max(view.to_screen(rect, sx + x0, sy + y0), view.to_screen(rect, sx + x1, sy + y1));
                if !tile_rect.intersects(rect) {
                    continue;
                }
                if let Some(texture) = self.tile_texture(ui, &layer, r * cols + c) {
                    painter.image(texture.id(), tile_rect, uv, Color32::WHITE);
                }
            }
        }
    }

    fn reach_texture(&mut self, ui: &Ui, scene: &Scene) -> Option<TextureHandle> {
        let context = scene.context;
        let id = std::sync::Arc::as_ptr(&context.model) as u64;
        let hide = context.model.hide;
        if !matches!(&self.textures.reach, Some((i, l, h, _)) if *i == id && *l == self.layer && *h == hide) {
            let fog = if hide { Some(&context.model.fog) } else { None };
            let image = textures::reach_image(&context.game, &self.layer, &context.model.level_reach, fog);
            let handle = image.map(|image| ui.ctx().load_texture(format!("reach-{}", self.layer), image, TextureOptions::NEAREST));
            self.textures.reach = Some((id, self.layer.clone(), hide, handle));
        }
        self.textures.reach.as_ref().and_then(|(_, _, _, handle)| handle.clone())
    }

    /// Draws the map into the ui's available space and handles its input.
    pub fn show(&mut self, ui: &mut Ui, scene: &Scene) -> MapEvents {
        let mut events = MapEvents::default();
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if rect.width() < 10.0 || rect.height() < 10.0 {
            return events;
        }
        let now = ui.input(|i| i.time);
        let resized = self.last_rect.size() != rect.size();
        self.last_rect = rect;

        // the first frame, or an untouched view after a resize, goes home
        if self.view.is_none() {
            self.view = Some(self.home_view(rect, scene));
            if self.pending_frame.is_none() && self.moved {
                // a kept view: nothing to do
            }
        } else if resized && !self.moved && self.target.is_none() {
            let home = self.home_view(rect, scene);
            self.view = Some(home);
        }
        if let Some(frame) = self.pending_frame.take() {
            self.apply_frame(frame, rect, scene, now);
        }
        // eased moves
        if let Some((from, to, start)) = self.target {
            let t = ((now - start) / EASE_SECONDS).clamp(0.0, 1.0);
            let k = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
            // zoom eases in log space
            let scale = from.scale * (to.scale / from.scale).powf(k);
            let [w, h] = self.geometry.size;
            let dx = wrap_delta(to.x0 + to.width(rect) / 2.0 - from.x0 - from.width(rect) / 2.0, w);
            let dy = wrap_delta(to.y0 + to.height(rect) / 2.0 - from.y0 - from.height(rect) / 2.0, h);
            let cx = from.x0 + from.width(rect) / 2.0 + dx * k;
            let cy = from.y0 + from.height(rect) / 2.0 + dy * k;
            self.view = Some(View::centred(rect, cx, cy, scale));
            if t >= 1.0 {
                self.view = Some(to);
                self.target = None;
            } else {
                ui.ctx().request_repaint();
            }
        }

        self.handle_input(ui, &response, rect, scene);
        let view = self.view.unwrap();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::WATER.gamma_multiply(0.6));
        self.draw_terrain(ui, &painter, rect, view, scene);
        self.draw_marks(&painter, rect, view, scene, now);
        self.draw_controls(ui, rect, scene, &mut events);
        self.handle_hover_and_click(ui, &response, rect, view, scene, &mut events);
        events
    }

    fn handle_input(&mut self, ui: &mut Ui, response: &Response, rect: Rect, scene: &Scene) {
        let Some(mut view) = self.view else { return };
        let mut changed = false;
        if response.dragged() {
            let delta = response.drag_delta();
            if delta != Vec2::ZERO {
                view.x0 -= delta.x as f64 * view.scale;
                view.y0 -= delta.y as f64 * view.scale;
                changed = true;
                self.target = None;
            }
        }
        if response.hovered() {
            let (scroll, zoom_delta, pointer) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            let mut factor = 1.0f64;
            if (zoom_delta - 1.0).abs() > 1e-4 {
                factor /= zoom_delta as f64;
            } else if scroll.y.abs() > 0.0 {
                factor = ZOOM_STEP.powf(-(scroll.y as f64) / 100.0);
            }
            if (factor - 1.0).abs() > 1e-6 {
                let at = pointer.unwrap_or(rect.center());
                let (mx, my) = view.to_map(rect, at);
                let closest = self.closest_scale(rect, scene.context.game.prog.fog.grid.screen);
                let farthest = self.farthest_scale(rect, scene.context).max(closest);
                let scale = (view.scale * factor).clamp(closest, farthest);
                view.x0 = mx - (at.x - rect.min.x) as f64 * scale;
                view.y0 = my - (at.y - rect.min.y) as f64 * scale;
                view.scale = scale;
                changed = true;
                self.target = None;
            }
        }
        if changed {
            self.moved = true;
            self.view = Some(self.clamp(view, rect, scene));
        }
    }

    /// Zooms about the view's centre by a factor (the + and − buttons).
    pub fn zoom(&mut self, factor: f64, rect: Rect, scene: &Scene, now: f64) {
        let Some(view) = self.view else { return };
        let (cx, cy) = (view.x0 + view.width(rect) / 2.0, view.y0 + view.height(rect) / 2.0);
        let closest = self.closest_scale(rect, scene.context.game.prog.fog.grid.screen);
        let farthest = self.farthest_scale(rect, scene.context).max(closest);
        let scale = (view.scale / factor).clamp(closest, farthest);
        let target = self.clamp(View::centred(rect, cx, cy, scale), rect, scene);
        self.moved = true;
        self.ease_to(target, now);
    }

    /// The copies of the map (as shifts in whole map sizes) a view reaches, with `reach` squares of slack.
    fn copies(&self, view: View, rect: Rect, reach: f64) -> Vec<(f64, f64)> {
        let [w, h] = self.geometry.size;
        let left = view.x0 - reach;
        let top = view.y0 - reach;
        let right = view.x0 + view.width(rect) + reach;
        let bottom = view.y0 + view.height(rect) + reach;
        let mut out = Vec::new();
        for ky in ((top / h).floor() as i64)..=((bottom / h).floor() as i64) {
            for kx in ((left / w).floor() as i64)..=((right / w).floor() as i64) {
                out.push((kx as f64 * w, ky as f64 * h));
            }
        }
        out
    }

    fn draw_terrain(&mut self, ui: &Ui, painter: &Painter, rect: Rect, view: View, scene: &Scene) {
        let [w, h] = self.geometry.size;
        let have_tiles = self.ensure_tiles(scene);
        let void = textures::void_color(&self.layer);
        let reach = if scene.prefs.overlay_on("reach") { self.reach_texture(ui, scene) } else { None };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let context = scene.context;
        let fog_on = context.model.hide;
        let fog_rects: Vec<MapBox> = if fog_on { context.model.fog.rects(&self.layer).into_iter().map(|r| self.geometry.world_rect(r)).collect() } else { Vec::new() };
        let water = scene.ocean.get(&self.layer);
        let blur = (7.0 * view.scale).clamp(0.15, 2.2);
        for (sx, sy) in self.copies(view, rect, 0.0) {
            let min = view.to_screen(rect, sx, sy);
            let max = view.to_screen(rect, sx + w, sy + h);
            let copy_rect = Rect::from_min_max(min, max);
            if !copy_rect.intersects(rect) {
                continue;
            }
            painter.rect_filled(copy_rect, 0.0, void);
            if have_tiles {
                self.draw_tiles(ui, painter, rect, view, sx, sy);
            }
            if let Some(squares) = water {
                let water_color = Color32::from_rgb(45, 92, 127);
                for &(x, y) in squares {
                    let (mx, my) = self.geometry.map_xy(x, y);
                    let a = view.to_screen(rect, sx + mx - 0.5, sy + my - 0.5);
                    let b = view.to_screen(rect, sx + mx + 0.5, sy + my + 0.5);
                    painter.rect_filled(Rect::from_min_max(a, b), 0.0, water_color);
                }
            }
            if let Some(reach) = &reach {
                painter.image(reach.id(), copy_rect, uv, Color32::WHITE);
            }
            if fog_on {
                for b in &fog_rects {
                    for part in self.geometry.wrap_rect(*b) {
                        let a = view.to_screen(rect, sx + part.x, sy + part.y);
                        let c = view.to_screen(rect, sx + part.x + part.w, sy + part.y + part.h);
                        let r = Rect::from_min_max(a, c);
                        if !r.intersects(rect) {
                            continue;
                        }
                        painter.rect_filled(r, 0.0, theme::FOG);
                        let soft = (1.4 * blur / view.scale) as f32;
                        if soft > 0.5 {
                            painter.rect_stroke(r, 0.0, Stroke::new(soft, theme::with_alpha(theme::FOG, 0.45)), StrokeKind::Outside);
                        }
                    }
                }
            }
            // the objects of the layer that the fog does not hide, once the map is zoomed in
            if view.scale <= CAGE_LABEL_MAX_SCALE {
                let objects = &context.game.prog.objects;
                for &(ox, oy, oz, icon) in &objects.rows {
                    if context.game.map_layer_of(oz) != self.layer {
                        continue;
                    }
                    if fog_on && context.model.fog.at(&self.layer, ox, oy, oz) {
                        continue;
                    }
                    let (mx, my) = self.geometry.map_xy(ox, oy);
                    let c = view.to_screen(rect, sx + mx, sy + my);
                    if !rect.expand(20.0).contains(c) {
                        continue;
                    }
                    let r = (0.42 / view.scale) as f32;
                    let name = objects.icons.get(icon).map(|s| s.as_str()).unwrap_or("");
                    draw_icon(painter, &Icon::Named(name.to_string()), c, r, 1.0, false);
                }
            }
        }
    }

    fn link_end(&self, scene: &Scene, end: &LinkEnd) -> Option<((f64, f64), f64, f64)> {
        let context = scene.context;
        match end {
            LinkEnd::Level(level) => {
                if scene.styles[*level].gone || context.layer_of(*level) != self.layer {
                    return None;
                }
                let p = &context.game.prog.levels[*level].p;
                let style = &scene.styles[*level];
                let focused = scene.selection.and_then(|s| s.focus) == Some(*level);
                Some((self.geometry.map_xy(p[0], p[1]), level_radius(style, focused), p[2]))
            }
            LinkEnd::At(p) => {
                if context.game.map_layer_of(p[2]) != self.layer {
                    return None;
                }
                Some((self.geometry.map_xy(p[0], p[1]), TOWER_RADIUS + 1.0, p[2]))
            }
        }
    }

    fn draw_marks(&mut self, painter: &Painter, rect: Rect, view: View, scene: &Scene, now: f64) {
        let context = scene.context;
        let game = &context.game;
        let mark = mark_scale(view.scale);
        let px = |units: f64| (units * mark / view.scale) as f32;
        let [w, h] = self.geometry.size;
        self.marks.clear();
        let selection = scene.selection;
        let far = view.scale > CAGE_LABEL_MAX_SCALE;
        let copies = self.copies(view, rect, 40.0 * mark);
        let visible = |c: Pos2, r: f32| rect.expand(r + 4.0).contains(c);

        // the lines of the selection, under the marks
        if let Some(selection) = selection {
            for link in &selection.links {
                let (Some((from, from_r, _)), Some((to, to_r, _))) = (self.link_end(scene, &link.from), self.link_end(scene, &link.to)) else { continue };
                let dx = wrap_delta(to.0 - from.0, w);
                let dy = wrap_delta(to.1 - from.1, h);
                let length = (dx * dx + dy * dy).sqrt();
                if length < 1e-6 {
                    continue;
                }
                let (ux, uy) = (dx / length, dy / length);
                let a = (from.0 + ux * from_r * mark, from.1 + uy * from_r * mark);
                let b = (from.0 + dx - ux * to_r * mark, from.1 + dy - uy * to_r * mark);
                let (color, dash): (Color32, Option<(f32, f32)>) = match link.kind {
                    LinkKind::Req => (theme::GOLD, None),
                    LinkKind::Met => (theme::with_alpha(theme::GOLD, 0.7), Some((2.0, 6.0))),
                    LinkKind::Unl => (theme::UNLOCK_LINE, Some((8.0, 6.0))),
                };
                for &(sx, sy) in &copies {
                    let pa = view.to_screen(rect, sx + a.0, sy + a.1);
                    let pb = view.to_screen(rect, sx + b.0, sy + b.1);
                    let bounds = Rect::from_two_pos(pa, pb).expand(4.0);
                    if !bounds.intersects(rect) {
                        continue;
                    }
                    painter.line_segment([pa, pb], Stroke::new(6.0, Color32::from_rgba_unmultiplied(5, 10, 14, 204)));
                    match dash {
                        None => painter.line_segment([pa, pb], Stroke::new(2.5, color)),
                        Some((on, off)) => painter.add(Shape::dashed_line(&[pa, pb], Stroke::new(2.5, color), on, off)),
                    };
                }
            }
        }

        // the overlays on this layer the toggles and the goal keep
        let mut overlay_order: Vec<usize> = Vec::new();
        for (i, overlay) in scene.overlays.iter().enumerate() {
            if overlay.layer.as_deref() != Some(self.layer.as_str()) {
                continue;
            }
            let switch = overlay.find_kind.unwrap_or(overlay.kind);
            let chosen = selection.is_some_and(|s| s.overlays.contains(&overlay.id));
            if !chosen {
                if !scene.prefs.overlay_on(switch) {
                    continue;
                }
                if !marker_shown(overlay, scene.solved_shown, scene.completionist) {
                    continue;
                }
            }
            // a Freezer on a level's cell is drawn with the level
            if let Some(level) = overlay.merge {
                let style = &scene.styles[level];
                if !style.gone && !style.hidden && !chosen {
                    continue;
                }
            }
            overlay_order.push(i);
        }
        for &i in &overlay_order {
            let overlay = &scene.overlays[i];
            let chosen = selection.is_some_and(|s| s.overlays.contains(&overlay.id));
            let (mx, my) = self.geometry.map_xy(overlay.x(), overlay.y());
            let radius = DISC_RADIUS;
            let rim = if chosen {
                Color32::WHITE
            } else if overlay.done {
                theme::RIM_DONE
            } else {
                match overlay.accent {
                    Accent::Ready => theme::RIM_READY,
                    Accent::Gold => theme::GOLD,
                    Accent::None => rim_of(overlay.kind),
                }
            };
            let dim = overlay.done || (overlay.dim_until_done && !overlay.done);
            let alpha = if dim { 0.55 } else { 1.0 };
            self.marks.push(DrawnMark { hit: Hit::Overlay(i), x: mx, y: my, radius });
            for &(sx, sy) in &copies {
                let c = view.to_screen(rect, sx + mx, sy + my);
                let r = px(radius);
                if !visible(c, r) {
                    continue;
                }
                // an open cage gives way to what it held while zoomed in
                if !far && overlay.done && overlay.holds.is_some() && !chosen {
                    if let Some(holds) = &overlay.holds {
                        draw_icon(painter, &Icon::Named(holds.clone()), c, px(DISC_RADIUS * 0.7), 0.95, false);
                    }
                    continue;
                }
                painter.circle(c, r, theme::DISC, Stroke::new(if chosen { 2.0 } else { 1.2 }, rim));
                draw_icon(painter, &overlay.icon, c, r * 0.78, alpha, overlay.done);
                if !far {
                    if let Some(holds) = &overlay.holds {
                        draw_icon(painter, &Icon::Named(holds.clone()), pos2(c.x + r * 0.6, c.y + r * 0.6), r * 0.42, 1.0, false);
                    }
                }
            }
        }

        // towers: a diamond, or the pad disc with the gold room icon when the tower sits on a pad
        for (i, tower) in scene.towers.iter().enumerate() {
            if game.map_layer_of(tower.position[2]) != self.layer {
                continue;
            }
            let (mx, my) = self.geometry.map_xy(tower.position[0], tower.position[1]);
            let highlighted = selection.is_some_and(|s| s.tower == Some(tower.tower_index));
            let radius = if highlighted { TOWER_RADIUS * 1.5 } else { TOWER_RADIUS };
            self.marks.push(DrawnMark { hit: Hit::Tower(i), x: mx, y: my, radius });
            for &(sx, sy) in &copies {
                let c = view.to_screen(rect, sx + mx, sy + my);
                let r = px(radius);
                if !visible(c, r) {
                    continue;
                }
                if tower.on_pad {
                    let rim = if highlighted { theme::GOLD } else if tower.pad_found { theme::RIM_GOLD_ROOM } else { theme::RIM_DONE };
                    painter.circle(c, r, theme::DISC, Stroke::new(if highlighted { 3.0 } else { 1.2 }, rim));
                    draw_icon(painter, &Icon::GoldRoom, c, r * 0.75, if tower.pad_found { 1.0 } else { 0.55 }, false);
                } else {
                    let letters = crate::icons::tower_letters(context.model.progress.towers[tower.tower_index].t);
                    let badge = Icon::TowerBadge { letters: letters.clone(), gold: tower.activated };
                    if crate::icons::image_name(&badge).is_some() {
                        if highlighted {
                            painter.circle_filled(c, r * 1.1, theme::with_alpha(theme::GOLD, 0.45));
                        }
                        if crate::icons::draw_icon_image(painter, &badge, c, r * 0.95, 1.0, false) {
                            continue;
                        }
                    }
                    let fill = if tower.activated { theme::GOLD } else { theme::OPEN };
                    let stroke = if highlighted { Stroke::new(3.0, theme::GOLD) } else { Stroke::new(1.5, theme::INK) };
                    let pts = vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)];
                    painter.add(Shape::Path(PathShape { points: pts, closed: true, fill, stroke: PathStroke::from(stroke) }));
                    if !letters.is_empty() && r > 6.0 {
                        painter.text(c, Align2::CENTER_CENTER, letters, FontId::proportional((r * 0.8).max(7.0)), theme::INK);
                    }
                }
            }
        }

        // levels in rank order: solved, locked, playable, on plan, current
        let mut order: Vec<usize> = (0..game.prog.levels.len()).filter(|&i| !scene.styles[i].gone && !scene.styles[i].hidden && context.layer_of(i) == self.layer).collect();
        order.sort_by_key(|&i| scene.styles[i].rank);
        let focus = selection.and_then(|s| s.focus);
        for &i in &order {
            let style = &scene.styles[i];
            let p = &game.prog.levels[i].p;
            let (mx, my) = self.geometry.map_xy(p[0], p[1]);
            let focused = focus == Some(i);
            let in_selection = selection.map_or(true, |s| s.levels.contains(&i));
            let frontier = selection.is_some_and(|s| s.frontier.contains(&i));
            let radius = level_radius(style, focused);
            self.marks.push(DrawnMark { hit: Hit::Level(i), x: mx, y: my, radius });
            let alpha = if in_selection { 1.0 } else { 0.3 };
            let (rim, rim_width) = if focused || frontier {
                (theme::GOLD, 3.5)
            } else if in_selection && selection.is_some() {
                (Color32::WHITE, 2.0)
            } else if let Some((_, doorway, open)) = style.ice {
                (if open { theme::RIM_DONE } else if doorway { theme::RIM_GATE } else { theme::RIM_CAGE }, 1.6)
            } else {
                (theme::RIM_LEVEL, 1.2)
            };
            for &(sx, sy) in &copies {
                let c = view.to_screen(rect, sx + mx, sy + my);
                let r = px(radius);
                if !visible(c, r + 10.0) {
                    continue;
                }
                if focused {
                    painter.circle_filled(c, r + 3.0, theme::with_alpha(theme::GOLD, 0.35));
                }
                painter.circle(c, r, theme::with_alpha(theme::DISC, alpha), Stroke::new(rim_width, theme::with_alpha(rim, alpha)));
                let icon_alpha = if style.blocked { 0.55 * alpha } else { alpha };
                draw_icon(painter, &style.pad, c, r * 0.72, icon_alpha, false);
                if let Some(role) = style.role {
                    let badge_r = (r * 0.5).max(5.0);
                    let bc = pos2(c.x, c.y + r * 0.95);
                    draw_icon(painter, &Icon::RoleBadge(role), bc, badge_r * 0.8, alpha, false);
                }
                if style.current {
                    let pulse = 0.35 + 0.65 * (0.5 + 0.5 * ((now * std::f64::consts::TAU / 1.6).sin() as f32));
                    painter.circle_stroke(c, r + 4.0, Stroke::new(2.5, theme::with_alpha(Color32::WHITE, pulse)));
                }
                if scene.selected == Some(i) && !focused {
                    painter.circle_stroke(c, r + 2.0, Stroke::new(1.5, theme::with_alpha(Color32::WHITE, 0.8)));
                }
            }
        }
        if order.iter().any(|&i| scene.styles[i].current) {
            painter.ctx().request_repaint_after(std::time::Duration::from_millis(40));
        }

        // step badges on the selection's steps
        if let Some(selection) = selection {
            let bo = px(7.0);
            for step in &selection.steps {
                let Some(((mx, my), radius, _)) = self.link_end(scene, &step.at) else { continue };
                for &(sx, sy) in &copies {
                    let c = view.to_screen(rect, sx + mx, sy + my);
                    if !visible(c, 30.0) {
                        continue;
                    }
                    let at = pos2(c.x + bo + px(radius) * 0.5, c.y - bo - px(radius) * 0.5);
                    painter.circle(at, 10.0, theme::GOLD, Stroke::new(2.5, theme::INK));
                    painter.text(at, Align2::CENTER_CENTER, &step.label, FontId::proportional(14.0), theme::INK);
                }
            }
        }

        // the hero
        if let Some(hero) = context.model.hero {
            if game.map_layer_of(hero[2]) == self.layer && context.model.on_overworld {
                let (mx, my) = self.geometry.map_xy(hero[0], hero[1]);
                for &(sx, sy) in &copies {
                    let c = view.to_screen(rect, sx + mx, sy + my);
                    let r = px(DISC_RADIUS);
                    if visible(c, r) {
                        painter.circle_filled(c, r * 0.9, Color32::from_rgba_unmultiplied(5, 10, 14, 120));
                        draw_icon(painter, &Icon::Hero, c, r * 0.8, 1.0, false);
                    }
                }
            }
        }

        // area labels: constant screen size, culled by overlap in label order, hidden at the closest zooms
        let closest = self.closest_scale(rect, game.prog.fog.grid.screen);
        if view.scale >= closest * AREA_LABEL_FADE_ZOOM {
            let grow = (0.09 / view.scale).max(1.0) as f32;
            // bold 15 px, a cream fill over an ink stroke 3.5 px wide
            let font = FontId::new(15.0 * grow, egui::FontFamily::Name(theme::LABEL_FAMILY.into()));
            let fill = Color32::from_rgb(0xff, 0xf3, 0xd0);
            let halo = Color32::from_rgba_unmultiplied(6, 12, 18, 150);
            let mut placed: Vec<Rect> = Vec::new();
            for label in scene.labels {
                if game.map_layer_of(label.position[2]) != self.layer {
                    continue;
                }
                let (mx, my) = self.geometry.map_xy(label.position[0], label.position[1]);
                // laid out without a colour, so each drawing of the galley takes the colour it is given
                let galley = painter.layout_no_wrap(label.text.clone(), font.clone(), Color32::PLACEHOLDER);
                for &(sx, sy) in &copies {
                    let c = view.to_screen(rect, sx + mx, sy + my);
                    if !rect.contains(c) {
                        continue;
                    }
                    let size = galley.size();
                    let r = Rect::from_center_size(pos2(c.x, c.y - 6.0 * grow), size + vec2(6.0, 4.0));
                    if placed.iter().any(|other| other.intersects(r)) {
                        continue;
                    }
                    placed.push(r);
                    let at = r.min + vec2(3.0, 2.0);
                    // the stroke: the text drawn in ink on two rings around its place
                    for (count, radius) in [(12, 1.75 * grow), (6, 0.9 * grow)] {
                        for k in 0..count {
                            let angle = k as f32 * std::f32::consts::TAU / count as f32;
                            painter.galley(at + vec2(angle.cos(), angle.sin()) * radius, galley.clone(), halo);
                        }
                    }
                    painter.galley(at, galley.clone(), fill);
                }
            }
        }
    }

    fn hit_at(&self, view: View, rect: Rect, p: Pos2) -> Option<Hit> {
        let (mx, my) = view.to_map(rect, p);
        let [w, h] = self.geometry.size;
        let mark = mark_scale(view.scale);
        let mut best: Option<(f64, Hit)> = None;
        // later marks are drawn on top: levels after towers after overlays
        for (index, m) in self.marks.iter().enumerate() {
            let dx = wrap_delta(m.x - mx, w);
            let dy = wrap_delta(m.y - my, h);
            let d = (dx * dx + dy * dy).sqrt();
            let reach = (m.radius * mark).max(6.0 * view.scale);
            if d <= reach {
                let score = d - index as f64 * 1e-6;
                if best.map_or(true, |(s, _)| score < s) {
                    best = Some((score, m.hit));
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    fn tip_of(&self, scene: &Scene, hit: Hit) -> String {
        match hit {
            Hit::Level(i) => scene.styles[i].tip.clone(),
            Hit::Overlay(i) => scene.overlays[i].tip.clone(),
            Hit::Tower(i) => scene.towers[i].tip.clone(),
        }
    }

    /// The tooltips of the marks that overlap under the cursor, up to eight.
    fn near_tips(&self, view: View, rect: Rect, p: Pos2, scene: &Scene, first: Hit) -> String {
        let (mx, my) = view.to_map(rect, p);
        let [w, h] = self.geometry.size;
        let reach = DISC_RADIUS * mark_scale(view.scale);
        let mut near: Vec<Hit> = Vec::new();
        for m in &self.marks {
            let dx = wrap_delta(m.x - mx, w);
            let dy = wrap_delta(m.y - my, h);
            if (dx * dx + dy * dy).sqrt() <= reach && m.hit != first {
                near.push(m.hit);
            }
        }
        let mut tips = vec![self.tip_of(scene, first)];
        for hit in near.iter().take(7) {
            tips.push(self.tip_of(scene, *hit));
        }
        let mut text = tips.join("\n———\n");
        if near.len() > 7 {
            text.push_str(&format!("\n———\n{} more", near.len() - 7));
        }
        text
    }

    fn handle_hover_and_click(&mut self, ui: &mut Ui, response: &Response, rect: Rect, view: View, scene: &Scene, events: &mut MapEvents) {
        let pointer = response.hover_pos();
        self.hover = None;
        if let Some(p) = pointer {
            if response.hovered() && !response.dragged() {
                self.hover = self.hit_at(view, rect, p);
            }
        }
        if let Some(hit) = self.hover {
            if let Some(p) = pointer {
                // a ring on the hovered mark
                if let Some(m) = self.marks.iter().find(|m| m.hit == hit) {
                    let mark = mark_scale(view.scale);
                    let [w, h] = self.geometry.size;
                    let (mx, my) = view.to_map(rect, p);
                    let x = mx + wrap_delta(m.x - mx, w);
                    let y = my + wrap_delta(m.y - my, h);
                    let c = view.to_screen(rect, x, y);
                    ui.painter_at(rect).circle_stroke(c, (m.radius * mark / view.scale) as f32 + 2.0, Stroke::new(2.0, Color32::WHITE));
                }
                let text = self.near_tips(view, rect, p, scene, hit);
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("map-tip"), egui::PopupAnchor::Pointer).show(|ui| {
                    ui.set_max_width(320.0);
                    ui.label(egui::RichText::new(text).size(12.5));
                });
                ui.ctx().set_cursor_icon(match hit {
                    Hit::Overlay(i) if scene.overlays[i].panel.is_none() => egui::CursorIcon::Default,
                    _ => egui::CursorIcon::PointingHand,
                });
            }
        }
        if response.clicked() {
            if let Some(hit) = self.hover {
                match hit {
                    Hit::Level(i) => events.actions.push(Action::OpenFresh(PanelKey::Level(i))),
                    Hit::Tower(i) => events.actions.push(Action::OpenFresh(PanelKey::Tower(scene.towers[i].tower_index))),
                    Hit::Overlay(i) => {
                        if let Some(key) = scene.overlays[i].panel {
                            events.actions.push(Action::OpenFresh(key));
                        }
                    }
                }
            } else if scene.selection.is_some() {
                events.actions.push(Action::ClosePanel);
            }
        }
    }

    fn draw_controls(&mut self, ui: &mut Ui, rect: Rect, scene: &Scene, events: &mut MapEvents) {
        let context = scene.context;
        let known: Option<Vec<String>> = if context.model.hide { Some(context.model.known.clone().unwrap_or_else(|| vec!["ground".to_string()])) } else { None };
        let layers: Vec<String> = ["ground", "sky", "underworld"].iter().map(|s| s.to_string()).filter(|k| context.game.prog.map.layers.iter().any(|l| &l.key == k)).collect();
        let now = ui.input(|i| i.time);
        let mut zoom_by: Option<f64> = None;
        let mut new_layer: Option<String> = None;
        let mut toggle_reach = false;
        egui::Area::new(ui.scope_id().with("map-controls")).fixed_pos(rect.min + vec2(10.0, 10.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(theme::with_alpha(theme::PANEL, 0.88)).corner_radius(8.0).inner_margin(6.0).stroke(Stroke::new(1.0, theme::LINE)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // under No spoilers a layer the fog has not reached is not listed at all: its name alone
                    // would tell that it exists
                    for key in layers.iter().filter(|key| known.as_ref().map_or(true, |k| k.contains(*key))) {
                        let on = *key == self.layer;
                        if ui.selectable_label(on, layer_name(key)).clicked() && !on {
                            new_layer = Some(key.clone());
                        }
                    }
                    ui.separator();
                    let reach_on = scene.prefs.overlay_on("reach");
                    if ui.selectable_label(reach_on, "Reachable").on_hover_text("Squares nearest to the levels you can reach").clicked() {
                        toggle_reach = true;
                    }
                    ui.separator();
                    if ui.button("−").on_hover_text("Zoom out").clicked() {
                        zoom_by = Some(1.0 / ZOOM_STEP);
                    }
                    if ui.button("+").on_hover_text("Zoom in").clicked() {
                        zoom_by = Some(ZOOM_STEP);
                    }
                    if crate::widgets::glyph_button(ui, crate::widgets::Glyph::Home).on_hover_text("Reset the view (Esc)").clicked() {
                        self.go_home();
                    }
                });
            });
        });
        if let Some(factor) = zoom_by {
            self.zoom(factor, rect, scene, now);
        }
        if let Some(layer) = new_layer {
            self.set_layer(&layer);
            events.layer_changed = true;
            events.actions.push(Action::SetLayer(layer));
        }
        if toggle_reach {
            events.actions.push(Action::ToggleOverlay("reach".to_string()));
        }
    }
}

fn level_radius(style: &MarkerStyle, focused: bool) -> f64 {
    if focused {
        11.0
    } else if style.big {
        10.0
    } else {
        DISC_RADIUS
    }
}

fn rim_of(kind: &str) -> Color32 {
    match kind {
        "pods" => theme::RIM_CAGE,
        "doorways" => theme::RIM_GATE,
        "signs" => theme::RIM_SIGN,
        "tps" => theme::RIM_TELEPORTER,
        "towerPads" => theme::RIM_TOWER_PAD,
        "minorPads" => theme::RIM_WARP_PAD,
        "gold" => theme::RIM_GOLD_ROOM,
        "logs" => theme::RIM_LOG,
        "maps" => theme::RIM_SCROLL,
        "treasures" => theme::RIM_PLINTH,
        "pins" => theme::RIM_PIN,
        _ => theme::RIM_SIGN,
    }
}
