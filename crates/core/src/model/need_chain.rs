//! The chain of table needs behind a level or Freezer, followed back to the middle of the map or to where the table
//! stops.

use std::collections::{HashMap, HashSet};

use crate::data::{Position, RouteNeed};

use super::game::Game;
use super::route_needs::{need_met, NeedsView};

/// A level (by index) or a position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChainEnd {
    Level(usize),
    At(Position),
}

/// What a chain is followed back from.
#[derive(Debug, Clone, Copy)]
pub enum ChainTarget {
    Level(usize),
    Freezer(usize),
    Sign(usize),
}

/// What the chain is built over: the pad each map layer's lines start from and what fog shows.
pub struct ChainWorld<'a> {
    pub hubs: HashMap<String, Position>,
    pub shown: &'a dyn Fn(&RouteNeed) -> bool,
    pub tower_shown: &'a dyn Fn(usize) -> bool,
    pub drop_shown: &'a dyn Fn(&Position) -> bool,
    /// Follows every option of a group of alternatives, not the one the save meets.
    pub all_options: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ChainEdge {
    pub from: ChainEnd,
    pub to: ChainEnd,
    pub met: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum ChainStop {
    Unknown(usize),
    Cycle(usize),
    Sign(usize),
    Freezer(usize),
}

#[derive(Debug, Clone, Default)]
pub struct NeedChain {
    pub edges: Vec<ChainEdge>,
    pub stops: Vec<ChainStop>,
    pub levels: Vec<usize>,
    pub freezers: Vec<usize>,
    pub signs: Vec<usize>,
    pub drops: Vec<Position>,
}

struct Follow<'a> {
    game: &'a Game,
    world: &'a ChainWorld<'a>,
    view: &'a NeedsView,
    chain: NeedChain,
    path: HashSet<usize>,
    levels_done: HashSet<usize>,
    freezers_done: HashSet<usize>,
}

