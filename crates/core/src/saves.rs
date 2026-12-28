//! Save folder discovery and campaigns: where the game
//! keeps its saves, the campaign folders in it, and reading a campaign's files. The files are only ever read.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::save::{apollo_unix_millis, parse_history, parse_status, History, Status};

pub const GAME_NAME: &str = "Order of the Sinking Star";
pub const STATUS_FILE: &str = "Status.sokoban_status";
pub const OVERWORLD_HISTORY: &str = "overworld.history";
pub const INTRO_HISTORY: &str = "intro.history";

/// Only the campaign status and the overworld and intro histories are read.
pub fn is_save_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".sokoban_status") || lower == "overworld.history" || lower == "intro.history"
}

/// The folder Windows keeps "Saved Games" in: the known folder from the registry, else `%USERPROFILE%\Saved Games`.
#[cfg(windows)]
fn saved_games_dir() -> Option<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders") {
        if let Ok(value) = key.get_value::<String, _>("{4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}") {
            let expanded = match &profile {
                Some(profile) => value.replace("%USERPROFILE%", &profile.to_string_lossy()),
                None => value,
            };
            if !expanded.contains('%') {
                return Some(PathBuf::from(expanded));
            }
        }
    }
    profile.map(|p| p.join("Saved Games"))
}

/// The Proton prefix save folder of the first Steam library that has one.
#[cfg(not(windows))]
fn proton_saves() -> Option<PathBuf> {
    for library in crate::gamedata::locate::steam_libraries() {
        let path = library.join("steamapps/compatdata").join(crate::gamedata::locate::STEAM_APP_ID).join("pfx/drive_c/users/steamuser/Saved Games").join(GAME_NAME);
        if path.is_dir() {
            return Some(path);
        }
    }
    None
}

/// Where the game keeps its saves: `$SOKO_SAVES`, else `Saved Games\Order of the Sinking Star` on Windows, else the
/// same folder in the Proton prefix. The folder may not exist yet.
pub fn default_saves_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SOKO_SAVES") {
        return Some(PathBuf::from(path));
    }
    #[cfg(windows)]
    {
        saved_games_dir().map(|dir| dir.join(GAME_NAME))
    }
    #[cfg(not(windows))]
    {
        if let Some(path) = proton_saves() {
            return Some(path);
        }
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/Steam/steamapps/compatdata").join(crate::gamedata::locate::STEAM_APP_ID).join("pfx/drive_c/users/steamuser/Saved Games").join(GAME_NAME))
    }
}

/// A save file on disk: its path, size and modification time, which say whether it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFileState {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// A campaign folder: a folder with a campaign status, named after the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignFolder {
    pub name: String,
    pub path: PathBuf,
    pub files: Vec<SaveFileState>,
}

impl CampaignFolder {
    pub fn file(&self, name: &str) -> Option<&SaveFileState> {
        self.files.iter().find(|file| file.name.eq_ignore_ascii_case(name))
    }

    /// The label a campaign shows under.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            "Saves"
        } else {
            &self.name
        }
    }
}

fn scan_folder(dir: &Path, depth: usize, out: &mut Vec<CampaignFolder>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    let mut subfolders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            subfolders.push(path);
        } else if is_save_file(&name) {
            files.push(SaveFileState { path, name, size: meta.len(), modified: meta.modified().ok() });
        }
    }
    if files.iter().any(|file| file.name.eq_ignore_ascii_case(STATUS_FILE)) {
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(CampaignFolder { name, path: dir.to_path_buf(), files });
    }
    if depth < 3 {
        subfolders.sort();
        for sub in subfolders {
            scan_folder(&sub, depth + 1, out);
        }
    }
}

/// The campaign folders under a save folder (the folder itself included), by name.
pub fn scan_campaigns(dir: &Path) -> Vec<CampaignFolder> {
    let mut out = Vec::new();
    scan_folder(dir, 0, &mut out);
    out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
    out
}

/// A campaign's saves, parsed: the status, the overworld and intro histories (when present and readable).
#[derive(Debug, Clone)]
pub struct LoadedCampaign {
    pub folder: CampaignFolder,
    pub status: Status,
    pub history: Option<History>,
    pub intro: Option<History>,
    /// Files that stopped partway or could not be read, with why.
    pub warnings: Vec<String>,
}

