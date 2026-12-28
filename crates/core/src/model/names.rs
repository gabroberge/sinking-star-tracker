//! Names of Freezers, levels and voice logs in text.

use super::game::Game;

/// What stands for a level whose name is hidden, inside a sentence.
pub const HIDDEN_LEVEL_TEXT: &str = "a level";

/// What stands for a voice log's name while it is hidden.
pub const HIDDEN_LOG_NAME: &str = "Voice log";

/// A voice log's name, or HIDDEN_LOG_NAME while spoilers are hidden and the log is not heard.
pub fn voice_log_name(hide: bool, heard: bool, name: &str) -> String {
    if hide && !heard {
        return HIDDEN_LOG_NAME.to_string();
    }
    name.to_string()
}

/// A level's name, or HIDDEN_LEVEL_TEXT while its name is hidden.
pub fn level_name_text(name_hidden: &[bool], game: &Game, level: usize) -> String {
    if name_hidden[level] {
        return HIDDEN_LEVEL_TEXT.to_string();
    }
    game.prog.levels[level].n.clone()
}

/// Whether the Freezer is the doorway model.
pub fn is_doorway(game: &Game, freezer: usize) -> bool {
    game.prog.freezers[freezer].is_doorway()
}

/// "cage" or "gate".
pub fn freezer_noun(game: &Game, freezer: usize) -> &'static str {
    if is_doorway(game, freezer) {
        "gate"
    } else {
        "cage"
    }
}

/// The plural of one model: "gates" for the doorways, else "cages".
pub fn model_noun(doorway: bool) -> &'static str {
    if doorway {
        "gates"
    } else {
        "cages"
    }
}

/// "cages", "gates", or "cages and gates" when the Freezers are of both models; "cages" for none.
pub fn freezers_noun(game: &Game, indices: &[usize]) -> &'static str {
    let doorways = indices.iter().filter(|&&f| is_doorway(game, f)).count();
    if doorways == 0 {
        return model_noun(false);
    }
    if doorways == indices.len() {
        return model_noun(true);
    }
    "cages and gates"
}

/// A noun with a capital first letter, for labels: "Cage".
pub fn capitalized(noun: &str) -> String {
    let mut chars = noun.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
