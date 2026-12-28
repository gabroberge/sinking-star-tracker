//! Finding the game install: `SOKO_GAME`, then the Steam library that holds app 499170, then the
//! default Steam folders (Windows registry / `C:\Program Files (x86)\Steam`; `~/.steam`,
//! `~/.local/share/Steam` on Linux).

use std::path::{Path, PathBuf};

pub const STEAM_APP_ID: &str = "499170";
pub const GAME_FOLDER: &str = "Order of the Sinking Star";

/// The Steam root folders worth looking at, most likely first.
pub fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
            if let Ok(path) = key.get_value::<String, _>("SteamPath") {
                roots.push(PathBuf::from(path.replace('/', "\\")));
            }
        }
        roots.push(PathBuf::from("C:\\Program Files (x86)\\Steam"));
        roots.push(PathBuf::from("C:\\Program Files\\Steam"));
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            roots.push(home.join(".steam/steam"));
            roots.push(home.join(".local/share/Steam"));
            roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
    }
    roots
}

/// The `path` entries of a Steam `libraryfolders.vdf`, in file order.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in vdf.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("\"path\"") else { continue };
        let value = rest.trim().trim_matches('"');
        if !value.is_empty() {
            paths.push(PathBuf::from(value.replace("\\\\", "\\")));
        }
    }
    paths
}

/// Every Steam library folder reachable from the roots (each root itself included).
pub fn steam_libraries() -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for root in steam_roots() {
        if !root.is_dir() {
            continue;
        }
        if !libraries.contains(&root) {
            libraries.push(root.clone());
        }
        for vdf in [root.join("steamapps/libraryfolders.vdf"), root.join("config/libraryfolders.vdf")] {
            if let Ok(text) = std::fs::read_to_string(&vdf) {
                for path in library_paths(&text) {
                    if path.is_dir() && !libraries.contains(&path) {
                        libraries.push(path);
                    }
                }
            }
        }
    }
    libraries
}

/// Whether a folder is the game install: it holds `data/levels.package`.
pub fn is_game_dir(path: &Path) -> bool {
    path.join("data").join("levels.package").is_file()
}

/// The game install folder, if one can be found.
pub fn find_game_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SOKO_GAME") {
        let path = PathBuf::from(path);
        if is_game_dir(&path) {
            return Some(path);
        }
    }
    for library in steam_libraries() {
        let candidate = library.join("steamapps").join("common").join(GAME_FOLDER);
        if is_game_dir(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}\n";
        let paths = library_paths(vdf);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1], PathBuf::from("D:\\Games"));
    }
}
