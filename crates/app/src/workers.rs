//! The background threads: building (or loading from the cache) the game data, and watching the save folder.
//! Saves are only ever read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sinking_star_tracker_core::saves::{load_campaign, scan_campaigns, CampaignFolder, LoadedCampaign};
use sinking_star_tracker_core::data::ProgressMap;
use sinking_star_tracker_core::data::HeldKind;
use sinking_star_tracker_core::gamedata::package::Package;
use sinking_star_tracker_core::render::{self, MapImage};
use sinking_star_tracker_core::{cache, gamedata, GameData};

pub enum LoaderMsg {
    Progress(String),
    Done(Arc<GameData>),
    /// One map layer drawn from the game's models, after the game data; the shown layer comes first.
    MapLayer(String, Arc<MapImage>),
    /// How much of the current step is done (0..1): the game data's build steps, the map's drawing.
    Fraction(f32),
    /// Every map layer has been sent (or the map could not be drawn).
    MapDone,
    /// The marker icons drawn from the game's models and textures, by name.
    Icons(Vec<(String, MapImage)>),
    Failed(String),
}

/// The map layer to deliver first: the one most saves show.
const FIRST_LAYER: &str = "ground";

/// The map images from the cache, else drawn from the game's models and cached, each layer sent
/// as it is ready.
fn load_map_images(game_dir: &Path, pkg: &Package, map: &ProgressMap, send: &dyn Fn(LoaderMsg)) {
    let mut on_layer = |layer: &str, image: Arc<MapImage>| send(LoaderMsg::MapLayer(layer.to_string(), image));
    let mut progress = |text: &str| send(LoaderMsg::Progress(text.to_string()));
    let mut fraction = |fraction: f32| send(LoaderMsg::Fraction(fraction));
    match render::render_map(game_dir, pkg, map, Some(FIRST_LAYER), &mut progress, &mut fraction, &mut on_layer) {
        Ok(images) => {
            if let Err(error) = cache::store_map_images(game_dir, &images) {
                send(LoaderMsg::Progress(format!("Could not cache the map images: {error}")));
            }
        }
        Err(error) => send(LoaderMsg::Progress(format!("The map could not be drawn from the game's models: {error}"))),
    }
    send(LoaderMsg::MapDone);
}

/// The icons from the cache, else drawn from the game's models and cached.
fn load_icons(game_dir: &Path, pkg: &Package, held: &[HeldKind], send: &dyn Fn(LoaderMsg)) {
    if let Some(icons) = cache::load_icons(game_dir) {
        send(LoaderMsg::Icons(icons));
        return;
    }
    let mut progress = |text: &str| send(LoaderMsg::Progress(format!("Drawing the icons: {text}")));
    match render::icons::render_icons(game_dir, pkg, held, &mut progress) {
        Ok(icons) => {
            if let Err(error) = cache::store_icons(game_dir, &icons) {
                send(LoaderMsg::Progress(format!("Could not cache the icons: {error}")));
            }
            send(LoaderMsg::Icons(icons));
        }
        Err(error) => send(LoaderMsg::Progress(format!("The icons could not be drawn from the game's models: {error}"))),
    }
}

