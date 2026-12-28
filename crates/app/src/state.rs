//! What the viewer keeps between frames and runs: the narrowing of each campaign's list, the preferences, the map's
//! kept view, and what a click asks for.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// The kinds of mark the map can show or hide: every Find on the map kind, and the Reachable overlay.
pub const OVERLAY_KINDS: [&str; 11] = ["pods", "doorways", "signs", "tps", "towerPads", "minorPads", "logs", "maps", "pins", "treasures", "reach"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Show {
    #[default]
    Todo,
    Solved,
    All,
}

/// The narrowing of the list and the map of one campaign.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Filters {
    /// The search text, lower case and trimmed; it lists every level not under fog.
    pub q: String,
    /// The key of the goal the list and the map show; empty for the active one.
    pub goal: String,
    pub show: Show,
    /// The tower chip: a tower index, None for none.
    pub tower: Option<usize>,
    /// The area chip: an area index, None for none.
    pub area: Option<usize>,
    /// The Find on the map entry whose items the list shows ("credits" or a kind); empty for the goal's levels.
    pub find: String,
    pub find_done: bool,
}

impl Filters {
    pub fn shows_all(&self) -> bool {
        self.show == Show::All
    }

    pub fn searching(&self) -> bool {
        !self.q.is_empty()
    }

    pub fn lists_by_name(&self) -> bool {
        self.searching() || self.shows_all()
    }

    pub fn narrowed(&self) -> bool {
        self.tower.is_some() || self.area.is_some()
    }

    /// Drops the search text and the tower and area chips; the goal and the list's toggle stay.
    pub fn clear_narrowing(&mut self) {
        self.q.clear();
        self.tower = None;
        self.area = None;
    }
}

/// The preferences the viewer keeps between runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prefs {
    pub hide_spoilers: bool,
    pub full_chain: bool,
    pub overlays: HashMap<String, bool>,
    pub stats_open: bool,
    pub find_open: bool,
    pub finished_open: bool,
    /// The goals whose rows are folded open, by key.
    pub goals_open: HashSet<String>,
    /// A save folder picked by hand, kept for the next run.
    pub saves_dir: Option<String>,
    /// The game folder picked by hand, kept for the next run.
    pub game_dir: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hide_spoilers: true,
            full_chain: false,
            overlays: OVERLAY_KINDS.iter().map(|kind| (kind.to_string(), true)).collect(),
            stats_open: false,
            find_open: true,
            finished_open: false,
            goals_open: HashSet::new(),
            saves_dir: None,
            game_dir: None,
        }
    }
}

impl Prefs {
    pub fn overlay_on(&self, kind: &str) -> bool {
        self.overlays.get(kind).copied().unwrap_or(true)
    }
}

/// What the map's panel opens for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelKey {
    Level(usize),
    Tower(usize),
    Gate(usize),
    Sign(usize),
}

/// A kept view of the map: its layer, and its box when panned or zoomed by hand.
#[derive(Debug, Clone, Default)]
pub struct MapKeep {
    pub layer: Option<String>,
    /// The view's corner (map coordinates) and squares per pixel, once moved by hand.
    pub view: Option<(f64, f64, f64)>,
    pub moved: bool,
}

/// The per-campaign state of the viewer.
#[derive(Debug, Default)]
pub struct CampaignView {
    pub filters: Filters,
    /// The fogged levels the viewer clicked open.
    pub revealed: HashSet<usize>,
    pub panel: Option<PanelKey>,
    pub back: Vec<PanelKey>,
    pub keep: MapKeep,
    /// The level marked in the list.
    pub selected: Option<usize>,
    /// The layer groups of the area list toggled by hand.
    pub group_choices: HashMap<String, bool>,
}

/// What a click in the viewer asks for; the app acts on it after the frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Opens a panel, pushing the current one onto the Back history.
    Open(PanelKey),
    /// Opens a panel fresh (from the map or the list): no Back history.
    OpenFresh(PanelKey),
    Back,
    ClosePanel,
    /// Shows a level in the list (clearing what hides it) and opens its panel.
    GoTo(usize),
    /// Reveals a fogged or name-hidden level.
    Reveal(usize),
    /// Frames the chain's points on a layer.
    FitLayer(String),
    FitArea(usize),
    ShowHero,
    PickGoal(String),
    PickArea(usize),
    SetShow(Show),
    ClearTower,
    ClearArea,
    ToggleOverlay(String),
    ToggleFind(String),
    FindBack,
    ToggleFindDone,
    /// Opens a Find item: frames it and opens its panel or highlights its mark.
    OpenFindItem(String),
    SetLayer(String),
    OpenUrl(String),
}
