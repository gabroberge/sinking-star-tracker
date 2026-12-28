//! Achievements, the endings and the rank markers.

use indexmap::IndexMap;

use crate::schema::Schema;

use super::game::Game;
use super::towers::{tower_achievement, TowerProgress};

/// The rank each ending's achievement gives.
pub const ENDINGS: [(u8, &str); 3] = [(1, "ENDGAME1"), (3, "ENDGAME2"), (5, "ENDGAME3")];

/// The grant_rank markers: achievement, rank, the layer they stand on.
pub const MARKER_RANKS: [(&str, u8, &str); 2] = [("ASCEND", 2, "sky"), ("DESCEND", 4, "underworld")];

const ACHIEVEMENT_NAMES: [(&str, &str); 32] = [
    ("GOLD_HM", "Gold HxM"),
    ("GOLD_HS", "Gold HxS"),
    ("GOLD_HP", "Gold HxB"),
    ("GOLD_MS", "Gold MxS"),
    ("GOLD_MP", "Gold MxB"),
    ("GOLD_SP", "Gold SxB"),
    ("TOWER_HM", "Antipode HxM"),
    ("TOWER_HS", "Antipode HxS"),
    ("TOWER_HP", "Antipode HxB"),
    ("TOWER_MS", "Antipode MxS"),
    ("TOWER_MP", "Antipode MxB"),
    ("TOWER_SP", "Antipode SxB"),
    ("TOWER_H_SKY", "High Heroes"),
    ("TOWER_M_SKY", "High Mirrors"),
    ("TOWER_S_SKY", "High Skipping Stones"),
    ("TOWER_P_SKY", "High Beamcasters"),
    ("TOWER_HM_UNDERWORLD", "Low HxM"),
    ("TOWER_HS_UNDERWORLD", "Low HxS"),
    ("TOWER_HP_UNDERWORLD", "Low HxB"),
    ("TOWER_MS_UNDERWORLD", "Low MxS"),
    ("TOWER_MP_UNDERWORLD", "Low MxB"),
    ("TOWER_SP_UNDERWORLD", "Low SxB"),
    ("ASCEND", "Ascend"),
    ("DESCEND", "Descend"),
    ("ENDGAME1", "Endgame"),
    ("ENDGAME2", "Endgame High"),
    ("ENDGAME3", "Endgame Low"),
    ("COMPLETIONIST", "Completionist"),
    ("HEROES", "Heroes"),
    ("MIRRORS", "Mirror Isles"),
    ("SKIPPING", "Skipping Stones"),
    ("PROMISE", "Beamcasters"),
];

/// An achievement's Steam name; a value Steam does not list reads in sentence case ("NEW_THING" -> "New thing").
pub fn achievement_name(name: &str) -> String {
    if let Some((_, steam)) = ACHIEVEMENT_NAMES.iter().find(|(key, _)| *key == name) {
        return steam.to_string();
    }
    let mut chars = name.chars();
    let first: String = chars.next().map(|c| c.to_string()).unwrap_or_default();
    (first + &chars.as_str().to_lowercase()).replace('_', " ")
}

/// The achievement that gives rank `rank`: an ending's or a grant_rank marker's.
pub fn rank_achievement(rank: u8) -> Option<&'static str> {
    if let Some((_, name)) = ENDINGS.iter().find(|(r, _)| *r == rank) {
        return Some(name);
    }
    MARKER_RANKS.iter().find(|(_, r, _)| *r == rank).map(|(name, _, _)| *name)
}

/// The index in ENDINGS of an ending's achievement.
pub fn ending_index(name: &str) -> Option<usize> {
    ENDINGS.iter().position(|(_, ending)| *ending == name)
}

/// Whether the status's achievement bits hold the achievement.
pub fn has_achievement(achievements: i64, name: &str) -> bool {
    match Schema::embedded().enum_value("Achievement", name) {
        Some(bit) if (0..64).contains(&bit) => ((achievements as u64) >> bit) & 1 == 1,
        _ => false,
    }
}

/// What earns an achievement the viewer can say: the levels it asks for, the tower (index), or the layer a rank
/// marker stands on.
#[derive(Debug, Clone)]
pub struct AchievementRule {
    pub text: &'static str,
    pub levels: Option<Vec<usize>>,
    pub tower: Option<usize>,
    pub layer: Option<&'static str>,
}

/// What earns each achievement the viewer can say, by achievement name, in display order.
pub fn achievement_rules(game: &Game, towers: &[TowerProgress]) -> IndexMap<String, AchievementRule> {
    let mut rules = IndexMap::new();
    for (index, level) in game.prog.levels.iter().enumerate() {
        if let Some(achievement) = &level.a {
            rules.insert(achievement.clone(), AchievementRule { text: "", levels: Some(vec![index]), tower: None, layer: None });
        }
    }
    for (index, tower) in towers.iter().enumerate() {
        rules.insert(tower_achievement(tower.t), AchievementRule { text: "Required levels solved", levels: None, tower: Some(index), layer: None });
    }
    rules.insert("ASCEND".into(), AchievementRule { text: "Rank Pusher", levels: None, tower: None, layer: Some("sky") });
    rules.insert("DESCEND".into(), AchievementRule { text: "Rank Intrepid", levels: None, tower: None, layer: Some("underworld") });
    rules.insert("COMPLETIONIST".into(), AchievementRule { text: "All levels", levels: None, tower: None, layer: None });
    rules
}

/// The game's achievements in value order (value 0 is none).
pub fn achievement_names() -> Vec<String> {
    Schema::embedded()
        .enums
        .get("Achievement")
        .map(|e| e.values.iter().filter(|(_, value)| *value > 0).map(|(name, _)| name.clone()).collect())
        .unwrap_or_default()
}
