//! `<level>.history`: the undo history with its entity diffs, ocean changes and hero positions.

use std::collections::HashMap;

use thiserror::Error;

use crate::bytes::{ReadError, Reader};

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("{reason} ({version}, {where_} at byte {start})")]
    Stopped { reason: String, version: String, where_: String, start: usize },
    #[error(transparent)]
    Read(#[from] ReadError),
}

/// Why a record could not be read.
#[derive(Debug, Error)]
enum RecordError {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error("unknown undo action type {kind} at byte {at}")]
    UnknownAction { kind: u8, at: usize },
    #[error("{0} bytes left after the trailer")]
    BytesLeft(usize),
}

/// A hero position in whole world units.
pub type HeroPosition = [i32; 3];

/// An entity diff (type 1) or CREATION_OR_DESTRUCTION record (type 2) of entity `pid`.
#[derive(Debug, Clone)]
pub struct EntityAction {
    pub kind: u8,
    pub pid: u32,
    pub etype: usize,
    pub blob: Vec<u8>,
    pub key: i64,
    /// Set on a type 2 record: 1 when the record destroyed the entity.
    pub destroyed: bool,
    pub start: bool,
}

/// An OCEAN_CHANGE undo action: square `index` of Ocean_Map `pid` changed from `old` to `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OceanChange {
    pub pid: u32,
    pub index: u32,
    pub old: u8,
    pub new: u8,
    pub key: i64,
    pub start: bool,
}

#[derive(Debug, Clone)]
pub enum UndoAction {
    Entity(EntityAction),
    Ocean(OceanChange),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryType {
    pub name: String,
    pub version: usize,
}

/// A parsed history: the entity types, every kept action and the hero.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub version: u32,
    pub types: Vec<HistoryType>,
    pub actions: Vec<UndoAction>,
    pub hero: Option<HeroPosition>,
    pub hero_key: i64,
    /// Every position a kept record shows the hero at.
    pub heroes: HashMap<HeroPosition, ()>,
    /// [record key, position, level-start record] per record.
    pub hero_at: Vec<(i64, HeroPosition, bool)>,
    /// The number of records read whole.
    pub records: usize,
    /// Where the file stopped parsing.
    pub error: Option<String>,
    /// Region states per fog entity pid (the demo save's).
    pub fog_states: HashMap<u32, Vec<u8>>,
    /// The Area_Pins on at the start (the demo save's).
    pub pins_on: Vec<u32>,
    pub demo: bool,
}

const HISTORY_VERSIONS: [u32; 3] = [70, 72, 73];

impl History {
    pub fn type_name(&self, etype: usize) -> Option<&str> {
        self.types.get(etype).map(|t| t.name.as_str())
    }
}

// One undo record: a fixed header, move transactions, lily groups, then undo actions. A record is
// applied to `history` only once it has been read whole.
fn read_undo_actions(reader: &mut Reader, history: &mut History, start: bool, mip_level: i64) -> Result<(), RecordError> {
    let first_move = reader.n64()? as i64;
    let span = reader.u32()? as i64;
    reader.skip(20)?; // active guy, flags, time
    let hero: HeroPosition = [reader.s32()?, reader.s32()?, reader.s32()?];
    let key = if start { 0 } else { (first_move + span) * 16 + mip_level };
    let mut actions: Vec<UndoAction> = Vec::new();

    let transactions = reader.u32()?;
    for _ in 0..transactions {
        let transaction_version = reader.u16()?;
        reader.skip(32 + if transaction_version >= 3 { 1 } else { 0 })?;
        let moves = reader.n64()?;
        for _ in 0..moves {
            reader.skip(147)?;
            let charm_moves = reader.n64()?;
            reader.skip(80 * charm_moves)?;
        }
    }

    // lily groups: a signed count byte, so one of 128 or more reads none
    let lily_groups = reader.s8()?;
    for _ in 0..lily_groups.max(0) {
        reader.skip(5)?;
        let a = reader.u32()? as usize;
        reader.skip(12 * a)?;
        let b = reader.u32()? as usize;
        reader.skip(16 * b)?;
    }

    let action_count = reader.u32()?;
    for _ in 0..action_count {
        let action_start = reader.position;
        let kind = reader.u8()?;
        match kind {
            1 | 2 => {
                let pid = reader.u32()?;
                let etype = reader.n64()?;
                let len = reader.n64()?;
                let blob = reader.bytes(len)?.to_vec();
                let destroyed = if kind == 2 { reader.u8()? == 1 } else { false };
                actions.push(UndoAction::Entity(EntityAction { kind, pid, etype, blob, key, destroyed, start }));
            }
            3 => {
                let pid = reader.u32()?;
                let index = reader.u32()?;
                let old = reader.u8()?;
                let new = reader.u8()?;
                actions.push(UndoAction::Ocean(OceanChange { pid, index, old, new, key, start }));
            }
            4 => {
                reader.skip(9)?; // scrape change
            }
            other => return Err(RecordError::UnknownAction { kind: other, at: action_start }),
        }
    }

    if span != 0 && (hero[0] != 0 || hero[1] != 0 || hero[2] != 0) {
        history.heroes.insert(hero, ());
        history.hero_at.push((key, hero, start));
        if history.hero_key < key {
            history.hero = Some(hero);
            history.hero_key = key;
        }
    }

    history.actions.extend(actions);
    history.records += 1;
    Ok(())
}

/// A file that stops parsing keeps the records read before the bad one; `error` says where it
/// stopped and `records` counts the records read whole.
pub fn parse_history(buffer: &[u8]) -> Result<History, HistoryError> {
    let mut reader = Reader::new(buffer);
    let mut history = History { version: reader.u32()?, hero_key: -1, ..Default::default() };

    let mut version_tag = format!("v{}", history.version);
    if !HISTORY_VERSIONS.contains(&history.version) {
        version_tag.push_str(", which the game does not load");
    }
    reader.skip(12)?; // level data version, base entity version

    let type_count = reader.n64()?;
    for _ in 0..type_count {
        let name = reader.str64()?;
        let version = reader.n64()?;
        history.types.push(HistoryType { name, version });
    }

    reader.skip(24)?; // move counters
    let mip_levels = reader.u8()?;

    let mut where_ = String::new();
    let mut start = 0usize;

    let result: Result<(), RecordError> = (|| {
        for mip_level in 0..mip_levels {
            where_ = format!("mip level {mip_level} header");
            start = reader.position;
            reader.skip(14)?;
            let record_count = reader.n64()?;
            for i in 0..record_count {
                where_ = format!("mip level {mip_level} record {} of {record_count}", i + 1);
                start = reader.position;
                read_undo_actions(&mut reader, &mut history, false, mip_level as i64)?;
            }
        }
        where_ = "the level-start record".to_string();
        start = reader.position;
        read_undo_actions(&mut reader, &mut history, true, 0)?;
        where_ = "the trailer".to_string();
        start = reader.position;
        reader.skip(16)?; // active hero, next pid serials
        if reader.left() > 0 {
            return Err(RecordError::BytesLeft(reader.left()));
        }
        Ok(())
    })();

    if let Err(caught) = result {
        let reason = caught.to_string();
        let mut message = format!("{reason} ({version_tag}, {where_} at byte {start})");
        if history.records == 0 {
            return Err(HistoryError::Stopped { reason, version: version_tag, where_, start });
        }
        if where_ != "the trailer" {
            message.push_str("; kept the records before it");
        }
        history.error = Some(message);
    }

    Ok(history)
}
