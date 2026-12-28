//! The totals the viewer shows: treasures, Freezers, signs, pads, voice logs, map scrolls and Area_Pins, each over the
//! things not under fog or already found.

use std::collections::{HashMap, HashSet};

use crate::data::{AreaPinRow, GoldRoom, Position, TreasureDisplay, ViewGiver, VoiceLog};
use crate::save::{latest_any_nonzero, latest_flag};

use super::game::Game;
use super::layers::{fog_layer_key, layer_name, AREA_LAYERS};
use super::names::is_doorway;
use super::progress::BaseProgress;
use super::unlocking::SignState;

/// Found and total.
pub type FoundOfTotal = (usize, usize);

/// A thing a total counts: its layer key (None off the map layers) and whether it is found.
pub type LayerMark = (Option<String>, bool);

/// The kinds of thing the totals count, in the sidebar's order.
pub const TOTAL_KINDS: [&str; 10] = ["treasures", "pods", "doorways", "signs", "tps", "towerPads", "minorPads", "logs", "maps", "pins"];

/// Per total, the things it counts, by kind.
#[derive(Debug, Clone, Default)]
pub struct TotalsMarks {
    pub treasures: Vec<LayerMark>,
    pub pods: Vec<LayerMark>,
    pub doorways: Vec<LayerMark>,
    pub signs: Vec<LayerMark>,
    pub tps: Vec<LayerMark>,
    pub tower_pads: Vec<LayerMark>,
    pub minor_pads: Vec<LayerMark>,
    pub logs: Vec<LayerMark>,
    pub maps: Vec<LayerMark>,
    pub pins: Vec<LayerMark>,
}