/// The map images from the cache, else the map and the icons drawn from the game's models (the
/// icons on their own thread, the map's layers sent as they are ready), then `MapDone`.
fn load_images(game_dir: &Path, data: &GameData, tx: &Sender<LoaderMsg>, ctx: &egui::Context) {
    let send = |msg: LoaderMsg| {
        let _ = tx.send(msg);
        ctx.request_repaint();
    };
    let map = &data.progress.map;
    let mut on_layer = |layer: &str, image: Arc<MapImage>| send(LoaderMsg::MapLayer(layer.to_string(), image));
    let cached_map = cache::load_map_images(game_dir, Some(FIRST_LAYER), &mut on_layer).is_some();
    let cached_icons = cache::load_icons(game_dir).map(|icons| send(LoaderMsg::Icons(icons))).is_some();
    if cached_map && cached_icons {
        send(LoaderMsg::MapDone);
        return;
    }
    let pkg = match Package::open(&game_dir.join("data").join("levels.package")) {
        Ok(pkg) => Arc::new(pkg),
        Err(error) => {
            send(LoaderMsg::Progress(format!("The map could not be drawn from the game's models: {error}")));
            send(LoaderMsg::MapDone);
            return;
        }
    };
    std::thread::scope(|scope| {
        if !cached_icons {
            let (tx, ctx, pkg, held, game_dir) = (tx.clone(), ctx.clone(), pkg.clone(), data.world.held_kinds.clone(), game_dir.to_path_buf());
            scope.spawn(move || {
                let send = |msg: LoaderMsg| {
                    let _ = tx.send(msg);
                    ctx.request_repaint();
                };
                load_icons(&game_dir, &pkg, &held, &send);
            });
        }
        if !cached_map {
            load_map_images(game_dir, &pkg, map, &send);
        } else {
            send(LoaderMsg::MapDone);
        }
    });
}

/// Builds the game data from the installation on a thread, from the cache when it is still valid.
pub fn start_loader(game_dir: PathBuf, ctx: egui::Context) -> Receiver<LoaderMsg> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("gamedata".into())
        .spawn(move || {
            let send = |msg: LoaderMsg| {
                let _ = tx.send(msg);
                ctx.request_repaint();
            };
            if let Some(data) = cache::load(&game_dir) {
                send(LoaderMsg::Progress("Loaded game data from the cache".to_string()));
                let data = Arc::new(data);
                send(LoaderMsg::Done(data.clone()));
                load_images(&game_dir, &data, &tx, &ctx);
                return;
            }
            let mut steps_done = 0usize;
            let mut progress = |text: &str| {
                send(LoaderMsg::Fraction(steps_done as f32 / gamedata::BUILD_STEPS as f32));
                steps_done += 1;
                send(LoaderMsg::Progress(text.to_string()));
            };
            match gamedata::build(&game_dir, &mut progress) {
                Ok(data) => {
                    if let Err(error) = cache::store(&data) {
                        send(LoaderMsg::Progress(format!("Could not cache the game data: {error}")));
                    }
                    let data = Arc::new(data);
                    send(LoaderMsg::Done(data.clone()));
                    load_images(&game_dir, &data, &tx, &ctx);
                }
                Err(error) => send(LoaderMsg::Failed(error.to_string())),
            }
        })
        .expect("spawn gamedata thread");
    rx
}

pub enum WatchMsg {
    /// Every campaign of the folder, after a change; with the warnings of the files that did not read whole.
    Campaigns(Vec<Arc<LoadedCampaign>>),
    Error(String),
}

pub struct SavesWatcher {
    pub dir: PathBuf,
    pub rx: Receiver<WatchMsg>,
    stop: Arc<AtomicBool>,
    kick: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
}

impl SavesWatcher {
    /// Asks the thread to read every file of the folder again now, changed or not.
    pub fn refresh(&self) {
        self.force.store(true, Ordering::Relaxed);
        self.kick.store(true, Ordering::Relaxed);
    }
}

impl Drop for SavesWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const POLL: Duration = Duration::from_secs(2);

fn same_files(a: &CampaignFolder, b: &CampaignFolder) -> bool {
    a.path == b.path && a.files.len() == b.files.len() && a.files.iter().zip(&b.files).all(|(x, y)| x.name == y.name && x.size == y.size && x.modified == y.modified)
}

