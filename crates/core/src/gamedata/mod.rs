//! The game data pipeline: reads `data/levels.package` and `data/strings/en.localization` from the
//! local game install and builds everything the viewer needs (see `docs/ANALYSIS.md`).

pub mod archive;
pub mod areas;
pub mod fog;
pub mod layers;
pub mod level_cells;
pub mod levels;
pub mod locate;
pub mod map;
pub mod mathutil;
pub mod package;
pub mod progress;
pub mod tables;
pub mod voxels;
pub mod world;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::data::{BuildInfo, GameData, WorldLite};
pub use package::{Package, PackageError};

#[derive(Debug, Error)]
pub enum BuildError {
    #[error("{0} is not the game folder: it has no data/levels.package")]
    NotGameDir(String),
    #[error(transparent)]
    Package(#[from] PackageError),
}

/// The version of the pipeline that built a cached `GameData`; bump when the output changes.
pub const BUILDER_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+data2");

fn unix_seconds(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// What identifies a package on disk: its size and modification time.
pub fn package_identity(game_dir: &Path) -> Option<(u64, i64)> {
    let meta = std::fs::metadata(game_dir.join("data").join("levels.package")).ok()?;
    Some((meta.len(), unix_seconds(meta.modified().ok()?)))
}

/// Builds the game data from the game install folder. Takes a few seconds: the whole package is decoded
/// for the type defaults.
/// How many times `build` reports a step to its progress callback.
pub const BUILD_STEPS: usize = 8;

pub fn build(game_dir: &Path, progress: &mut dyn FnMut(&str)) -> Result<GameData, BuildError> {
    if !locate::is_game_dir(game_dir) {
        return Err(BuildError::NotGameDir(game_dir.display().to_string()));
    }
    let (package_size, package_modified_unix) = package_identity(game_dir).unwrap_or((0, 0));
    progress("Opening levels.package");
    let pkg = Package::open(&game_dir.join("data").join("levels.package"))?;
    progress("Reading the levels");
    let level_data = levels::load_levels(&pkg)?;
    progress("Grouping levels by area");
    let localization = areas::load_localization(&game_dir.join("data").join("strings").join("en.localization"));
    let area_data = areas::build_areas(&pkg, &localization)?;
    progress("Reading the fog of war");
    let fog_file = fog::build_fog(&pkg)?;
    progress("Reading the map");
    let (world_map, _scenery) = map::build_map(&pkg, &level_data)?;
    progress("Reading the world");
    let world_model = world::build_world(&pkg)?;
    progress("Building the progress data");
    let progress_data = progress::build_progress(&pkg, &level_data, &area_data, &fog_file, world_map, &world_model)?;
    progress("Computing the terrain");
    let layers = level_cells::terrain_layers(&progress_data.map, &world_model);
    let held_kinds = progress::held_kinds(&world_model, &pkg)?;
    let mut world_lite = WorldLite { grid: world_model.grid.clone(), layers, level_cells: Default::default(), held_kinds };
    world_lite.level_cells = level_cells::level_cells(&progress_data.map, &progress_data.levels, &world_lite);
    Ok(GameData {
        build: BuildInfo {
            game_dir: game_dir.display().to_string(),
            package_size,
            package_modified_unix,
            builder_version: BUILDER_VERSION.to_string(),
            built_at_unix: unix_seconds(SystemTime::now()),
        },
        progress: progress_data,
        world: world_lite,
    })
}
