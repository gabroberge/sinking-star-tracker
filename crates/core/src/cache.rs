//! Cache of the generated game data in the OS app-data folder, so the package is decoded once per game version. The
//! cache is keyed by the builder's version and the package's size and modification time.

use std::path::{Path, PathBuf};

use crate::data::GameData;
use crate::gamedata::{package_identity, BUILDER_VERSION};
use crate::render::icons::ICON_SIZE;
use crate::render::{LayerImages, MapImage, PIXELS_PER_SQUARE, RENDER_VERSION};
use std::sync::Arc;

fn project_dirs(name: &str) -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", name)
}

/// The application's cache folder, if the OS tells us one.
pub fn cache_dir() -> Option<PathBuf> {
    project_dirs(crate::APP_NAME).map(|dirs| dirs.cache_dir().to_path_buf())
}

/// The application's configuration folder.
pub fn config_dir() -> Option<PathBuf> {
    project_dirs(crate::APP_NAME).map(|dirs| dirs.config_dir().to_path_buf())
}

/// Moves the app-data folders an earlier build wrote under its former names to the current ones, once: a folder is
/// moved only where the current one does not exist yet. Nothing is deleted; a move that fails is left as it is (the
/// data is then rebuilt).
pub fn adopt_previous_app_data() {
    const FORMER_NAME: &str = "Order of the Sinking Cost";
    const FORMER_ID: &str = "sinkingstar";
    let pairs = [
        (project_dirs(FORMER_NAME).map(|d| d.cache_dir().to_path_buf()), cache_dir()),
        (project_dirs(FORMER_NAME).map(|d| d.config_dir().to_path_buf()), config_dir()),
        (project_dirs(FORMER_ID).map(|d| d.data_dir().to_path_buf()), project_dirs(crate::APP_ID).map(|d| d.data_dir().to_path_buf())),
    ];
    for (old, new) in pairs {
        let (Some(old), Some(new)) = (old, new) else { continue };
        if !old.is_dir() || new.exists() {
            continue;
        }
        if let Some(parent) = new.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::rename(&old, &new).is_ok() {
            // the former folder's parent, when the move emptied it
            if let Some(parent) = old.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
}

fn cache_file() -> Option<PathBuf> {
    cache_dir().map(|dir| dir.join("gamedata.json"))
}

/// The cached game data for the game folder, when it is up to date with the package and the builder.
pub fn load(game_dir: &Path) -> Option<GameData> {
    let (size, modified) = package_identity(game_dir)?;
    let bytes = std::fs::read(cache_file()?).ok()?;
    let data: GameData = serde_json::from_slice(&bytes).ok()?;
    let fresh = data.build.builder_version == BUILDER_VERSION && data.build.package_size == size && data.build.package_modified_unix == modified;
    fresh.then_some(data)
}

/// Stores the game data; a failure only costs the next start a rebuild.
pub fn store(data: &GameData) -> std::io::Result<PathBuf> {
    let path = cache_file().ok_or_else(|| std::io::Error::other("no cache folder"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(data).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, &path)?;
    Ok(path)
}

/// The cached map images, when they were drawn for this package by this renderer.
/// The cached map images, when the cache matches the game and the renderer: the layers are read on
/// a thread each and given to `on_layer` as they come, `first` (a layer key) before the others.
pub fn load_map_images(game_dir: &Path, first: Option<&str>, on_layer: &mut dyn FnMut(&str, Arc<MapImage>)) -> Option<LayerImages> {
    let (size, modified) = package_identity(game_dir)?;
    let dir = cache_dir()?;
    let meta: MapImagesMeta = serde_json::from_slice(&std::fs::read(dir.join("map-images.json")).ok()?).ok()?;
    if meta.render_version != RENDER_VERSION || meta.pixels_per_square != PIXELS_PER_SQUARE || meta.package_size != size || meta.package_modified_unix != modified {
        return None;
    }
    let mut order: Vec<usize> = (0..meta.layers.len()).collect();
    if let Some(first) = first {
        order.sort_by_key(|&index| meta.layers[index] != first);
    }
    let mut images: Vec<Option<(String, Arc<MapImage>)>> = meta.layers.iter().map(|_| None).collect();
    let complete = std::thread::scope(|scope| {
        let handles: Vec<_> = order
            .iter()
            .map(|&index| {
                let path = dir.join(format!("map-{}.png", meta.layers[index]));
                (index, scope.spawn(move || read_png(&path)))
            })
            .collect();
        let mut complete = true;
        for (index, handle) in handles {
            match handle.join().ok().flatten() {
                Some(image) => {
                    let image = Arc::new(image);
                    on_layer(&meta.layers[index], image.clone());
                    images[index] = Some((meta.layers[index].clone(), image));
                }
                None => complete = false,
            }
        }
        complete
    });
    complete.then(|| images.into_iter().flatten().collect())
}

fn read_png(path: &Path) -> Option<MapImage> {
    let file = std::fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    rgba.truncate(info.buffer_size());
    Some(MapImage { width: info.width as usize, height: info.height as usize, rgba })
}

/// Stores the map images beside the game data cache.
pub fn store_map_images(game_dir: &Path, images: &LayerImages) -> std::io::Result<()> {
    let (size, modified) = package_identity(game_dir).ok_or_else(|| std::io::Error::other("no package"))?;
    let dir = cache_dir().ok_or_else(|| std::io::Error::other("no cache folder"))?;
    std::fs::create_dir_all(&dir)?;
    for (layer, image) in images {
        let path = dir.join(format!("map-{layer}.png"));
        let temp = path.with_extension("png.tmp");
        {
            let file = std::io::BufWriter::new(std::fs::File::create(&temp)?);
            let mut encoder = png::Encoder::new(file, image.width as u32, image.height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            // read many times, written once: the fast settings decode as quickly
            encoder.set_compression(png::Compression::Fast);
            encoder.set_filter(png::FilterType::Sub);
            let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
            writer.write_image_data(&image.rgba).map_err(std::io::Error::other)?;
            writer.finish().map_err(std::io::Error::other)?;
        }
        std::fs::rename(&temp, &path)?;
    }
    let meta = MapImagesMeta {
        render_version: RENDER_VERSION,
        pixels_per_square: PIXELS_PER_SQUARE,
        package_size: size,
        package_modified_unix: modified,
        layers: images.iter().map(|(layer, _)| layer.clone()).collect(),
    };
    std::fs::write(dir.join("map-images.json"), serde_json::to_vec(&meta).map_err(std::io::Error::other)?)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MapImagesMeta {
    render_version: u32,
    pixels_per_square: usize,
    package_size: u64,
    package_modified_unix: i64,
    layers: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct IconsMeta {
    render_version: u32,
    size: usize,
    names: Vec<String>,
    package_size: u64,
    package_modified_unix: i64,
}

/// Stores the icons as one atlas image (`icons.png`, a grid of squares) and their names.
pub fn store_icons(game_dir: &Path, icons: &[(String, MapImage)]) -> std::io::Result<()> {
    let (size, modified) = package_identity(game_dir).ok_or_else(|| std::io::Error::other("no package"))?;
    let dir = cache_dir().ok_or_else(|| std::io::Error::other("no cache folder"))?;
    std::fs::create_dir_all(&dir)?;
    let icons: Vec<&(String, MapImage)> = icons.iter().filter(|(_, image)| image.width == ICON_SIZE && image.height == ICON_SIZE).collect();
    let columns = (icons.len() as f64).sqrt().ceil().max(1.0) as usize;
    let rows = icons.len().div_ceil(columns).max(1);
    let (width, height) = (columns * ICON_SIZE, rows * ICON_SIZE);
    let mut rgba = vec![0u8; width * height * 4];
    for (index, (_, image)) in icons.iter().enumerate() {
        let (x0, y0) = ((index % columns) * ICON_SIZE, (index / columns) * ICON_SIZE);
        for y in 0..ICON_SIZE {
            let from = y * ICON_SIZE * 4;
            let to = ((y0 + y) * width + x0) * 4;
            rgba[to..to + ICON_SIZE * 4].copy_from_slice(&image.rgba[from..from + ICON_SIZE * 4]);
        }
    }
    let path = dir.join("icons.png");
    let temp = path.with_extension("png.tmp");
    {
        let file = std::io::BufWriter::new(std::fs::File::create(&temp)?);
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        writer.write_image_data(&rgba).map_err(std::io::Error::other)?;
        writer.finish().map_err(std::io::Error::other)?;
    }
    std::fs::rename(&temp, &path)?;
    let meta = IconsMeta { render_version: RENDER_VERSION, size: ICON_SIZE, names: icons.iter().map(|(name, _)| name.clone()).collect(), package_size: size, package_modified_unix: modified };
    std::fs::write(dir.join("icons.json"), serde_json::to_vec(&meta).map_err(std::io::Error::other)?)?;
    Ok(())
}

/// The cached icons, when the cache matches the game and the renderer.
pub fn load_icons(game_dir: &Path) -> Option<Vec<(String, MapImage)>> {
    let (size, modified) = package_identity(game_dir)?;
    let dir = cache_dir()?;
    let meta: IconsMeta = serde_json::from_slice(&std::fs::read(dir.join("icons.json")).ok()?).ok()?;
    if meta.render_version != RENDER_VERSION || meta.size != ICON_SIZE || meta.package_size != size || meta.package_modified_unix != modified {
        return None;
    }
    let atlas = read_png(&dir.join("icons.png"))?;
    let columns = atlas.width / ICON_SIZE;
    if columns == 0 {
        return None;
    }
    let mut icons = Vec::with_capacity(meta.names.len());
    for (index, name) in meta.names.into_iter().enumerate() {
        let (x0, y0) = ((index % columns) * ICON_SIZE, (index / columns) * ICON_SIZE);
        if y0 + ICON_SIZE > atlas.height {
            return None;
        }
        let mut rgba = Vec::with_capacity(ICON_SIZE * ICON_SIZE * 4);
        for y in 0..ICON_SIZE {
            let from = ((y0 + y) * atlas.width + x0) * 4;
            rgba.extend_from_slice(&atlas.rgba[from..from + ICON_SIZE * 4]);
        }
        icons.push((name, MapImage { width: ICON_SIZE, height: ICON_SIZE, rgba }));
    }
    Some(icons)
}
