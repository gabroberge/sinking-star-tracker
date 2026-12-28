//! `Status.sokoban_status`: the campaign status.

use serde::Serialize;
use thiserror::Error;

use crate::bytes::{ReadError, Reader};

#[derive(Debug, Error)]
pub enum StatusError {
    #[error("campaign status version {0} is not supported (expected 5..33)")]
    Version(u32),
    #[error(transparent)]
    Read(#[from] ReadError),
}

/// One row of the status's level table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusLevel {
    pub name: String,
    pub flags: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table2Row {
    pub key: String,
    pub value: i64,
    pub text: String,
}

/// A parsed `Status.sokoban_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub version: u32,
    pub reserved: u32,
    pub saved_lo: i64,
    pub saved_hi: i64,
    pub rank: u8,
    pub play_lo: i64,
    pub play_hi: i64,
    pub achievements: i64,
    pub treasure_flags: u32,
    pub counters: [u32; 10],
    pub artifacts: i64,
    pub current_area_pin: u32,
    pub levels_solved: i32,
    pub tower_levels_solved: i32,
    pub towers_activated: i32,
    pub overhead_map: u8,
    pub overworld_unlocked: u8,
    pub current_level: String,
    pub menu_level: String,
    pub levels: Vec<StatusLevel>,
    pub table2: Vec<Table2Row>,
    pub opened_freezers: Vec<u32>,
    pub opened_freezers_other: Vec<u32>,
    /// True for the empty save the viewer shows before a campaign is loaded.
    #[serde(skip)]
    pub demo: bool,
}

impl Default for Status {
    fn default() -> Self {
        Status {
            version: 0,
            reserved: 0,
            saved_lo: 0,
            saved_hi: 0,
            rank: 0,
            play_lo: 0,
            play_hi: 0,
            achievements: 0,
            treasure_flags: 0,
            counters: [0; 10],
            artifacts: 0,
            current_area_pin: 0,
            levels_solved: 0,
            tower_levels_solved: 0,
            towers_activated: 0,
            overhead_map: 0,
            overworld_unlocked: 1,
            current_level: String::new(),
            menu_level: String::new(),
            levels: Vec::new(),
            table2: Vec::new(),
            opened_freezers: Vec::new(),
            opened_freezers_other: Vec::new(),
            demo: false,
        }
    }
}

/// Level names the game replaces when it loads a status file: old name -> name in the level data.
const RENAMED_LEVELS: &[(&str, &str)] = &[("druid_multismash_v3", "druid_multismash_v3_fix")];

fn renamed(name: String) -> String {
    for (old, new) in RENAMED_LEVELS {
        if name == *old {
            return (*new).to_string();
        }
    }
    name
}

impl Status {
    /// The empty save the viewer shows before a file is loaded.
    pub fn demo() -> Status {
        Status { version: 33, demo: true, ..Default::default() }
    }

    /// Whether the status holds the achievement with bit `bit`.
    pub fn has_achievement_bit(&self, bit: i64) -> bool {
        if !(0..64).contains(&bit) {
            return false;
        }
        ((self.achievements as u64) >> bit) & 1 == 1
    }

    /// The flags of each level in the level table, by name.
    pub fn flags_by_name(&self) -> std::collections::HashMap<&str, u8> {
        self.levels.iter().map(|level| (level.name.as_str(), level.flags)).collect()
    }
}

