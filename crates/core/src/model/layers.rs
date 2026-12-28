//! The overworld's layers (ground, sky, underworld) and its wrapping.

pub use crate::data::FOG_LAYER_KEYS;

/// The layers in the order the viewer lists them.
pub const AREA_LAYERS: [&str; 3] = ["ground", "sky", "underworld"];

/// The key of fog layer `l`, None off the map layers (the fast-travel rooms).
pub fn fog_layer_key(l: u32) -> Option<&'static str> {
    FOG_LAYER_KEYS.get(l as usize).copied()
}

/// A layer's name on the viewer: the overworld, and the High and Low layers above and below it.
pub fn layer_name(key: &str) -> String {
    match key {
        "ground" => "Overworld".to_string(),
        "sky" => "High".to_string(),
        "underworld" => "Low".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

/// The way into a layer in prose: "the way up to High", "the way down to Low".
pub fn way_to(key: &str) -> String {
    match key {
        "sky" => format!("the way up to {}", layer_name(key)),
        "underworld" => format!("the way down to {}", layer_name(key)),
        _ => format!("the way to {}", layer_name(key)),
    }
}

/// The offset `delta` on a circle of length `size`, taken the short way round: in (-size/2, size/2].
pub fn wrap_delta(delta: f64, size: f64) -> f64 {
    delta - (delta / size - 0.5).ceil() * size
}
