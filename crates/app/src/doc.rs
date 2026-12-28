//! A panel's text as data: blocks of headings, chips and lines, which the ui draws and whose chips raise actions.

use sinking_star_tracker_core::data::Position;

use crate::icons::Icon;
use crate::state::{Action, PanelKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Plain,
    Done,
    Open,
    Good,
    Warn,
    Locked,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chip {
    pub icon: Option<Icon>,
    pub text: String,
    /// A muted tail after the text (" · 3 to go").
    pub note: String,
    pub tone: Tone,
    pub action: Option<Action>,
    pub tip: String,
    /// A spoiler chip: its text stands in for a hidden name; clicking it reveals.
    pub spoiler: bool,
}

impl Chip {
    pub fn text(text: impl Into<String>) -> Chip {
        Chip { icon: None, text: text.into(), note: String::new(), tone: Tone::Plain, action: None, tip: String::new(), spoiler: false }
    }

    pub fn icon(mut self, icon: Icon) -> Chip {
        self.icon = Some(icon);
        self
    }

    pub fn tone(mut self, tone: Tone) -> Chip {
        self.tone = tone;
        self
    }

    pub fn action(mut self, action: Action) -> Chip {
        self.action = Some(action);
        self
    }

    pub fn opens(self, key: PanelKey) -> Chip {
        self.action(Action::Open(key))
    }

    pub fn note(mut self, note: impl Into<String>) -> Chip {
        self.note = note.into();
        self
    }

    pub fn tip(mut self, tip: impl Into<String>) -> Chip {
        self.tip = tip.into();
        self
    }

    pub fn spoiler(mut self) -> Chip {
        self.spoiler = true;
        self
    }
}

/// A piece of a line: plain text, muted text, a link (text with an action) or a chip.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text(String),
    Muted(String),
    Link(String, Action),
    Chip(Chip),
    Icon(Icon),
}

impl Inline {
    pub fn text(text: impl Into<String>) -> Inline {
        Inline::Text(text.into())
    }

    pub fn muted(text: impl Into<String>) -> Inline {
        Inline::Muted(text.into())
    }
}

/// A row of a numbered path: its number, an optional caption, its chips.
#[derive(Debug, Clone, PartialEq)]
pub struct StepRow {
    pub number: usize,
    pub caption: String,
    pub chips: Vec<Chip>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A section heading.
    Head(String),
    /// A smaller heading ("Opens with any of").
    SubHead(String),
    /// A line of text and chips, wrapping.
    Line(Vec<Inline>),
    /// A muted line.
    Muted(String),
    /// A numbered path.
    Steps(Vec<StepRow>),
    /// An error box: lines of inlines.
    Error(Vec<Vec<Inline>>),
    /// A tower's column of level chips, with a line above the `line_at`-th row.
    Column { rows: Vec<Chip>, line_at: Option<usize> },
    /// A progress bar with a count after it.
    Progress { done: usize, total: usize, text: String },
    /// Links at the foot of the panel.
    Foot(Vec<(String, Action)>),
}

/// A panel's head: its icon, title (a name, or a spoiler chip) and place line.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelHead {
    pub icon: Icon,
    pub title: Vec<Inline>,
    pub place: Vec<Inline>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelDoc {
    pub key: PanelKey,
    pub head: PanelHead,
    pub blocks: Vec<Block>,
}

/// An end of a map line: a level, or a position (a tower, a Freezer, a sign).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LinkEnd {
    Level(usize),
    At(Position),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// A requirement: solid gold.
    Req,
    /// A met need: dotted gold.
    Met,
    /// What something unlocks: dashed blue.
    Unl,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapLink {
    pub from: LinkEnd,
    pub to: LinkEnd,
    pub kind: LinkKind,
}

/// A badge on the map: a step number, or "↓" where a route drops through a hole.
#[derive(Debug, Clone, PartialEq)]
pub struct MapStep {
    pub at: LinkEnd,
    pub label: String,
}

/// What the map highlights for an open panel.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    pub levels: std::collections::HashSet<usize>,
    pub focus: Option<usize>,
    pub frontier: std::collections::HashSet<usize>,
    pub overlays: std::collections::HashSet<String>,
    pub tower: Option<usize>,
    /// Frames the points exactly (a tower): the view zooms to them.
    pub exact: bool,
    pub z: Option<f64>,
    pub points: Vec<Position>,
    pub links: Vec<MapLink>,
    pub steps: Vec<MapStep>,
}

fn end_key(end: &LinkEnd) -> String {
    match end {
        LinkEnd::Level(i) => i.to_string(),
        LinkEnd::At(p) => format!("{},{},{}", p[0], p[1], p[2]),
    }
}

/// The map's lines without repeats, the first of the same two ends kept.
pub fn unique_links(links: Vec<MapLink>) -> Vec<MapLink> {
    let mut seen = std::collections::HashSet::new();
    links.into_iter().filter(|link| seen.insert(format!("{}>{}", end_key(&link.from), end_key(&link.to)))).collect()
}
