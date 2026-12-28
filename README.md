# Sinking Star Tracker

A spoiler-free progress viewer for *Order of the Sinking Star*. It reads
your save files and the game's own data files locally, shows the overworld as a wrapping pan/zoom
map, and tells you which puzzles are solved, playable, locked or still to find, which cages,
gates, Signs and towers stand in the way, and the cheapest plan towards each ending.

Rust, `eframe`/`egui`. No web view, no browser, no local server, no network. Windows and Linux.

## Running

1. Install *Order of the Sinking Star* (Steam). The viewer finds the installation through Steam's
   library list; `SOKO_GAME=<folder>` overrides it, and the app asks for the folder when it cannot
   find one.
2. Start `sinking-star-tracker`. On first launch it reads the game's `levels.package` and builds the
   progress data (a few seconds), then draws the map from the game's own models, materials and
   textures and the marker icons from its models (about twenty seconds more, behind a loading
   screen). All of it is cached under the OS application-data folder and rebuilt when the game
   updates; later launches open in well under a second.
3. The save folder is found automatically (Windows: `Saved Games\Order of the Sinking Star`;
   Linux: the Proton prefix of Steam app 499170). `SOKO_SAVES=<folder>` overrides it, and the
   campaign picker offers "Open another folder…". Every campaign in the folder is listed; the
   newest is followed until you pick one by hand. Saves are re-read when the game writes them.

Saves are only ever read. Nothing is written into the game or its save folder.

## Downloading

Built binaries for Windows and Linux are attached to each
[GitHub release](https://github.com/gabroberge/sinking-star-tracker/releases). Every push to
`main` is also built and tested on both systems by the Build workflow, whose artifacts hold the
binaries of that commit.

## Building

```powershell
cargo build --release
```

The binary is `target/release/sinking-star-tracker` (`.exe` on Windows). On Windows a very long path to
the workspace can break the linker; set `CARGO_TARGET_DIR` to a short path if that happens.

Tests: `cargo test`. The regression tests compare the model with expected dumps; they need
`ref-data/` (an expected `progress.json` and model dumps made from the same game build and save
files, see `docs/ANALYSIS.md` §2.8) and are skipped when it is missing.

Releasing: set the version in `Cargo.toml`, commit, then push a tag `v<version>`; the Release
workflow builds both systems, checks the tag against the crate version and publishes the release
with the archives.

## Using the viewer

- **Map**: drag to pan, wheel to zoom; the overworld wraps on both axes. `Overworld`/`High`/`Low`
  switch layers (under No spoilers a layer the fog has not reached is not listed). `Reachable` washes the squares
  nearest to the levels you can reach. `⌂` or `Esc` resets the view.
- **Marks**: click a level, tower, cage, gate or Sign for its panel: state, what it needs, what it
  unlocks, the cheapest plan to open it (numbered steps drawn on the map). `Full chain` draws the
  whole need chain back to the hub.
- **Goals**: the three endings, achievements and Completionist; each lists its levels in groups
  (Play now, Not reachable yet, Locked, Solved). Chips narrow the list to a tower or an area.
- **Find on the map**: per kind of mark, how many are found, a switch for the map and a list.
- **No spoilers** (default on): hides everything the save has not uncovered: fog, names of levels
  not entered, towers not met. Click a hidden name to reveal it for this session.

`SINKING_STAR_TRACKER_SCRIPT="open:level:12;wait:5;layer:sky"` drives the viewer from the command line
for checks without a mouse (see `crates/app/src/script.rs`).

## Layout

```
crates/core   sinking-star-tracker-core: save parsing, game-data pipeline, progression model, save
              folder discovery, cache (no GUI dependency)
crates/app    sinking-star-tracker: the egui application (map, sidebar, lists, panels, file watching)
assets/       tables embedded in the binary (no game assets)
docs/         ANALYSIS.md: inputs, design, limitations
tools/        one-off script that converted the embedded tables to JSON
```

## Licence and attribution

MIT, see `LICENSE` and `THIRD_PARTY_NOTICES.md`. *Order of the Sinking Star* and its data are
the property of their publisher; the application ships none of it and reads it from your
installation.
