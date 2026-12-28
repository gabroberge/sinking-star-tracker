//! The Freezers a level sits behind, read from the level table's needs.

use std::collections::HashSet;

use crate::data::{Freezer, Position, ProgressLevel, RouteNeed};

use super::layers::wrap_delta;

/// What the Freezers a level sits behind are worked out from.
pub struct FreezerWorld<'a> {
    pub levels: &'a [ProgressLevel],
    pub freezers: &'a [Freezer],
    /// The wrap widths for x and y; without them positions do not wrap.
    pub grid_size: Option<[f64; 2]>,
}

/// Per level, per group of its needs, per need of the group, the Freezer the need stands for; None for none.
pub type NeedFreezers = Vec<Vec<Vec<Option<usize>>>>;

/// What a save says about the levels and Freezers.
pub struct BehindState<'a> {
    /// Per level, whether the hero can reach its door.
    pub door_reached: &'a [bool],
    pub level_solved: &'a [bool],
    pub gate_open: &'a [bool],
}

fn squared_distance(world: &FreezerWorld, from: &Position, to: &Position) -> f64 {
    let mut dx = to[0] - from[0];
    let mut dy = to[1] - from[1];
    if let Some(size) = world.grid_size {
        dx = wrap_delta(dx, size[0]);
        dy = wrap_delta(dy, size[1]);
    }
    dx * dx + dy * dy
}

/// The Freezers each level opens: per level, the Freezers that list it among their openers.
fn opened_by(world: &FreezerWorld) -> Vec<Vec<usize>> {
    let mut opened = vec![Vec::new(); world.levels.len()];
    for (fi, freezer) in world.freezers.iter().enumerate() {
        for &level in &freezer.req {
            opened[level].push(fi);
        }
    }
    opened
}

/// Per level and need, the Freezer the need stands for: of the Freezers the need's level opens, the one nearest to
/// the level (wrapped distance in x and y; the lowest index on a tie). A Sign need, or a level that opens none,
/// stands for none.
pub fn need_freezers_of(world: &FreezerWorld) -> NeedFreezers {
    let opened = opened_by(world);
    world
        .levels
        .iter()
        .map(|level| {
            let groups = level.needs.as_deref().unwrap_or(&[]);
            groups
                .iter()
                .map(|group| {
                    group
                        .iter()
                        .map(|need| {
                            let RouteNeed::Level { level: needed } = need else { return None };
                            let mut nearest = None;
                            let mut nearest_squared = f64::INFINITY;
                            for &fi in &opened[*needed] {
                                let squared = squared_distance(world, &level.p, &world.freezers[fi].p);
                                if squared < nearest_squared {
                                    nearest = Some(fi);
                                    nearest_squared = squared;
                                }
                            }
                            nearest
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// A closed Freezer that an unmet need stands for, and the level that need asks for.
#[derive(Debug, Clone, Copy)]
struct ClosedGate {
    freezer: usize,
    opener: usize,
}

#[derive(Debug, Clone, Default)]
struct UnmetNeeds {
    gates: Vec<ClosedGate>,
    levels: Vec<usize>,
}

fn compute_unmet_needs(world: &FreezerWorld, choice: &NeedFreezers, state: &BehindState, level: usize) -> UnmetNeeds {
    let mut unmet = UnmetNeeds::default();
    let groups = world.levels[level].needs.as_deref().unwrap_or(&[]);
    for (group_index, group) in groups.iter().enumerate() {
        let met = group.iter().any(|need| matches!(need, RouteNeed::Level { level } if state.level_solved[*level]));
        if met {
            continue;
        }
        for (need_index, need) in group.iter().enumerate() {
            let RouteNeed::Level { level: needed } = need else { continue };
            if let Some(fi) = choice[level][group_index][need_index] {
                if !state.gate_open[fi] {
                    unmet.gates.push(ClosedGate { freezer: fi, opener: *needed });
                }
            }
            if !state.door_reached[*needed] {
                unmet.levels.push(*needed);
            }
        }
    }
    unmet
}

struct UnmetCache<'a> {
    world: &'a FreezerWorld<'a>,
    choice: &'a NeedFreezers,
    state: &'a BehindState<'a>,
    cache: Vec<Option<UnmetNeeds>>,
}

impl UnmetCache<'_> {
    fn of(&mut self, level: usize) -> &UnmetNeeds {
        if self.cache[level].is_none() {
            self.cache[level] = Some(compute_unmet_needs(self.world, self.choice, self.state, level));
        }
        self.cache[level].as_ref().unwrap()
    }
}

/// Per level not reached, the closed Freezers its own unmet needs stand for, ascending: what opening a Freezer
/// leads the hero into next.
pub fn direct_gates_of(world: &FreezerWorld, choice: &NeedFreezers, state: &BehindState) -> Vec<Vec<usize>> {
    let mut unmet = UnmetCache { world, choice, state, cache: vec![None; world.levels.len()] };
    (0..world.levels.len())
        .map(|level| {
            if state.door_reached[level] {
                return Vec::new();
            }
            let gates: HashSet<usize> = unmet.of(level).gates.iter().map(|gate| gate.freezer).collect();
            let mut sorted: Vec<usize> = gates.into_iter().collect();
            sorted.sort_unstable();
            sorted
        })
        .collect()
}

/// Per level not reached, the closed Freezers the hero can act on next, ascending: the walk back along its unmet
/// needs through unreached levels keeps the closed Freezers whose opener level is reached. When there are none,
/// the closed Freezers the walk meets first.
pub fn gates_behind_of(world: &FreezerWorld, choice: &NeedFreezers, state: &BehindState) -> Vec<Vec<usize>> {
    let mut unmet = UnmetCache { world, choice, state, cache: vec![None; world.levels.len()] };
    (0..world.levels.len())
        .map(|start| {
            if state.door_reached[start] {
                return Vec::new();
            }
            let mut frontier: HashSet<usize> = HashSet::new();
            let mut nearest: Option<HashSet<usize>> = None;
            let mut seen: HashSet<usize> = HashSet::from([start]);
            let mut layer = vec![start];
            while !layer.is_empty() {
                let mut layer_gates: HashSet<usize> = HashSet::new();
                let mut next = Vec::new();
                for &level in &layer {
                    let needs = unmet.of(level).clone();
                    for gate in &needs.gates {
                        layer_gates.insert(gate.freezer);
                        if state.door_reached[gate.opener] {
                            frontier.insert(gate.freezer);
                        }
                    }
                    for &needed in &needs.levels {
                        if seen.insert(needed) {
                            next.push(needed);
                        }
                    }
                }
                if nearest.is_none() && !layer_gates.is_empty() {
                    nearest = Some(layer_gates);
                }
                layer = next;
            }
            let kept = if !frontier.is_empty() { frontier } else { nearest.unwrap_or_default() };
            let mut sorted: Vec<usize> = kept.into_iter().collect();
            sorted.sort_unstable();
            sorted
        })
        .collect()
}
