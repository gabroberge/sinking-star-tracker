//! Sinking Star Tracker: a spoiler-free progress viewer for Order of the Sinking Star. The game data is
//! read from the local installation, the saves from the save folder (never written), and the map, the lists and the
//! panels are drawn with egui.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chips;
mod context;
mod doc;
mod icons;
mod list;
mod map;
mod markers;
mod panels;
mod script;
mod sidebar;
mod state;
mod theme;
mod widgets;
mod workers;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use sinking_star_tracker_core::data::Position;
use sinking_star_tracker_core::model::goals::GoalKind;
use sinking_star_tracker_core::render::MapImage;
use sinking_star_tracker_core::model::{compute_progress, CampaignProgress, CampaignSaves, Game, ProgressModel};
use sinking_star_tracker_core::save::{demo_history, LatestValues, Status};
use sinking_star_tracker_core::saves::{default_saves_dir, LoadedCampaign};
use sinking_star_tracker_core::schema::Schema;

use crate::context::ViewContext;
use crate::doc::Selection;
use crate::map::geometry::MapGeometry;
use crate::map::{MapView, Scene};
use crate::markers::{area_labels, item_for, marker_style, overlays_of, tower_markers, MapLabel, MapOverlay, MapTower, MarkerStyle};
use crate::panels::{build_panel, PanelOutput};
use crate::sidebar::{CampaignSummary, SideEvent, SideInput};
use crate::state::{Action, CampaignView, PanelKey, Prefs, Show};
use crate::workers::{LoaderMsg, SavesWatcher, WatchMsg};

const DEMO_NAME: &str = "No save loaded";

/// One campaign's saves, progress and view state.
struct Campaign {
    name: String,
    label: String,
    saves: CampaignSaves,
    warnings: Vec<String>,
    saved_at: (i64, i64),
    progress: Arc<CampaignProgress>,
    model: Option<Arc<ProgressModel>>,
    /// The spoiler switch and the count of revealed levels the model was built with.
    model_for: (bool, usize),
    view: CampaignView,
}

impl Campaign {
    fn from_loaded(game: &Game, loaded: &LoadedCampaign) -> Campaign {
        let schema = Schema::embedded();
        let history = loaded.history.clone().map(Arc::new);
        let latest = history.as_deref().map(|h| Arc::new(LatestValues::of(h, schema)));
        let intro_latest = loaded.intro.as_ref().map(|h| Arc::new(LatestValues::of(h, schema)));
        let status = Arc::new(loaded.status.clone());
        let progress = Arc::new(compute_progress(game, &status, history.as_deref(), latest.clone()));
        Campaign {
            name: loaded.folder.name.clone(),
            label: loaded.folder.label().to_string(),
            saves: CampaignSaves { status, history, latest, intro_latest, demo: false },
            warnings: loaded.warnings.clone(),
            saved_at: loaded.saved_at(),
            progress,
            model: None,
            model_for: (true, 0),
            view: CampaignView::default(),
        }
    }

    fn demo(game: &Game) -> Campaign {
        let schema = Schema::embedded();
        let history = Arc::new(demo_history(&game.prog));
        let latest = Arc::new(LatestValues::of(&history, schema));
        let status = Arc::new(Status::demo());
        let progress = Arc::new(compute_progress(game, &status, Some(&history), Some(latest.clone())));
        Campaign {
            name: DEMO_NAME.to_string(),
            label: DEMO_NAME.to_string(),
            saves: CampaignSaves { status, history: Some(history), latest: Some(latest), intro_latest: None, demo: true },
            warnings: Vec::new(),
            saved_at: (i64::MIN, 0),
            progress,
            model: None,
            model_for: (true, 0),
            view: CampaignView::default(),
        }
    }

    fn model(&mut self, game: &Arc<Game>, hide: bool) -> Arc<ProgressModel> {
        let wanted = (hide, self.view.revealed.len());
        if self.model.is_none() || self.model_for != wanted {
            self.model = Some(Arc::new(ProgressModel::new(game.clone(), self.saves.clone(), self.progress.clone(), hide, &self.view.revealed)));
            self.model_for = wanted;
        }
        self.model.clone().unwrap()
    }
}

/// What one frame draws from: rebuilt when anything it depends on changes.
struct Frame {
    context: ViewContext,
    styles: Vec<MarkerStyle>,
    overlays: Vec<MapOverlay>,
    towers: Vec<MapTower>,
    labels: Vec<MapLabel>,
    panel: Option<PanelOutput>,
    ocean: HashMap<String, Vec<(f64, f64)>>,
}

