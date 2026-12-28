//! Domain library of Sinking Star Tracker. GUI-free: save parsing, the local game data pipeline, the
//! progression model, the map and icon renderers, save discovery and the regression dump. See
//! `docs/ANALYSIS.md`.

pub mod bytes;
pub mod data;
pub mod schema;

pub mod save;
pub mod gamedata;
pub mod model;
pub mod render;
pub mod saves;
pub mod cache;
pub mod dump;

pub use data::{GameData, Progress, WorldLite};

/// The application's display name.
pub const APP_NAME: &str = "Sinking Star Tracker";
/// The application's identifier: the binary, the window class and the app-data folders.
pub const APP_ID: &str = "sinking-star-tracker";
