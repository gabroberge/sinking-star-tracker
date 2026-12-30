//! The areas: which Area_Pins are activated and the area a point or a level is in.

use std::collections::HashSet;

use crate::data::{Area, AreaBox, ProgressLevel};
use crate::save::{latest_flag, History, LatestValues};

use super::game::Game;

/// An area's name as the game shows it, with the Mirror Isles named like the world.
pub fn area_name(area: &Area) -> String {
    let display = area.display.as_str();
    if let Some(rest) = display.strip_prefix("The Mirror Isles") {
        if rest.is_empty() || !rest.chars().next().unwrap().is_alphanumeric() {
            return format!("Mirror Isles{rest}");
        }
    }
    display.to_string()
}

/// Area_Pins the hero has activated: the ones a new game starts with, then the newest `activated` per pin in the
/// history.
pub fn active_pins(game: &Game, history: Option<&History>, latest: Option<&LatestValues>) -> HashSet<u32> {
    let mut pins_on: HashSet<u32> = game.prog.fog.start.pins.iter().copied().collect();
    if let Some(history) = history {
        pins_on.extend(history.pins_on.iter().copied());
    }
    for area in &game.prog.areas {
        if latest_flag(latest, area.pin, "activated", pins_on.contains(&area.pin)) {
            pins_on.insert(area.pin);
        } else {
            pins_on.remove(&area.pin);
        }
    }
    pins_on
}

fn rotate(v: [f64; 3], q: [f64; 4]) -> [f64; 3] {
    let [qx, qy, qz, qw] = q;
    let [vx, vy, vz] = v;
    let tx = 2.0 * (qy * vz - qz * vy);
    let ty = 2.0 * (qz * vx - qx * vz);
    let tz = 2.0 * (qx * vy - qy * vx);
    [vx + qw * tx + (qy * tz - qz * ty), vy + qw * ty + (qz * tx - qx * tz), vz + qw * tz + (qx * ty - qy * tx)]
}

fn box_contains(b: &AreaBox, position: [f64; 3]) -> bool {
    let mut offset = [position[0] - b.p[0], position[1] - b.p[1], position[2] - b.p[2]];
    for axis in 0..2 {
        if b.w[axis] == 0.0 {
            continue;
        }
        if offset[axis] > b.w[axis] / 2.0 {
            offset[axis] -= b.w[axis];
        } else if offset[axis] < -b.w[axis] / 2.0 {
            offset[axis] += b.w[axis];
        }
    }
    let inverse = [-b.q[0], -b.q[1], -b.q[2], b.q[3]];
    let local = rotate(offset, inverse);
    (0..3).all(|axis| {
        let scaled = if b.s[axis] != 0.0 { local[axis] / b.s[axis] } else { local[axis] };
        scaled.abs() - b.e[axis] <= 0.0
    })
}

/// The area the hero stands in: of the local_area boxes containing the point, those whose pin is activated, the
/// lowest float_parameter first.
pub fn hero_area_at(game: &Game, position: Option<[f64; 3]>, pins_on: &HashSet<u32>) -> Option<usize> {
    let position = position?;
    let mut best: Option<(usize, f64)> = None;
    for (ai, area) in game.prog.areas.iter().enumerate() {
        if !pins_on.contains(&area.pin) {
            continue;
        }
        for b in &area.boxes {
            if let Some((_, f)) = best {
                if b.f >= f {
                    continue;
                }
            }
            if box_contains(b, position) {
                best = Some((ai, b.f));
            }
        }
    }
    best.map(|(ai, _)| ai)
}

/// The area a level's entry is named by.
pub fn level_area_of(game: &Game, level: &ProgressLevel, pins_on: &HashSet<u32>) -> Option<usize> {
    let Some(overlap) = &level.overlap else { return level.area };
    let mut best: Option<(usize, f64)> = None;
    for &(area, priority) in overlap {
        if !pins_on.contains(&game.prog.areas[area].pin) {
            continue;
        }
        if best.is_none_or(|(_, p)| priority < p) {
            best = Some((area, priority));
        }
    }
    best.map(|(area, _)| area).or(level.area)
}