impl LoadedCampaign {
    /// The status's saved time as Unix milliseconds, else the status file's modification time.
    pub fn saved_at(&self) -> (i64, i64) {
        let saved = apollo_unix_millis(self.status.saved_lo, self.status.saved_hi);
        let modified = self
            .folder
            .file(STATUS_FILE)
            .and_then(|file| file.modified)
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        (saved, modified)
    }
}

fn read_history(file: Option<&SaveFileState>, previous: Option<&History>, warnings: &mut Vec<String>) -> Option<History> {
    let file = file?;
    let bytes = match std::fs::read(&file.path) {
        Ok(bytes) => bytes,
        Err(error) => {
            warnings.push(format!("{}: {error}", file.name));
            return previous.cloned();
        }
    };
    match parse_history(&bytes) {
        Ok(history) => {
            if let Some(stopped) = &history.error {
                // a history that stops partway keeps a last whole parse, else the records read before the bad one
                if let Some(previous) = previous.filter(|p| p.error.is_none()) {
                    warnings.push(format!("{}: {stopped} (showing the last whole read)", file.name));
                    return Some(previous.clone());
                }
                warnings.push(format!("{}: read up to record {}; {stopped}", file.name, history.records));
            }
            Some(history)
        }
        Err(error) => {
            warnings.push(format!("{}: {error}", file.name));
            previous.cloned()
        }
    }
}

/// Reads a campaign's files. A file the game is still writing keeps its last good parse (`previous`) until the next
/// read; a status that cannot be read at all is an error.
pub fn load_campaign(folder: &CampaignFolder, previous: Option<&LoadedCampaign>) -> Result<LoadedCampaign, String> {
    let mut warnings = Vec::new();
    let status_file = folder.file(STATUS_FILE).ok_or_else(|| format!("No {STATUS_FILE} in {}", folder.path.display()))?;
    let status = match std::fs::read(&status_file.path).map_err(|e| e.to_string()).and_then(|bytes| parse_status(&bytes).map_err(|e| e.to_string())) {
        Ok(status) => status,
        Err(error) => match previous {
            Some(previous) => {
                warnings.push(format!("{STATUS_FILE}: {error} (showing the last good read)"));
                previous.status.clone()
            }
            None => return Err(format!("{STATUS_FILE}: {error}")),
        },
    };
    let history = read_history(folder.file(OVERWORLD_HISTORY), previous.and_then(|p| p.history.as_ref()), &mut warnings);
    let intro = read_history(folder.file(INTRO_HISTORY), previous.and_then(|p| p.intro.as_ref()), &mut warnings);
    Ok(LoadedCampaign { folder: folder.clone(), status, history, intro, warnings })
}

/// Whether a campaign's save times are later than another's: by the status's saved time, then the file's.
pub fn saved_later(candidate: (i64, i64), current: (i64, i64)) -> bool {
    if candidate.0 != current.0 {
        return candidate.0 > current.0;
    }
    candidate.1 > current.1
}

/// The campaign the game saved last among folders whose status can be read: by the status's saved time, then by the
/// file's modification time.
pub fn newest_campaign(folders: &[CampaignFolder]) -> Option<usize> {
    let mut newest: Option<(usize, (i64, i64))> = None;
    for (index, folder) in folders.iter().enumerate() {
        let Some(status_file) = folder.file(STATUS_FILE) else { continue };
        let saved = std::fs::read(&status_file.path).ok().and_then(|bytes| parse_status(&bytes).ok()).map(|status| apollo_unix_millis(status.saved_lo, status.saved_hi)).unwrap_or(i64::MIN);
        let modified = status_file.modified.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
        let at = (saved, modified);
        if newest.is_none_or(|(_, current)| saved_later(at, current)) {
            newest = Some((index, at));
        }
    }
    newest.map(|(index, _)| index)
}

/// A saved time as local date and time text.
pub fn time_text(unix_millis: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(unix_millis).single() {
        Some(time) => time.format("%Y-%m-%d %H:%M").to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_files_match_the_pattern() {
        assert!(is_save_file("Status.sokoban_status"));
        assert!(is_save_file("overworld.history"));
        assert!(is_save_file("INTRO.history"));
        assert!(!is_save_file("corner_loop.history"));
        assert!(!is_save_file("settings.menu_state"));
    }
}