impl Follow<'_> {
    fn option_of<'n>(&self, options: &'n [RouteNeed]) -> &'n RouteNeed {
        let shown: Vec<&RouteNeed> = options.iter().filter(|need| (self.world.shown)(need)).collect();
        shown.iter().copied().find(|need| need_met(self.game, need, self.view)).or_else(|| shown.first().copied()).unwrap_or(&options[0])
    }

    fn options_of<'n>(&self, options: &'n [RouteNeed]) -> Vec<&'n RouteNeed> {
        if self.world.all_options {
            return options.iter().collect();
        }
        vec![self.option_of(options)]
    }

    fn end_layer(&self, end: ChainEnd) -> String {
        match end {
            ChainEnd::Level(level) => self.game.map_layer_of(self.game.prog.levels[level].p[2]).to_string(),
            ChainEnd::At(p) => self.game.map_layer_of(p[2]).to_string(),
        }
    }

    // whether the line ended at a hub
    fn add_line(&mut self, from: ChainEnd, to: ChainEnd, met: bool) -> bool {
        let end = match to {
            ChainEnd::Level(level) => self.game.prog.levels[level].drop.map(ChainEnd::At).unwrap_or(to),
            other => other,
        };
        let from_layer = self.end_layer(from);
        let to_layer = self.end_layer(end);
        let from_hub = self.world.hubs.get(&from_layer).copied();
        let to_hub = self.world.hubs.get(&to_layer).copied();
        let (Some(from_hub), Some(to_hub)) = (from_hub, to_hub) else {
            self.chain.edges.push(ChainEdge { from, to: end, met });
            return false;
        };
        if from_layer == to_layer {
            self.chain.edges.push(ChainEdge { from, to: end, met });
            return false;
        }
        if to_layer != "ground" {
            self.chain.edges.push(ChainEdge { from: ChainEnd::At(to_hub), to: end, met });
            return true;
        }
        self.chain.edges.push(ChainEdge { from, to: ChainEnd::At(from_hub), met });
        self.chain.edges.push(ChainEdge { from: ChainEnd::At(to_hub), to: end, met });
        false
    }

    fn follow_need(&mut self, need: &RouteNeed, to: ChainEnd) {
        if !(self.world.shown)(need) {
            return;
        }
        let met = need_met(self.game, need, self.view);
        match need {
            RouteNeed::Level { level } => {
                if self.add_line(ChainEnd::Level(*level), to, met) {
                    return;
                }
                if met {
                    if !self.chain.levels.contains(level) {
                        self.chain.levels.push(*level);
                    }
                } else if self.path.contains(level) {
                    self.chain.stops.push(ChainStop::Cycle(*level));
                } else {
                    self.follow_level(*level);
                }
            }
            RouteNeed::Sign { sign } => {
                let at_hub = self.add_line(ChainEnd::At(self.game.prog.signs[*sign].p), to, met);
                if !at_hub && !met {
                    self.follow_sign(*sign);
                }
            }
        }
    }

    fn follow_all(&mut self, needs: &[RouteNeed], any_one: bool, to: ChainEnd) {
        let followed: Vec<RouteNeed> = if any_one && needs.len() > 1 { self.options_of(needs).into_iter().cloned().collect() } else { needs.to_vec() };
        for need in &followed {
            self.follow_need(need, to);
        }
    }

    fn follow_sign(&mut self, sign_index: usize) {
        if self.chain.signs.contains(&sign_index) {
            return;
        }
        self.chain.signs.push(sign_index);
        let sign = &self.game.prog.signs[sign_index];
        let towers: Vec<usize> = if let Some(tower) = sign.tower {
            vec![tower]
        } else if sign.gold.is_some_and(|g| g != 0) {
            self.game.prog.gold_rooms.iter().map(|room| room.tower).collect()
        } else {
            Vec::new()
        };
        if towers.is_empty() {
            self.chain.stops.push(ChainStop::Sign(sign_index));
            return;
        }
        let sign_p = sign.p;
        for tower in towers {
            if !(self.world.tower_shown)(tower) {
                continue;
            }
            let tower_at = self.game.prog.towers[tower].p;
            if self.add_line(ChainEnd::At(tower_at), ChainEnd::At(sign_p), false) {
                continue;
            }
            let layer = self.end_layer(ChainEnd::At(tower_at));
            if let Some(hub) = self.world.hubs.get(&layer).copied() {
                self.chain.edges.push(ChainEdge { from: ChainEnd::At(hub), to: ChainEnd::At(tower_at), met: true });
            }
        }
    }

    fn follow_level(&mut self, level_index: usize) {
        if self.levels_done.contains(&level_index) {
            return;
        }
        self.levels_done.insert(level_index);
        self.chain.levels.push(level_index);
        let level = &self.game.prog.levels[level_index];
        if let Some(drop) = level.drop {
            if !(self.world.drop_shown)(&drop) {
                return;
            }
            self.chain.drops.push(drop);
        }
        self.path.insert(level_index);
        match &level.needs {
            None => {
                if level.req.is_empty() || level.is_enabled() {
                    self.chain.stops.push(ChainStop::Unknown(level_index));
                } else {
                    let unlockers: Vec<RouteNeed> = level.req.iter().map(|&required| RouteNeed::Level { level: required }).collect();
                    self.follow_all(&unlockers, level.is_or(), ChainEnd::Level(level_index));
                }
            }
            Some(needs) if needs.is_empty() => {
                let layer = self.end_layer(ChainEnd::Level(level_index));
                if let Some(hub) = self.world.hubs.get(&layer).copied() {
                    self.chain.edges.push(ChainEdge { from: ChainEnd::At(hub), to: ChainEnd::Level(level_index), met: true });
                }
            }
            Some(needs) => {
                for group in needs {
                    if group.is_empty() {
                        self.chain.stops.push(ChainStop::Unknown(level_index));
                        continue;
                    }
                    let options: Vec<RouteNeed> = self.options_of(group).into_iter().cloned().collect();
                    for need in &options {
                        self.follow_need(need, ChainEnd::Level(level_index));
                    }
                }
            }
        }
        self.path.remove(&level_index);
    }

    fn follow_freezer(&mut self, freezer_index: usize) {
        if self.freezers_done.contains(&freezer_index) {
            return;
        }
        self.freezers_done.insert(freezer_index);
        self.chain.freezers.push(freezer_index);
        let freezer = &self.game.prog.freezers[freezer_index];
        let mut options: Vec<RouteNeed> = freezer.req.iter().map(|&level| RouteNeed::Level { level }).collect();
        for freezer_sign in freezer.signs.as_deref().unwrap_or(&[]) {
            if let Some(&sign) = self.game.sign_index.get(&freezer_sign.pid) {
                options.push(RouteNeed::Sign { sign });
            }
        }
        if options.is_empty() {
            self.chain.stops.push(ChainStop::Freezer(freezer_index));
            return;
        }
        let p = freezer.p;
        self.follow_all(&options, freezer.is_or(), ChainEnd::At(p));
    }
}

/// Follows the needs of a level back, level by level and through a Freezer's openers, until an entry with no needs,
/// which a line joins to its layer's hub.
pub fn need_chain(game: &Game, world: &ChainWorld, view: &NeedsView, targets: &[ChainTarget]) -> NeedChain {
    let mut follow = Follow { game, world, view, chain: NeedChain::default(), path: HashSet::new(), levels_done: HashSet::new(), freezers_done: HashSet::new() };
    for target in targets {
        match *target {
            ChainTarget::Level(level) => follow.follow_level(level),
            ChainTarget::Freezer(freezer) => follow.follow_freezer(freezer),
            ChainTarget::Sign(sign) => follow.follow_sign(sign),
        }
    }
    follow.chain
}
