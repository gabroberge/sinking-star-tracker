# Sinking Star Tracker: design notes

What the viewer reads, how it is built, and which limitations it carries.

## 1. Inputs

### 1.1 The game's files

Game install (`<Steam>/steamapps/common/Order of the Sinking Star/`):

- `data/levels.package`: a `simp` archive (header, files back to back, `toc!` table at the end).
  Holds `data-common/<level>.entities` (binary entity records), `.level_manifest`, `.level_set`.
- `data/strings/en.localization`: backtick-keyed text blocks (area display names).
- `data/materials.package`, `data/animation.package`, `data-pc/*.compressed_mesh`,
  `data-pc/*.texture`, `data-common/overworld.all_paint_data`: the models, materials, textures,
  vertex paint and animations the map and the icons are drawn from (see 2.5).
- `assets/schema.json`, embedded in the binary: the entity type layouts (88 entity types,
  79 enums) needed to decode entity blobs. It is not a game file.

Saves (`%USERPROFILE%\Saved Games\Order of the Sinking Star\<campaign>\`; under Proton the same
path inside `steamapps/compatdata/499170/pfx/drive_c/users/steamuser/`):

- `Status.sokoban_status`: campaign status (versions 5..33): level table with flags, achievements
  bitfield, treasure flags, saved time, current level, etc.
- `<level>.history`: undo history with mip levels (versions 70/72/73). `overworld.history` is the
  only record of overworld entity state: fog `region_states`, Area_Pins activated, teleporters
  enabled/discovered, Freezer `frozen`, voice logs `played`, entity existence and positions.
  `intro.history` carries the Credits voice logs.
- The game writes `_temp_<name>` then replaces, so a file can be mid-write: a failed parse keeps
  the last good one.

### 1.2 Entity blob format

Each record: `pid u32`, `type u16` (index into the chunk's type table), `len u32`, blob. A blob:
`u16 base version`, `u16 type version`, then fields: `u16 header` (`index = header & 0xfff`,
derived type if `header > 0xfff`), `[old value]` (level data only), `new value`, `0xFD`.
Fields present at a version are those whose `v[0] == -1 || v[0] <= version`. Value kinds:
`p` raw `sz` bytes, `s`/`r` string with `s64` length, `a` array (`s64` count then elements).

### 1.3 Overworld geometry

Grid corner (−24, −2), size 190×156 squares, wrapping in x and y. Layers by z: underworld
z < −4 (bottom −57), ground [−4, 10), sky [10, 75.156). Three fast-travel map rooms above 75
wrap inside a 50×36 box at (35, 104). Fog screens are 19×13 squares, 10×12 regions per layer,
region states 0 FILLED, 1 PARTIAL, 2 CLEARED; the save's `region_states` per Fog_Of_War pid are
combined element-wise with max.

## 2. Design

### 2.1 Technology

Rust, `eframe`/`egui` 0.38 (pure Rust, Windows and Linux, no webview, immediate-mode painting
suits a custom map, file dialogs via `rfd`, file watching via `notify`). `iced` and `slint` were
considered: `iced` has weaker custom-painting ergonomics for this amount of drawing and `slint`
adds a DSL and licence considerations. No Tauri, Electron, webview or HTTP server.

### 2.2 Architecture

```
crates/core   sinking-star-tracker-core   domain library, no GUI dependency
  bytes/      little-endian reader, schema blob decoder
  schema      embedded schema.json types
  save/       Status, History, latest values
  gamedata/   simp archive, entity decoding, pipeline steps (levels, areas, fog, map, world,
              progress), level table, ending stages, cage contents
  data        progress data shapes
  model/      the progression model and the fog
  render/     the map and icon renderers (meshes, textures, materials, paint, animation)
  saves       save folder discovery (Steam registry, libraryfolders.vdf, Proton), campaigns
  cache       generated data and images cached by levels.package identity
  dump        regression dump
crates/app    sinking-star-tracker  eframe application: map, sidebar, panels, file watching
assets/       data embedded in the binary (schema.json, level table, ending stages, level roles)
              and the icon (assets/icon, an original drawing from tools/icon.py); no game assets
```

### 2.3 Game data is read locally, never redistributed

The data pipeline runs on first launch against the local `levels.package` and
`en.localization`: levels (every level's progression entities and Settings) → areas
(Level_Entry → local area via oriented `local_area` Marker boxes and `float_parameter` priority,
with the game's wrap rule) → fog (per-layer primary Fog_Of_War screens, regions, boxes, clear
markers, level → region) → world (voxel solids from Wall_Set bit slots, water from Ocean_Maps,
teleporters, Freezers, rocks, movables, towers, gold rooms, existence groups) → map (map frame,
layer z ranges, drawn oceans) → progress (levels, towers, Freezers, Signs, areas, endgame
way-ins, credits, the hand-written level table and ending stages) → level cells (nearest door per
column, for the Reachable overlay). The result is cached under the OS app-data folder, keyed by
the package's size and modification time, and rebuilt when the game updates. No level names,
positions, map images or other game-derived data ship with the application.

What ships embedded (not game assets): `schema.json`, the hand-written level table and pad
routes, the ending stages, the static level roles (2.4) keyed by level name, Freezer pid and Sign
pid. Nothing says how a puzzle is solved: the viewer shows progress, not hints.

### 2.4 No walk simulation

Reachability comes from the hand-written level table (`needs`) and the gate/Sign rules; a walk
over the voxel world is not simulated. Two things such a walk would give are replaced:

- Static roles (Required / Optional, which Freezers a Freezer or Sign sits behind) are an
  embedded table keyed by name/pid so they survive index changes. If any key is missing against
  the locally built data (a game build that renamed levels or moved Freezers), the roles are
  dropped entirely and the UI shows no Required/Optional labels rather than wrong ones.
- Floor heights are computed from the voxel model: per column and layer, the highest z with
  solid below, empty at z and z+1, above water. This approximates "where the hero stands" and
  only drives the Reachable overlay shading and the nearest-door patches (breadth-first search).

### 2.5 Map and icons: drawn from the game's own models

The viewer draws its own map images at runtime, on the first launch after a game update, from
the player's installation (`crates/core/src/render`):

- The overworld's entities are read from `levels.package` (205k, about 170k of them with a model
  that exists at load and is not invisible, editor-only, sound, light, particle, fog or the hero).
  Entities of the demo build only are left out: the Groups whose `demo_existence` names a demo
  phase (dropped by the package reader, with their members) and the Signs whose `demo_phase` is
  not `FULL_GAME` (the plaques that closed the demo's areas).
- Each model's mesh (`data-pc/*.compressed_mesh`, LZ4), its materials (`data/materials.package`,
  with parent inheritance), their textures (`data-pc/*.texture`, BC1/BC3/BC4/RGBA8, one mip of at
  most 256 texels a side) and the level's vertex paint (`data-common/overworld.all_paint_data`)
  are decoded, plus the `ground_general` world-space tint maps.
- A software rasteriser draws every model straight from above into one image per map layer
  (32 pixels per square, 2×2 supersampled, 16 threads in bands of rows); glowing parts are
  emissive and crystal translucent; a translucent material with an opacity texture (the carved
  area titles) is cut out by it. Ocean_Map water squares are filled at their surface height, the
  floor showing through near it; a pixel well below its neighbour is darkened (the foot of walls
  and cliffs).

Colour pipeline (all in linear light, textures decoded from sRGB, the output encoded to sRGB,
alpha straight, not premultiplied):

- Albedo: the diffuse texel × the material's tint colour × the entity's colour where the material
  takes it. An entity has two colours; the material's `tint_mask` picks A (1) or B (0) per texel
  and its `tint_color_mask` says where either applies at all (so the marble area titles get navy
  letters on pink tiles, as in the game).
- Layered ground (`ground_general` and the `blended` shaders): the weight of layer A is
  `(mask − paint) × blend_hardness + 0.5`, clamped, where `paint` is the vertex paint's first
  channel and `mask` the material's `MASKS_tex` blend channel (mesh texture coordinates, or laid
  over the world four squares to a repeat), a half without one. Each layer is then multiplied by
  its world-space tint map, which covers `tint_map_size_XY` squares from
  `tint_map_offset_X/Y` with v growing northwards, sampled bilinearly.
- Light: the layer's Sun entity gives the direction (its −Z rotated by its orientation: the
  overworld's shines almost straight down, slightly from the south-west) and colour, the layer's
  Sky entity's material gives the sky's colour band. The light on a surface is
  `1.0 × sun colour × max(n·sun, 0) + 0.64 × sky colour × (0.5 + 0.5 n_z)`; the two strengths are
  calibrated against the game's own overhead view (a flat untinted surface shows at about 1.4
  times its albedo, with the sky's blue in it). Sun brightness is ignored: the game's exposure
  adapts per layer.
- Water: the ocean material's `base_color` and `depth_color` (mixed 0.15 of the way towards the
  depth colour, calibrated the same way) under the same light, plus a quarter of the material's
  `fresnel_bias` of the sky band reflected; the floor shows through by
  `(1 − depth / depth_fade_distance) ^ depth_fade_exponent`.

Measured against the game's capture (same 6080×4992 frame), the mean channel error over 20 land
patches went from 26.7 to 20.4 and over deep water from 56.6 to 13.4 (out of 255). The causes
of the washed-out look that this corrected, in order of effect: the water was drawn from flat
constants (far too pale and cyan); the tint maps were sampled upside down (v measured from the
offset southwards) and unfiltered, so most ground got the wrong, blocky tint; the layers were
blended by the vertex paint alone, so sand islands showed mostly rock; the entity tint masks
were read as an amount rather than a choice; and an invented three-light rig lit flat surfaces at
1.7 times their albedo, clipping anything bright. The BC3 decoder also applied BC1's
three-colour mode to blocks whose endpoints are in order (BC3 always interpolates four colours).
- The three images are cached as PNG beside the game data cache, keyed by the package identity
  and a renderer version; the first launch takes about 15 seconds for them on a 16-thread
  machine, later launches read the cache. The viewer uploads each layer to the GPU as 1024-pixel
  tiles with mipmaps, only the tiles in view, so the 6000×5000 images stay smooth at every zoom.
  If the render fails the map shows a schematic voxel terrain instead.
- Startup: the game data and the three map layers are read, or built, on a loader thread while
  the window shows only the application's name, the loader's current step and a bar of how far it
  is (the build's steps done, then the models placed and the bands of rows drawn, both counted,
  not timed). The main interface appears once both are in; with a valid cache that is about
  0.3 seconds after launch, with everything regenerated about 20 seconds. The cache is reused
  whenever its recorded package identity and versions match, and rebuilt otherwise.

Not modelled (differences from the game's own overhead render): cast shadows and ambient
occlusion (the game's contrast is a little higher), normal maps, specular and planar
reflections, caustics and foam, the ground's square grid overlay, the sky, clouds and fog
volumes, particles, the nebula and star effects of the underworld (additive materials coloured by
effects the map does not run, so they show white), and skinned models (characters, monsters,
the dragon), which are left out of the map.

The marker icons are drawn the same way (`crates/core/src/render/icons.rs`): 128 images (cages,
gates, signs, teleporters, pads, scrolls, pins, treasures, the level pads in the viewer's stone
and glow colours, every kind of held object the world has, the area and tower emblems, the hero
and the voice log from the game's own textures), each an orthographic three-quarter view of a
placed entity's model with its tints, lit by a key, a fill and a rim light, outlined and
shadowed, 4×4 supersampled into 128 px. The goblin and the dragons are posed by the first frame
of their idle clip (`data/animation.package`, linear blend skinning with the mesh's skin weights
and skeleton). They are drawn on a thread beside the map (about 5 seconds), cached as one atlas
PNG next to the map images, and the viewer shows its own vector marks until they arrive or
wherever a model cannot be drawn.

The map view (crates/app/src/map): the view is a corner plus squares-per-pixel; the closest zoom
shows one fog screen (19×13 squares), the farthest the layer's camera box (`main_box`); zoom is
at the pointer in steps of 1.5; the smallest box on the torus frames a selection, padded to 24
squares (8 with plan steps), panning when it fits and zooming otherwise, with eased moves. Marks
scale with the zoom (0.09 squares per mark unit, never under 0.7 px per unit), area labels keep a
constant screen size and are culled by overlap, objects and cage contents show only past the
"far" zoom, and hover tooltips join the marks that overlap under the pointer. Under No spoilers
the layer buttons list only the layers the save's fog has reached.

### 2.6 Runtime model

Per save: level flags → tower progress → latest entity values from the history → teleporter
states → gold found → Sign state (rule met / read) → Freezers open → needs reached (level table)
→ level states (`solved | partial | visited | locked | unlocked | blocked`) → unlocks → gates
behind (Tarjan SCC over levels and gates) → layers reached → Signs faced → way-in gates → plans
(requirement settling over an AND/OR/k-of-n graph of levels, gates, towers, ranks, achievements)
→ next steps → goals ladder. The progress model adds the spoiler model (hidden names and marks
under fog), area visibility, totals, goal views, hero distance and so on.

### 2.7 Saves are read only

The app opens save files read-only, never writes into the save folder, and re-reads a changed
file on a filesystem event (debounced) with a polling fallback. A parse failure (mid-write) keeps
the last good parse.

### 2.8 Validation

- Pipeline: the `Progress` serialized as JSON is compared field by field with an expected
  `ref-data/progress.json` generated from the same install, excluding `objects` icon naming
  details that depend on asset rendering.
- Model: the regression dump writes canonical JSON for a campaign and is compared with expected
  dumps of the same save files (copied out of the save folder first). Expected dumps live outside
  the repo (they derive from game data and a personal save).
- UI behaviour (navigation, panels, lists, layer switching, spoiler toggle, auto refresh,
  campaign discovery, the demo view with no save) was checked by running the application
  against the local install and save folder, driven through `SINKING_STAR_TRACKER_SCRIPT`
  (`crates/app/src/script.rs`) and window captures. The torus geometry has unit tests
  (`crates/app/src/map/geometry.rs`).

## 3. Limitations

- The level table and ending stages are hand-written; where the table is silent (`needs`
  absent) the level state follows the embedded static roles only. The viewer does not invent
  progression rules or puzzle relationships.
- The spoiler model, area naming rules, Sign rules (rank Signs are "read" only when the save
  records it), teleporter reveal chains and tower rules are applied as written, with their
  caveats.
- Static roles may be absent after a game update until the embedded table is regenerated.
- Floor heights and therefore the Reachable overlay patches are approximate (2.4).
- The map is a software render of the game's models without shadows or skinned characters, not
  the game's own overhead render (2.5).
- A recommendation engine is out of scope.
- Level names are the game's internal names (`skipping_stones`).
- Only Windows was built and run here. The Linux paths (Steam library under `~/.local/share`,
  the Proton save prefix, `rfd` through the XDG portal, eframe with X11 and Wayland) are written
  but untested on a Linux machine.
- Real mouse input on the map (drag, wheel, mark clicks, hover tooltips) was exercised by code
  review and the scripted driver only; the window captures used for checking cannot deliver
  mouse events to an egui window.