impl TotalsMarks {
    pub fn of(&self, kind: &str) -> &[LayerMark] {
        match kind {
            "treasures" => &self.treasures,
            "pods" => &self.pods,
            "doorways" => &self.doorways,
            "signs" => &self.signs,
            "tps" => &self.tps,
            "towerPads" => &self.tower_pads,
            "minorPads" => &self.minor_pads,
            "logs" => &self.logs,
            "maps" => &self.maps,
            "pins" => &self.pins,
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TotalsStats {
    pub treasures: FoundOfTotal,
    pub pods: FoundOfTotal,
    pub doorways: FoundOfTotal,
    pub signs: FoundOfTotal,
    pub signs_ready: usize,
    pub tps: FoundOfTotal,
    pub tower_pads: FoundOfTotal,
    pub minor_pads: FoundOfTotal,
    pub logs: FoundOfTotal,
    pub maps: FoundOfTotal,
    pub pins: FoundOfTotal,
    /// Per kind, "Ground 70 / 90 · Sky 17 / 35".
    pub by: HashMap<String, String>,
}

impl TotalsStats {
    pub fn of(&self, kind: &str) -> FoundOfTotal {
        match kind {
            "treasures" => self.treasures,
            "pods" => self.pods,
            "doorways" => self.doorways,
            "signs" => self.signs,
            "tps" => self.tps,
            "towerPads" => self.tower_pads,
            "minorPads" => self.minor_pads,
            "logs" => self.logs,
            "maps" => self.maps,
            "pins" => self.pins,
            _ => (0, 0),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TreasureTotals {
    pub plinths: Vec<TreasureDisplay>,
    pub total: usize,
    pub got: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Totals {
    /// Per teleporter, whether it or its target is discovered.
    pub pad_disc: Vec<bool>,
    pub gates: Vec<usize>,
    pub pads: Vec<usize>,
    /// The MINOR world pads that are neither a tower's nor a gold room's, not under fog or discovered.
    pub minor_pads: Vec<usize>,
    pub rooms: Vec<GoldRoom>,
    pub treasures: TreasureTotals,
    pub stats: TotalsStats,
    pub marks: TotalsMarks,
    /// The layers of the shown signs whose rule holds and are not read yet.
    pub ready_sign_layers: Vec<Option<String>>,
    pub logs: Vec<usize>,
    pub maps: Vec<usize>,
    pub pins: Vec<AreaPinRow>,
    /// Per voice log, whether it is heard.
    pub heard: Vec<bool>,
    /// Per map scroll, whether it is taken.
    pub taken: Vec<bool>,
}

/// "Ground 70 / 90 · Sky 17 / 35" per total, over the layers the fog has uncovered (`known`, None when nothing is
/// hidden), the things off the map layers as Elsewhere.
pub fn layer_split(list: &[LayerMark], known: Option<&[String]>) -> String {
    let mut parts = Vec::new();
    for layer in AREA_LAYERS.iter().chain(std::iter::once(&"other")) {
        let things: Vec<&LayerMark> = list.iter().filter(|(thing_layer, _)| thing_layer.as_deref().unwrap_or("other") == *layer).collect();
        if things.is_empty() {
            continue;
        }
        if let Some(known) = known {
            if *layer != "other" && !known.iter().any(|k| k == layer) {
                continue;
            }
        }
        let found = things.iter().filter(|(_, f)| *f).count();
        let name = if *layer == "other" { "Elsewhere".to_string() } else { layer_name(layer) };
        parts.push(format!("{name} {found} / {}", things.len()));
    }
    parts.join(" · ")
}

/// Found and total of the things.
pub fn count_of(list: &[LayerMark]) -> FoundOfTotal {
    (list.iter().filter(|(_, f)| *f).count(), list.len())
}

/// What the totals are worked out under.
pub struct TotalsInput<'a> {
    pub treasure_flags: u32,
    pub progress: &'a BaseProgress,
    pub hide: bool,
    /// Whether a thing at a position on a layer (None for none) is not under fog.
    pub shown_at: &'a dyn Fn(Option<&str>, &Position) -> bool,
    pub known: Option<&'a [String]>,
    pub tower_hidden: &'a [bool],
    pub pins_on: &'a HashSet<u32>,
}

pub fn heard_of(progress: &BaseProgress, log: &VoiceLog) -> bool {
    latest_flag(progress.lt.as_deref(), log.pid, "played", log.d == Some(1))
}

pub fn taken_of(progress: &BaseProgress, giver: &ViewGiver) -> bool {
    latest_any_nonzero(progress.lt.as_deref(), giver.pid, "activation_order")
}

/// The totals the viewer shows.
pub fn totals_of(game: &Game, input: &TotalsInput) -> Totals {
    let prog = &game.prog;
    let progress = input.progress;
    let shown_at = input.shown_at;
    let teleporters = &prog.teleporters;
    let layer_key = |l: u32| fog_layer_key(l).map(str::to_string);
    let teleporter_index: HashMap<u32, usize> = teleporters.iter().enumerate().map(|(i, t)| (t.pid, i)).collect();
    let pad_disc: Vec<bool> = (0..teleporters.len())
        .map(|i| {
            if progress.tst[i].disc {
                return true;
            }
            teleporter_index.get(&teleporters[i].target).is_some_and(|&target| progress.tst[target].disc)
        })
        .collect();

    let gates: Vec<usize> = (0..prog.freezers.len())
        .filter(|&fi| {
            let freezer = &prog.freezers[fi];
            !freezer.is_judge() && shown_at(fog_layer_key(freezer.l), &freezer.p)
        })
        .collect();

    let pads: Vec<usize> = (0..teleporters.len())
        .filter(|&i| {
            let t = &teleporters[i];
            if !t.is_major() || fog_layer_key(t.l).is_none() {
                return false;
            }
            pad_disc[i] || shown_at(fog_layer_key(t.l), &t.p)
        })
        .collect();

    let tower_pad_set: HashSet<usize> = progress.towers.iter().filter_map(|t| t.pad).collect();
    let minor_pads: Vec<usize> = (0..teleporters.len())
        .filter(|&i| {
            let t = &teleporters[i];
            let Some(layer) = fog_layer_key(t.l) else { return false };
            if t.is_major() || t.is_gold() || tower_pad_set.contains(&i) {
                return false;
            }
            progress.tst[i].disc || shown_at(Some(layer), &t.p)
        })
        .collect();

    let rooms: Vec<GoldRoom> = prog
        .gold_rooms
        .iter()
        .filter(|room| {
            let Some(endpoint) = teleporters.get(room.endpoint) else { return false };
            fog_layer_key(endpoint.l).is_some() && (progress.tst[room.endpoint].disc || !input.hide)
        })
        .cloned()
        .collect();

    let got_count = input.treasure_flags.count_ones() as usize;
    let plinths: Vec<TreasureDisplay> = prog
        .treasure_displays
        .iter()
        .filter(|display| display.i < got_count || shown_at(Some(game.map_layer_of(display.p[2])), &display.p))
        .cloned()
        .collect();
    let treasures = TreasureTotals { total: plinths.len(), got: plinths.iter().filter(|d| d.i < got_count).count(), plinths };

    let pods: Vec<usize> = gates.iter().copied().filter(|&fi| !is_doorway(game, fi)).collect();
    let doorways: Vec<usize> = gates.iter().copied().filter(|&fi| is_doorway(game, fi)).collect();

    let all_signs = &prog.signs;
    let signs: Vec<usize> = (0..all_signs.len()).filter(|&i| !all_signs[i].is_status() && shown_at(fog_layer_key(all_signs[i].l), &all_signs[i].p)).collect();

    let heard: Vec<bool> = prog.voice_logs.iter().map(|log| heard_of(progress, log)).collect();
    let taken: Vec<bool> = prog.view_givers.iter().map(|giver| taken_of(progress, giver)).collect();

    let logs: Vec<usize> = (0..prog.voice_logs.len())
        .filter(|&i| {
            if heard[i] {
                return true;
            }
            let log = &prog.voice_logs[i];
            match fog_layer_key(log.l) {
                Some(layer) => shown_at(Some(layer), &log.p),
                None => !input.hide,
            }
        })
        .collect();

    let maps: Vec<usize> = (0..prog.view_givers.len())
        .filter(|&i| {
            let giver = &prog.view_givers[i];
            taken[i] || shown_at(fog_layer_key(giver.l), &giver.p)
        })
        .collect();

    let pin_on = |pin: &AreaPinRow| input.pins_on.contains(&pin.0);
    let pin_layer = |pin: &AreaPinRow| game.map_layer_of(pin.3 as f64).to_string();
    let pins: Vec<AreaPinRow> = prog
        .world
        .area_pins
        .iter()
        .filter(|pin| pin_on(pin) || shown_at(Some(&pin_layer(pin)), &[pin.1 as f64, pin.2 as f64, pin.3 as f64]))
        .copied()
        .collect();

    let pad_towers: Vec<usize> = (0..progress.towers.len()).filter(|&ti| progress.towers[ti].pad.is_some() && !input.tower_hidden.get(ti).copied().unwrap_or(false)).collect();
    let freezer_marks = |indices: &[usize]| -> Vec<LayerMark> { indices.iter().map(|&fi| (layer_key(prog.freezers[fi].l), progress.gate_open[fi])).collect() };
    let sign_state = |si: usize| progress.sign_state(&all_signs[si]);

    let mut tower_pads: Vec<LayerMark> = pad_towers
        .iter()
        .map(|&ti| {
            let pad = progress.towers[ti].pad.unwrap();
            (layer_key(teleporters[pad].l), pad_disc[pad])
        })
        .collect();
    tower_pads.extend(rooms.iter().map(|room| (layer_key(teleporters[room.endpoint].l), progress.tst[room.endpoint].disc)));

    let marks = TotalsMarks {
        treasures: treasures.plinths.iter().map(|d| (Some(game.map_layer_of(d.p[2]).to_string()), d.i < got_count)).collect(),
        pods: freezer_marks(&pods),
        doorways: freezer_marks(&doorways),
        signs: signs.iter().map(|&i| (layer_key(all_signs[i].l), sign_state(i) == SignState::Read)).collect(),
        tps: pads.iter().map(|&i| (layer_key(teleporters[i].l), pad_disc[i])).collect(),
        tower_pads,
        minor_pads: minor_pads.iter().map(|&i| (layer_key(teleporters[i].l), progress.tst[i].disc)).collect(),
        logs: logs.iter().map(|&i| (layer_key(prog.voice_logs[i].l), heard[i])).collect(),
        maps: maps.iter().map(|&i| (layer_key(prog.view_givers[i].l), taken[i])).collect(),
        pins: pins.iter().map(|pin| (Some(pin_layer(pin)), pin_on(pin))).collect(),
    };
    let ready_sign_layers: Vec<Option<String>> = signs.iter().copied().filter(|&i| sign_state(i) == SignState::Ready).map(|i| layer_key(all_signs[i].l)).collect();

    let mut by = HashMap::new();
    for kind in TOTAL_KINDS {
        by.insert(kind.to_string(), layer_split(marks.of(kind), input.known));
    }
    let stats = TotalsStats {
        treasures: (treasures.got, treasures.total),
        pods: count_of(&marks.pods),
        doorways: count_of(&marks.doorways),
        signs: count_of(&marks.signs),
        signs_ready: ready_sign_layers.len(),
        tps: count_of(&marks.tps),
        tower_pads: count_of(&marks.tower_pads),
        minor_pads: count_of(&marks.minor_pads),
        logs: count_of(&marks.logs),
        maps: count_of(&marks.maps),
        pins: count_of(&marks.pins),
        by,
    };

    Totals { pad_disc, gates, pads, minor_pads, rooms, treasures, stats, marks, ready_sign_layers, logs, maps, pins, heard, taken }
}
