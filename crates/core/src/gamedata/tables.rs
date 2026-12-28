//! The hand-written tables embedded from `assets/`: the level needs and pad routes of the level
//! table and the static level roles, keyed by level name and pid.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum NeedSource {
    Level { level: String },
    Sign { sign: u32 },
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LevelRow {
    #[serde(default)]
    pub needs: Option<Vec<Vec<NeedSource>>>,
    #[serde(default)]
    pub drop: Option<[f64; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PadRouteRow {
    pub id: String,
    pub to: u32,
    pub needs: Vec<Vec<NeedSource>>,
    #[serde(default)]
    pub area: Option<String>,
    #[serde(default)]
    pub tower: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LevelTable {
    pub levels: HashMap<String, LevelRow>,
    pub pad_routes: Vec<PadRouteRow>,
}

impl LevelTable {
    pub fn embedded() -> &'static LevelTable {
        static TABLE: OnceLock<LevelTable> = OnceLock::new();
        TABLE.get_or_init(|| serde_json::from_str(include_str!("../../../../assets/level-table.json")).expect("assets/level-table.json is valid"))
    }
}

/// The walk simulator's roles: per level name whether the walk found it needed (2), optional (1) or
/// neither (0) for the goals, and per Freezer pid the gates behind it and the Signs it faces.
#[derive(Debug, Clone, Deserialize)]
pub struct WalkRoles {
    pub source: String,
    pub need_l: HashMap<String, u8>,
    pub need_g: HashMap<String, u8>,
    pub bg_g: HashMap<String, Vec<PidText>>,
    pub bg_s: HashMap<String, Option<Vec<PidText>>>,
}

/// A pid written as a JSON string or number.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum PidText {
    Text(String),
    Number(u64),
}

impl PidText {
    pub fn pid(&self) -> u32 {
        match self {
            PidText::Text(text) => text.parse().unwrap_or(0),
            PidText::Number(n) => *n as u32,
        }
    }
}

impl WalkRoles {
    pub fn embedded() -> &'static WalkRoles {
        static ROLES: OnceLock<WalkRoles> = OnceLock::new();
        ROLES.get_or_init(|| serde_json::from_str(include_str!("../../../../assets/walk-roles.json")).expect("assets/walk-roles.json is valid"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_parse() {
        assert!(LevelTable::embedded().levels.len() > 900);
        assert_eq!(LevelTable::embedded().pad_routes.len(), 6);
        assert!(!WalkRoles::embedded().need_l.is_empty());
    }
}