/// Watches a save folder: it is read when a file's size or time changes (a file watcher wakes the poll, which also
/// runs every few seconds), and each changed campaign is parsed again, keeping the last good parse on a failure.
pub fn watch_saves(dir: PathBuf, ctx: egui::Context) -> SavesWatcher {
    let (tx, rx): (Sender<WatchMsg>, Receiver<WatchMsg>) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let kick = Arc::new(AtomicBool::new(true));
    let force = Arc::new(AtomicBool::new(false));
    let watcher = SavesWatcher { dir: dir.clone(), rx, stop: stop.clone(), kick: kick.clone(), force: force.clone() };
    std::thread::Builder::new()
        .name("saves".into())
        .spawn(move || {
            // a file watcher kicks the poll when it can; the poll alone does the work
            let kick_for_notify = kick.clone();
            let ctx_for_notify = ctx.clone();
            let _notify = notify::recommended_watcher(move |result: Result<notify::Event, notify::Error>| {
                if result.is_ok() {
                    kick_for_notify.store(true, Ordering::Relaxed);
                    ctx_for_notify.request_repaint_after(Duration::from_millis(50));
                }
            })
            .ok()
            .and_then(|mut w| {
                use notify::Watcher;
                w.watch(&dir, notify::RecursiveMode::Recursive).ok().map(|_| w)
            });
            let mut known: Vec<(CampaignFolder, Arc<LoadedCampaign>)> = Vec::new();
            let mut last_poll = Instant::now() - POLL;
            while !stop.load(Ordering::Relaxed) {
                let kicked = kick.swap(false, Ordering::Relaxed);
                if !kicked && last_poll.elapsed() < POLL {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                last_poll = Instant::now();
                if !dir.is_dir() {
                    let _ = tx.send(WatchMsg::Error("The save folder does not exist yet.".to_string()));
                    ctx.request_repaint();
                    std::thread::sleep(POLL);
                    continue;
                }
                if force.swap(false, Ordering::Relaxed) {
                    // the refresh button: parse everything again, whether or not the files look changed
                    known.clear();
                }
                // the game rewrites a save whole: wait until the folder has stopped changing before reading it,
                // or a half-written history could parse clean with its newest records missing
                let mut folders = scan_campaigns(&dir);
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(150));
                    let again = scan_campaigns(&dir);
                    let same = again.len() == folders.len() && again.iter().zip(&folders).all(|(a, b)| same_files(a, b));
                    folders = again;
                    if same {
                        break;
                    }
                }
                let mut changed = folders.len() != known.len();
                let mut next: Vec<(CampaignFolder, Arc<LoadedCampaign>)> = Vec::new();
                for folder in folders {
                    let previous = known.iter().find(|(f, _)| f.path == folder.path);
                    match previous {
                        Some((old, loaded)) if same_files(old, &folder) => next.push((folder, loaded.clone())),
                        _ => {
                            changed = true;
                            match load_campaign(&folder, previous.map(|(_, l)| l.as_ref())) {
                                Ok(loaded) => next.push((folder, Arc::new(loaded))),
                                Err(error) => {
                                    if let Some((_, loaded)) = previous {
                                        next.push((folder, loaded.clone()));
                                    }
                                    let _ = tx.send(WatchMsg::Error(error));
                                }
                            }
                        }
                    }
                }
                if changed {
                    known = next;
                    let _ = tx.send(WatchMsg::Campaigns(known.iter().map(|(_, l)| l.clone()).collect()));
                    ctx.request_repaint();
                }
            }
        })
        .expect("spawn saves thread");
    watcher
}

/// The game folder to read: the one kept, else SOKO_GAME, else the Steam library.
pub fn find_game_dir(kept: Option<&str>) -> Option<PathBuf> {
    if let Some(kept) = kept {
        let path = Path::new(kept);
        if gamedata::locate::is_game_dir(path) {
            return Some(path.to_path_buf());
        }
    }
    if let Ok(env) = std::env::var("SOKO_GAME") {
        let path = PathBuf::from(env);
        if gamedata::locate::is_game_dir(&path) {
            return Some(path);
        }
    }
    gamedata::locate::find_game_dir()
}