/// Fields come and go with the file version (5..33, as the game loads them); one missing from an
/// older file keeps its default.
pub fn parse_status(buffer: &[u8]) -> Result<Status, StatusError> {
    let mut reader = Reader::new(buffer);
    let version = reader.u32()?;
    if !(5..=33).contains(&version) {
        return Err(StatusError::Version(version));
    }
    let mut status = Status { version, ..Default::default() };

    if version >= 30 {
        status.reserved = reader.u32()?;
    }
    if version >= 12 {
        status.saved_lo = reader.s64()?;
        status.saved_hi = reader.s64()?;
    }
    if version >= 19 {
        status.rank = reader.u8()?;
        status.play_lo = reader.s64()?;
        status.play_hi = reader.s64()?;
        if version >= 22 {
            status.achievements = reader.s64()?;
        }
        if version >= 27 {
            status.treasure_flags = reader.u32()?;
        }
    }

    status.counters[0] = reader.u32()?;
    status.counters[1] = reader.u32()?;
    if version <= 25 {
        reader.u32()?; // a counter dropped in v26
    }
    let later: &[usize] = if version >= 8 { &[2, 3, 4, 5, 6, 7, 8, 9] } else { &[2, 3, 4, 5, 8, 9] };
    for &i in later {
        status.counters[i] = reader.u32()?;
    }

    if version >= 13 {
        status.artifacts = reader.s64()?;
    }
    if version >= 9 {
        status.current_area_pin = reader.u32()?;
    }
    if version >= 11 {
        status.levels_solved = reader.s32()?;
    }
    if version >= 19 {
        status.tower_levels_solved = reader.s32()?;
    }
    if version >= 20 {
        status.towers_activated = reader.s32()?;
    }
    if version >= 16 {
        status.overhead_map = reader.u8()?;
    }
    if version >= 24 {
        status.overworld_unlocked = reader.u8()?;
    }
    if (23..=31).contains(&version) {
        reader.skip(33)?; // legacy u8 + 32 bytes
    }
    if (17..=20).contains(&version) {
        reader.skip(if version == 17 { 8 } else { 9 })?; // legacy u32, u32 (+ u8 after v17)
    }
    if version <= 24 {
        reader.str16()?; // legacy string before the current level
    }
    status.current_level = reader.str16()?;
    if version >= 33 {
        status.menu_level = reader.str16()?;
    }

    let count = reader.u32()?;
    for _ in 0..count {
        let name = reader.str16()?;
        let flags = reader.u8()?;
        status.levels.push(StatusLevel { name: renamed(name), flags });
    }

    if version >= 10 {
        let count = reader.u32()?;
        for _ in 0..count {
            let key = reader.str16()?;
            let value = reader.s64()?;
            let text = reader.str16()?;
            status.table2.push(Table2Row { key, value, text });
        }
        if (14..=27).contains(&version) {
            let count = reader.u32()?;
            for _ in 0..count {
                reader.str16()?; // legacy string list
            }
        }
    }

    if (6..=14).contains(&version) {
        let count = reader.u32()?;
        for _ in 0..count {
            reader.str16()?; // legacy string list
        }
    }

    if version >= 7 {
        let count = reader.u32()?;
        for _ in 0..count {
            status.opened_freezers.push(reader.u32()?);
        }
    }

    if version >= 29 {
        let count = reader.u32()?;
        for _ in 0..count {
            status.opened_freezers_other.push(reader.u32()?);
        }
    }

    Ok(status)
}

/// FILETIME ticks (100 ns since 1601) of the Apollo epoch, the game's epoch.
const APOLLO_TO_FILETIME: i128 = ((-630480i128) << 64) + 0xae1758526cfc8000i128;

fn apollo_ticks(lo: i64, hi: i64) -> i128 {
    ((hi as i128) << 64) | (lo as u64 as i128)
}

/// The Unix time in milliseconds of an Apollo time given as the low and high halves of its tick count.
pub fn apollo_unix_millis(lo: i64, hi: i64) -> i64 {
    let file_time = (apollo_ticks(lo, hi) - APOLLO_TO_FILETIME) / 100_000_000;
    ((file_time - 116_444_736_000_000_000) / 10_000) as i64
}

/// The seconds of an Apollo duration.
pub fn apollo_seconds(lo: i64, hi: i64) -> f64 {
    (apollo_ticks(lo, hi) / 1_000_000_000_000) as f64 / 1000.0
}

/// A duration as "1h 05m" from an hour on, else "4m 09s".
pub fn duration_text(seconds: f64) -> String {
    let total = seconds.round() as i64;
    let hours = total / 3600;
    let minutes = (total / 60) % 60;
    let rest = total % 60;
    if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else {
        format!("{minutes}m {rest:02}s")
    }
}