struct App {
    prefs: Prefs,
    game: Option<Arc<Game>>,
    game_dir: Option<PathBuf>,
    loader: Option<Receiver<LoaderMsg>>,
    loading: Option<String>,
    /// How much of the loader's current step is done, when it is measured.
    fraction: Option<f32>,
    /// The game data and the map are in: the application shows; before that, the loading screen.
    ready: bool,
    load_error: Option<String>,
    watcher: Option<SavesWatcher>,
    watch_error: Option<String>,
    campaigns: Vec<Campaign>,
    demo: Option<Campaign>,
    camp: Option<String>,
    picked_by_hand: bool,
    last_change: Option<Instant>,
    map: Option<MapView>,
    /// The map layers drawn from the game's models, as the loader delivers them.
    map_images: HashMap<String, Arc<MapImage>>,
    frame: Option<Frame>,
    dirty: bool,
    /// The mark highlighted on the map without a panel (a Find item with no panel).
    highlight: Option<String>,
    search: String,
    pending: Vec<Action>,
    /// The campaign the map's view was set up for.
    map_for: Option<String>,
    /// The map layers the fog had uncovered for the campaign the map shows: a layer once known stays known, so a
    /// save read while the game writes it cannot throw the map back to the ground.
    known_layers: Option<(String, Vec<String>)>,
    script: Option<script::Script>,
    /// When the application started, for the script mode's timings.
    started: std::time::Instant,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        cc.egui_ctx.set_fonts(theme::fonts());
        cc.egui_ctx.set_visuals(theme::visuals());
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(6.0, 4.0);
            style.interaction.selectable_labels = false;
        });
        let prefs: Prefs = cc.storage.and_then(|s| eframe::get_value(s, "prefs")).unwrap_or_default();
        let mut app = App {
            prefs,
            game: None,
            game_dir: None,
            loader: None,
            loading: None,
            fraction: None,
            ready: false,
            load_error: None,
            watcher: None,
            watch_error: None,
            campaigns: Vec::new(),
            demo: None,
            camp: None,
            picked_by_hand: false,
            last_change: None,
            map: None,
            map_images: HashMap::new(),
            frame: None,
            dirty: true,
            highlight: None,
            search: String::new(),
            pending: Vec::new(),
            map_for: None,
            known_layers: None,
            script: script::Script::from_env(),
            started: std::time::Instant::now(),
        };
        app.start_loading(&cc.egui_ctx);
        app
    }

    fn start_loading(&mut self, ctx: &egui::Context) {
        self.load_error = None;
        match workers::find_game_dir(self.prefs.game_dir.as_deref()) {
            Some(dir) => {
                self.loading = Some(format!("Reading the game data from {}", dir.display()));
                self.game_dir = Some(dir.clone());
                self.loader = Some(workers::start_loader(dir, ctx.clone()));
            }
            None => {
                self.load_error = Some("Game folder not found. Pick the folder Order of the Sinking Star is installed in.".to_string());
            }
        }
    }

    fn saves_dir(&self) -> Option<PathBuf> {
        self.prefs.saves_dir.as_ref().map(PathBuf::from).or_else(default_saves_dir)
    }

    fn start_watching(&mut self, ctx: &egui::Context) {
        self.watcher = None;
        self.watch_error = None;
        self.campaigns.clear();
        self.frame = None;
        self.dirty = true;
        match self.saves_dir() {
            Some(dir) => self.watcher = Some(workers::watch_saves(dir, ctx.clone())),
            None => self.watch_error = Some("No save folder is known for this system; open one by hand.".to_string()),
        }
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.loader {
            let mut done = None;
            let mut map_done = false;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    LoaderMsg::Progress(text) => {
                        if self.script.is_some() {
                            eprintln!("[{:5.1}s] {text}", self.started.elapsed().as_secs_f64());
                        }
                        self.loading = Some(text);
                    }
                    LoaderMsg::Done(data) => done = Some(data),
                    LoaderMsg::MapLayer(layer, image) => {
                        if self.script.is_some() {
                            eprintln!("[{:5.1}s] map layer {layer}", self.started.elapsed().as_secs_f64());
                        }
                        if let Some(map) = &mut self.map {
                            map.set_image(&layer, image.clone());
                        }
                        self.map_images.insert(layer, image);
                    }
                    LoaderMsg::Fraction(fraction) => self.fraction = Some(fraction),
                    LoaderMsg::MapDone => map_done = true,
                    LoaderMsg::Icons(icons) => {
                        if self.script.is_some() {
                            eprintln!("[{:5.1}s] {} icons", self.started.elapsed().as_secs_f64(), icons.len());
                        }
                        crate::icons::install(ctx, icons);
                    }
                    LoaderMsg::Failed(error) => {
                        self.load_error = Some(error);
                        self.loading = None;
                    }
                }
            }
            if let Some(data) = done {
                let game = Arc::new(Game::new(Arc::try_unwrap(data).unwrap_or_else(|data| (*data).clone())));
                self.demo = Some(Campaign::demo(&game));
                self.game = Some(game);
                self.fraction = None;
                self.start_watching(ctx);
            }
            if map_done {
                self.loading = None;
                self.fraction = None;
                self.loader = None;
                self.ready = true;
                if self.script.is_some() {
                    eprintln!("[{:5.1}s] ready", self.started.elapsed().as_secs_f64());
                }
            }
        }
        let Some(game) = self.game.clone() else { return };
        let mut updates: Vec<Vec<Arc<LoadedCampaign>>> = Vec::new();
        let mut errors = Vec::new();
        if let Some(watcher) = &self.watcher {
            while let Ok(msg) = watcher.rx.try_recv() {
                match msg {
                    WatchMsg::Campaigns(list) => updates.push(list),
                    WatchMsg::Error(error) => errors.push(error),
                }
            }
        }
        if let Some(error) = errors.pop() {
            self.watch_error = Some(error);
        }
        if let Some(list) = updates.pop() {
            self.watch_error = None;
            self.last_change = Some(Instant::now());
            let mut next = Vec::new();
            for loaded in list {
                let mut campaign = Campaign::from_loaded(&game, &loaded);
                if let Some(pos) = self.campaigns.iter().position(|c| c.name == campaign.name) {
                    let old = self.campaigns.remove(pos);
                    campaign.view = old.view;
                    // a changed save keeps the viewer's revealed levels and filters; the model is rebuilt
                }
                next.push(campaign);
            }
            self.campaigns = next;
            if !self.picked_by_hand || !self.campaigns.iter().any(|c| Some(&c.name) == self.camp.as_ref()) {
                self.picked_by_hand = false;
                self.camp = self.campaigns.iter().max_by_key(|c| c.saved_at).map(|c| c.name.clone());
            }
            self.frame = None;
            self.dirty = true;
            ctx.request_repaint();
        }
    }

    fn current_mut(&mut self) -> Option<&mut Campaign> {
        if self.campaigns.is_empty() {
            return self.demo.as_mut();
        }
        let camp = self.camp.clone();
        self.campaigns.iter_mut().find(|c| Some(&c.name) == camp.as_ref())
    }

    fn start_layer(model: &ProgressModel) -> String {
        let known = model.known.clone().unwrap_or_else(|| vec!["ground".to_string()]);
        let mut layer = "ground".to_string();
        if let Some(hero) = model.hero {
            layer = model.game.map_layer_of(hero[2]).to_string();
        }
        if model.hide && !known.contains(&layer) {
            layer = known.first().cloned().unwrap_or_else(|| "ground".to_string());
        }
        layer
    }

    /// Rebuilds the frame's context, marks and panel when something changed.
    fn refresh(&mut self) {
        if !self.dirty && self.frame.is_some() {
            return;
        }
        let Some(game) = self.game.clone() else { return };
        let hide = self.prefs.hide_spoilers;
        let full_chain = self.prefs.full_chain;
        let geometry = MapGeometry { corner: game.prog.map.corner, size: [game.prog.map.size[0] as f64, game.prog.map.size[1] as f64] };
        let (model, kept, name) = {
            let Some(campaign) = self.current_mut() else { return };
            (campaign.model(&game, hide), campaign.view.keep.clone(), campaign.name.clone())
        };
        let default_layer = Self::start_layer(&model);
        // another campaign (or the first real one after the demo) gets its own kept view, else a fresh home view
        if self.map_for.as_ref() != Some(&name) {
            if let Some(map) = &mut self.map {
                map.restore(&kept, &default_layer);
            }
            self.map_for = Some(name.clone());
        }
        let map_layer = {
            let map = self.map.get_or_insert_with(|| {
                let mut keep = kept.clone();
                if keep.layer.is_none() {
                    keep.layer = Some(default_layer.clone());
                }
                let mut map = MapView::new(geometry, keep.layer.clone().unwrap(), &keep);
                for (layer, image) in &self.map_images {
                    map.set_image(layer, image.clone());
                }
                map
            });
            // a layer the fog does not know is left for one it does; one it knew stays known
            let mut known = model.known.clone().unwrap_or_else(|| vec!["ground".to_string()]);
            if let Some((for_name, before)) = &self.known_layers {
                if *for_name == name {
                    for layer in before {
                        if !known.contains(layer) {
                            known.push(layer.clone());
                        }
                    }
                }
            }
            if hide && !known.contains(&map.layer) {
                map.set_layer(&default_layer);
            }
            self.known_layers = Some((name.clone(), known));
            Some(map.layer.clone())
        };
        let Some(campaign) = self.current_mut() else { return };
        let mut context = ViewContext::new(model.clone(), campaign.view.filters.clone(), map_layer, campaign.view.selected, full_chain);
        context.apply();
        let styles: Vec<MarkerStyle> = (0..game.prog.levels.len()).map(|i| marker_style(&context, i)).collect();
        let overlays = overlays_of(&context);
        let towers = tower_markers(&context);
        let labels = area_labels(&context);
        let panel = campaign.view.panel.and_then(|key| build_panel(&context, key));
        if panel.is_none() && campaign.view.panel.is_some() {
            campaign.view.panel = None;
            campaign.view.back.clear();
        }
        let ocean = map::textures::ocean_of(&model);
        self.frame = Some(Frame { context, styles, overlays, towers, labels, panel, ocean });
        self.dirty = false;
    }

    fn selection(&self) -> Option<Selection> {
        let frame = self.frame.as_ref()?;
        if let Some(panel) = &frame.panel {
            return Some(panel.selection.clone());
        }
        let id = self.highlight.as_ref()?;
        let mut selection = Selection::default();
        selection.overlays.insert(id.clone());
        if let Some(overlay) = frame.overlays.iter().find(|o| &o.id == id) {
            selection.points.push(overlay.position);
        }
        Some(selection)
    }

    /// Opens a panel: `fresh` drops the Back history, `still` leaves the map where it is.
    fn open_panel(&mut self, key: PanelKey, fresh: bool, still: bool) {
        self.highlight = None;
        let Some(campaign) = self.current_mut() else { return };
        if fresh {
            campaign.view.back.clear();
        } else if let Some(current) = campaign.view.panel {
            if current != key {
                campaign.view.back.push(current);
            }
        }
        campaign.view.panel = Some(key);
        if let PanelKey::Level(level) = key {
            campaign.view.selected = Some(level);
        }
        self.dirty = true;
        self.refresh();
        if self.script.is_some() {
            eprintln!("open {key:?}: panel built = {}", self.frame.as_ref().is_some_and(|f| f.panel.is_some()));
        }
        if still {
            return;
        }
        if let (Some(frame), Some(map)) = (&self.frame, &mut self.map) {
            if let Some(panel) = &frame.panel {
                if let Some(z) = panel.selection.z {
                    let layer = frame.context.game.map_layer_of(z).to_string();
                    let known = frame.context.model.known.clone();
                    let can = !frame.context.model.hide || known.map_or(true, |k| k.contains(&layer));
                    if can && map.layer != layer {
                        map.set_layer(&layer);
                        self.dirty = true;
                    }
                }
                map.frame_selection(&panel.selection);
            }
        }
        if self.dirty {
            self.refresh();
        }
    }

    /// Makes a level's row show in the list: the search, the chips and the Find list give way; a level outside the
    /// goal lists under All.
    fn show_in_list(&mut self, level: usize) {
        let Some(frame) = &self.frame else { return };
        if frame.context.matches(level) && frame.context.filters.find.is_empty() {
            if let Some(campaign) = self.current_mut() {
                campaign.view.selected = Some(level);
            }
            self.dirty = true;
            return;
        }
        let in_goal = frame.context.entries.contains_key(&level);
        let solved = frame.context.state(level) == sinking_star_tracker_core::model::unlocking::LevelState::Solved;
        if let Some(campaign) = self.current_mut() {
            let filters = &mut campaign.view.filters;
            filters.clear_narrowing();
            filters.find.clear();
            if !in_goal {
                filters.show = Show::All;
            } else if solved && filters.show == Show::Todo {
                filters.show = Show::Solved;
            } else if !solved && filters.show == Show::Solved {
                filters.show = Show::Todo;
            }
            campaign.view.selected = Some(level);
        }
        self.search.clear();
        self.dirty = true;
    }

    fn fit_points(&mut self, points: Vec<Position>) {
        if points.is_empty() {
            return;
        }
        let Some(frame) = &self.frame else { return };
        let Some(map) = &mut self.map else { return };
        // the points' layer when they share one the fog knows
        let layer = frame.context.game.map_layer_of(points[0][2]).to_string();
        let known = frame.context.model.known.clone();
        let can = !frame.context.model.hide || known.map_or(true, |k| k.contains(&layer));
        if can && points.iter().all(|p| frame.context.game.map_layer_of(p[2]) == layer) && map.layer != layer {
            map.set_layer(&layer);
            self.dirty = true;
        }
        map.fit_points(points);
    }

    fn area_points(&self, area: usize) -> Vec<Position> {
        let Some(frame) = &self.frame else { return Vec::new() };
        let model = &frame.context.model;
        (0..frame.context.game.prog.levels.len()).filter(|&i| !model.hidden[i] && model.level_area[i] == Some(area)).map(|i| frame.context.game.prog.levels[i].p).collect()
    }

    fn select_goal(&mut self, key: &str) -> Option<usize> {
        let frame = self.frame.as_ref()?;
        let goal = frame.context.model.goal_by_key(key)?.clone();
        let active_top = frame.context.model.goals.goals.iter().any(|g| g.key == goal.key && g.active);
        let campaign = self.current_mut()?;
        let filters = &mut campaign.view.filters;
        filters.goal = if active_top { String::new() } else { goal.key.clone() };
        filters.tower = goal.tower;
        goal.tower
    }

    fn act(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Open(key) => self.open_panel(key, false, false),
            Action::OpenFresh(key) => self.open_panel(key, true, false),
            Action::Back => {
                let previous = self.current_mut().and_then(|c| c.view.back.pop());
                match previous {
                    Some(key) => {
                        if let Some(campaign) = self.current_mut() {
                            campaign.view.panel = None;
                        }
                        self.open_panel(key, false, false);
                    }
                    None => self.act(Action::ClosePanel, ctx),
                }
            }
            Action::ClosePanel => {
                self.highlight = None;
                if let Some(campaign) = self.current_mut() {
                    campaign.view.panel = None;
                    campaign.view.back.clear();
                }
                self.dirty = true;
            }
            Action::GoTo(level) => {
                self.highlight = None;
                if let Some(campaign) = self.current_mut() {
                    campaign.view.panel = None;
                    campaign.view.back.clear();
                }
                self.show_in_list(level);
                let point = self.frame.as_ref().map(|f| f.context.game.prog.levels[level].p);
                if let Some(p) = point {
                    self.fit_points(vec![p]);
                }
            }
            Action::Reveal(level) => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.revealed.insert(level);
                }
                self.dirty = true;
            }
            Action::FitLayer(layer) => {
                let points = self.frame.as_ref().and_then(|f| f.panel.as_ref()).map(|p| p.chain_points.clone()).unwrap_or_default();
                let on_layer: Vec<Position> = {
                    let game = self.frame.as_ref().map(|f| f.context.game.clone());
                    match game {
                        Some(game) => points.into_iter().filter(|p| game.map_layer_of(p[2]) == layer).collect(),
                        None => Vec::new(),
                    }
                };
                if let Some(map) = &mut self.map {
                    map.set_layer(&layer);
                    self.dirty = true;
                    if !on_layer.is_empty() {
                        map.fit_points(on_layer);
                    }
                }
            }
            Action::FitArea(area) => {
                let points = self.area_points(area);
                self.fit_points(points);
            }
            Action::ShowHero => {
                let hero = self.frame.as_ref().and_then(|f| f.context.model.hero);
                if let (Some(hero), Some(frame)) = (hero, &self.frame) {
                    let layer = frame.context.game.map_layer_of(hero[2]).to_string();
                    if let Some(map) = &mut self.map {
                        map.frame_at(&layer, hero[0], hero[1]);
                        self.dirty = true;
                    }
                }
            }
            Action::PickGoal(key) => {
                let tower = self.select_goal(&key);
                self.highlight = None;
                if let Some(campaign) = self.current_mut() {
                    if campaign.view.filters.show == Show::All {
                        campaign.view.filters.show = Show::Todo;
                    }
                    campaign.view.filters.find.clear();
                    campaign.view.panel = None;
                    campaign.view.back.clear();
                }
                self.dirty = true;
                self.refresh();
                if let Some(tower) = tower {
                    let point = self.frame.as_ref().and_then(|f| f.context.model.progress.towers.get(tower).map(|t| t.p));
                    if let Some(p) = point {
                        self.fit_points(vec![p]);
                    }
                }
            }
            Action::PickArea(area) => {
                let completionist = self.frame.as_ref().and_then(|f| f.context.model.goals.goals.iter().find(|g| g.kind == GoalKind::Completionist).map(|g| g.key.clone()));
                let mut picked = false;
                if let Some(campaign) = self.current_mut() {
                    let filters = &mut campaign.view.filters;
                    filters.area = if filters.area == Some(area) { None } else { Some(area) };
                    picked = filters.area.is_some();
                }
                if picked {
                    if let Some(key) = completionist {
                        self.select_goal(&key);
                    }
                }
                self.highlight = None;
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.find.clear();
                    campaign.view.panel = None;
                    campaign.view.back.clear();
                }
                self.dirty = true;
                self.refresh();
                if picked {
                    let points = self.area_points(area);
                    self.fit_points(points);
                }
            }
            Action::SetShow(show) => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.show = show;
                }
                self.dirty = true;
            }
            Action::ClearTower => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.tower = None;
                }
                self.dirty = true;
            }
            Action::ClearArea => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.area = None;
                }
                self.dirty = true;
            }
            Action::ToggleOverlay(kind) => {
                let on = self.prefs.overlay_on(&kind);
                self.prefs.overlays.insert(kind, !on);
                self.dirty = true;
            }
            Action::ToggleFind(kind) => {
                let panel_open = self.current_mut().is_some_and(|c| c.view.panel.is_some());
                let listed = self.current_mut().is_some_and(|c| c.view.filters.find == kind);
                let covered = listed && panel_open;
                self.highlight = None;
                if let Some(campaign) = self.current_mut() {
                    campaign.view.panel = None;
                    campaign.view.back.clear();
                    if !covered {
                        campaign.view.filters.find = if listed { String::new() } else { kind };
                    }
                }
                self.dirty = true;
            }
            Action::FindBack => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.find.clear();
                }
                self.dirty = true;
            }
            Action::ToggleFindDone => {
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.find_done = !campaign.view.filters.find_done;
                }
                self.dirty = true;
            }
            Action::OpenFindItem(id) => {
                let item = self.frame.as_ref().and_then(|f| item_for(&f.context, &f.overlays, &f.towers, &id));
                let Some(item) = item else { return };
                if let (Some(layer), Some(map)) = (&item.layer, &mut self.map) {
                    map.frame_at(layer, item.x, item.y);
                }
                if let Some(campaign) = self.current_mut() {
                    campaign.view.back.clear();
                }
                match item.panel {
                    Some(key) => self.open_panel(key, true, true),
                    None => {
                        if let Some(campaign) = self.current_mut() {
                            campaign.view.panel = None;
                            campaign.view.selected = None;
                        }
                        self.highlight = Some(item.id.clone());
                    }
                }
                self.dirty = true;
            }
            Action::SetLayer(_) => self.dirty = true,
        }
    }

    fn handle_side_event(&mut self, event: SideEvent, ctx: &egui::Context) {
        match event {
            SideEvent::Action(action) => self.pending.push(action),
            SideEvent::PickCampaign(name) => {
                if self.camp.as_ref() != Some(&name) {
                    // the map's view is kept per campaign
                    let keep = self.map.as_ref().map(|m| m.keep());
                    if let (Some(keep), Some(campaign)) = (keep, self.current_mut()) {
                        campaign.view.keep = keep;
                    }
                    self.camp = Some(name);
                    self.picked_by_hand = true;
                    self.highlight = None;
                    self.dirty = true;
                }
            }
            SideEvent::PickFolder => {
                let mut dialog = rfd::FileDialog::new().set_title("Pick the folder the game saves to");
                if let Some(dir) = self.saves_dir() {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.pick_folder() {
                    self.prefs.saves_dir = Some(path.to_string_lossy().to_string());
                    self.picked_by_hand = false;
                    self.camp = None;
                    self.start_watching(ctx);
                }
            }
            SideEvent::Refresh => {
                if let Some(watcher) = &self.watcher {
                    watcher.refresh();
                } else {
                    self.start_watching(ctx);
                }
            }
            SideEvent::PrefsChanged => self.dirty = true,
            SideEvent::ToggleGroup(layer) => {
                let map_layer = self.map.as_ref().map(|m| m.layer.clone());
                if let Some(campaign) = self.current_mut() {
                    let open = match campaign.view.group_choices.get(&layer) {
                        Some(&chosen) => chosen,
                        None => map_layer.as_deref() == Some(layer.as_str()),
                    };
                    campaign.view.group_choices.insert(layer, !open);
                }
            }
        }
    }

    fn run_step(&mut self, step: script::Step, ctx: &egui::Context) {
        use script::Step;
        match step {
            Step::Home => {
                if let Some(map) = &mut self.map {
                    map.go_home();
                }
            }
            Step::Zoom(factor) => {
                let rect = self.map.as_ref().map(|m| m.last_rect);
                let now = ctx.input(|i| i.time);
                if let (Some(frame), Some(map), Some(rect)) = (self.frame.as_ref(), self.map.as_mut(), rect) {
                    let scene = Scene { context: &frame.context, styles: &frame.styles, overlays: &frame.overlays, towers: &frame.towers, labels: &frame.labels, selection: None, prefs: &self.prefs, ocean: &frame.ocean, solved_shown: false, completionist: false, selected: None };
                    map.zoom(factor, rect, &scene, now);
                }
            }
            Step::Layer(key) => {
                if let Some(map) = &mut self.map {
                    map.set_layer(&key);
                }
                self.pending.push(Action::SetLayer(key));
            }
            Step::OpenLevel(n) => self.pending.push(Action::OpenFresh(PanelKey::Level(n))),
            Step::OpenTower(n) => self.pending.push(Action::OpenFresh(PanelKey::Tower(n))),
            Step::OpenGate(n) => self.pending.push(Action::OpenFresh(PanelKey::Gate(n))),
            Step::OpenSign(n) => self.pending.push(Action::OpenFresh(PanelKey::Sign(n))),
            Step::Goal(key) => self.pending.push(Action::PickGoal(key)),
            Step::Area(n) => self.pending.push(Action::PickArea(n)),
            Step::Find(kind) => self.pending.push(Action::ToggleFind(kind)),
            Step::Show(which) => self.pending.push(Action::SetShow(match which.as_str() {
                "all" => Show::All,
                "solved" => Show::Solved,
                _ => Show::Todo,
            })),
            Step::Search(text) => {
                self.search = text.clone();
                if let Some(campaign) = self.current_mut() {
                    campaign.view.filters.q = text.trim().to_lowercase();
                }
                self.dirty = true;
            }
            Step::Escape => {
                let panel_open = self.frame.as_ref().is_some_and(|f| f.panel.is_some()) || self.highlight.is_some();
                if panel_open {
                    self.pending.push(Action::ClosePanel);
                } else if let Some(map) = &mut self.map {
                    map.go_home();
                }
            }
            Step::Reveal(n) => self.pending.push(Action::Reveal(n)),
            Step::Spoilers(on) => {
                self.prefs.hide_spoilers = on;
                self.dirty = true;
            }
            Step::Chain(on) => {
                self.prefs.full_chain = on;
                self.dirty = true;
            }
            Step::Camp(name) => self.handle_side_event(SideEvent::PickCampaign(name), ctx),
            Step::Overlay(kind) => self.pending.push(Action::ToggleOverlay(kind)),
            Step::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// The screen before the application is ready: what the loader is doing and how far it is,
    /// or why it could not start.
    fn loading_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.38);
            ui.label(egui::RichText::new(sinking_star_tracker_core::APP_NAME).size(20.0).color(theme::TEXT));
            ui.add_space(14.0);
            if let Some(error) = &self.load_error {
                ui.label(egui::RichText::new(error).color(theme::WARN));
            } else if let Some(text) = &self.loading {
                ui.label(egui::RichText::new(text).size(12.5).color(theme::MUTED));
                ui.add_space(8.0);
                if let Some(fraction) = self.fraction {
                    widgets::fraction_bar(ui, fraction, 320.0);
                }
            }
            ui.add_space(12.0);
            if self.load_error.is_some() {
                if ui.button("Pick the game folder…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().set_title("Pick the folder Order of the Sinking Star is installed in").pick_folder() {
                        self.prefs.game_dir = Some(path.to_string_lossy().to_string());
                        self.start_loading(ctx);
                    }
                }
            }
        });
    }
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "prefs", &self.prefs);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        self.poll_workers(ctx);
        if !self.ready {
            egui::CentralPanel::default_margins().show(root, |ui| self.loading_screen(ui, ctx));
            if self.loader.is_some() {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            return;
        }
        self.refresh();
        if let Some(step) = self.script.as_mut().and_then(|s| s.poll()) {
            self.run_step(step, ctx);
            self.refresh();
        }
        if self.script.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        // Escape closes the panel, else resets the map
        let wants_escape = ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input();
        if wants_escape {
            let panel_open = self.frame.as_ref().is_some_and(|f| f.panel.is_some()) || self.highlight.is_some();
            if panel_open {
                self.pending.push(Action::ClosePanel);
            } else if let Some(map) = &mut self.map {
                map.go_home();
            }
        }

        let live = self.last_change.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if live {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
        let summaries: Vec<CampaignSummary> = self.campaigns.iter().map(|c| CampaignSummary { name: c.name.clone(), label: c.label.clone() }).collect();
        let saves_dir = self.watcher.as_ref().map(|w| w.dir.clone());
        let mut warnings: Vec<String> = Vec::new();
        if let Some(error) = &self.watch_error {
            warnings.push(error.clone());
        }
        let camp_name = if self.campaigns.is_empty() { None } else { self.camp.clone() };
        let (group_choices, panel_open, filters_q) = match self.current_mut() {
            Some(c) => {
                warnings.extend(c.warnings.iter().cloned());
                (c.view.group_choices.clone(), c.view.panel.is_some(), c.view.filters.q.clone())
            }
            None => (HashMap::new(), false, String::new()),
        };
        let _ = filters_q;
        let map_layer = self.map.as_ref().map(|m| m.layer.clone());
        let mut side_events = Vec::new();
        let mut prefs = self.prefs.clone();
        {
            let frame = self.frame.as_ref();
            let input = SideInput {
                context: frame.map(|f| &f.context),
                campaigns: &summaries,
                camp: camp_name.as_deref(),
                saves_dir: saves_dir.as_deref(),
                live,
                warnings: &warnings,
                map_layer: map_layer.as_deref(),
                group_choices: &group_choices,
            };
            egui::Panel::left("side").resizable(true).default_size(300.0).min_size(240.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(10.0)).show(root, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    side_events = sidebar::sidebar(ui, &input, &mut prefs, panel_open);
                });
            });
        }
        if prefs.hide_spoilers != self.prefs.hide_spoilers || prefs.full_chain != self.prefs.full_chain {
            self.dirty = true;
        }
        self.prefs = prefs;
        for event in side_events {
            self.handle_side_event(event, ctx);
        }

        // the results column: the open panel, or the list
        let mut actions: Vec<Action> = Vec::new();
        let mut search = self.search.clone();
        let mut search_changed = false;
        {
            let frame = self.frame.as_ref();
            egui::Panel::right("results").resizable(true).default_size(360.0).min_size(260.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(10.0)).show(root, |ui| {
                let Some(frame) = frame else {
                    widgets::muted(ui, "Loading…");
                    return;
                };
                let input = list::ListInput { context: &frame.context, overlays: &frame.overlays, towers: &frame.towers };
                let has_previous = self.campaigns.iter().chain(self.demo.iter()).find(|c| Some(&c.name) == self.camp.as_ref() || self.campaigns.is_empty()).is_some_and(|c| !c.view.back.is_empty());
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if let Some(panel) = &frame.panel {
                        if let Some(a) = widgets::panel(ui, &panel.doc, has_previous) {
                            actions.push(a);
                        }
                        return;
                    }
                    if !frame.context.filters.find.is_empty() {
                        list::find_rows(ui, &input, &mut actions);
                        return;
                    }
                    search_changed = list::results_header(ui, &input, &mut search, &mut actions);
                    list::goal_rows(ui, &input, &mut actions);
                });
            });
        }
        if search_changed {
            self.search = search.clone();
            if let Some(campaign) = self.current_mut() {
                campaign.view.filters.q = search.trim().to_lowercase();
            }
            self.dirty = true;
        }

        // the map
        let mut map_events = map::MapEvents::default();
        {
            let selection = self.selection();
            let solved_shown = self.frame.as_ref().is_some_and(|f| f.context.filters.show != Show::Todo);
            let completionist = self.frame.as_ref().is_some_and(|f| f.context.goal.as_ref().is_some_and(|g| g.kind == GoalKind::Completionist));
            let selected = self.frame.as_ref().and_then(|f| f.context.selected);
            if let (Some(frame), Some(map)) = (self.frame.as_ref(), self.map.as_mut()) {
                let scene = Scene {
                    context: &frame.context,
                    styles: &frame.styles,
                    overlays: &frame.overlays,
                    towers: &frame.towers,
                    labels: &frame.labels,
                    selection: selection.as_ref(),
                    prefs: &self.prefs,
                    ocean: &frame.ocean,
                    solved_shown,
                    completionist,
                    selected,
                };
                egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(theme::BG)).show(root, |ui| {
                    map_events = map.show(ui, &scene);
                });
            }
        }
        if map_events.layer_changed {
            self.dirty = true;
        }
        actions.extend(map_events.actions);
        let pending = std::mem::take(&mut self.pending);
        for action in pending.into_iter().chain(actions) {
            self.act(action, ctx);
        }
        // the map's kept view follows the campaign
        if let Some(keep) = self.map.as_ref().map(|m| m.keep()) {
            if let Some(campaign) = self.current_mut() {
                campaign.view.keep = keep;
            }
        }
        if self.dirty {
            ctx.request_repaint();
        }
    }
}

/// The window's icon, decoded from the PNG embedded in the binary.
fn window_icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../../../assets/icon/icon-256.png");
    let mut reader = png::Decoder::new(PNG).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn main() -> eframe::Result<()> {
    sinking_star_tracker_core::cache::adopt_previous_app_data();
    let mut viewport = egui::ViewportBuilder::default().with_title(sinking_star_tracker_core::APP_NAME).with_inner_size([1380.0, 860.0]).with_min_inner_size([900.0, 560.0]).with_app_id(sinking_star_tracker_core::APP_ID);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        multisampling: 4,
        ..Default::default()
    };
    eframe::run_native(sinking_star_tracker_core::APP_ID, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
