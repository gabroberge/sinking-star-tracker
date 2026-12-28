//! Reader for the game's level archive and the entities in it: decodes entity blobs into named fields with enum names, flag lists and
//! entity references, and fills in type defaults.

use std::sync::{Arc, Mutex};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use thiserror::Error;

use super::archive::{Archive, ArchiveError};
use crate::bytes::{ReadError, Reader};
use crate::schema::{at_version, Schema, SchemaField};

#[derive(Debug, Error)]
pub enum PackageError {
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error("{level}: {source}")]
    Read { level: String, source: ReadError },
    #[error("bad entities chunk in {0}")]
    BadChunk(String),
    #[error("entities chunk version {version} in {level} has no type table (expected 7 or later)")]
    OldChunk { level: String, version: u16 },
    #[error("{0} trailing bytes in {1}")]
    Trailing(usize, String),
    #[error("no schema for entity type {0}")]
    NoSchema(String),
    #[error("field index {index} out of range in {type_name}")]
    FieldIndex { index: usize, type_name: String },
    #[error("bad terminator after {field} in {type_name}")]
    Terminator { field: String, type_name: String },
    #[error("blob read error in {type_name}: {source}")]
    Blob { type_name: String, source: ReadError },
    #[error("{0}")]
    Other(String),
}

/// A decoded field value: a number, a 64-bit integer beyond the safe integers, a boolean, a string
/// (also a flag or enum name, or the hex of an unknown type), a reference to another entity (a non-zero
/// id of an id field), or a list (an array field, the names of the flags set, `[]f32` floats).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Num(f64),
    Big(i128),
    Bool(bool),
    Str(String),
    Ref(u32),
    List(Vec<Value>),
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Big(b) => Some(*b as f64),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Ref(p) => Some(*p as f64),
            _ => None,
        }
    }

    pub fn as_i128(&self) -> Option<i128> {
        match self {
            Value::Num(n) => Some(*n as i128),
            Value::Big(b) => Some(*b),
            Value::Bool(b) => Some(*b as i128),
            Value::Ref(p) => Some(*p as i128),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// JavaScript truthiness: zero, false and the empty string are false; a list always counts as true.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Big(b) => *b != 0,
            Value::Bool(b) => *b,
            Value::Str(s) => !s.is_empty(),
            Value::Ref(_) => true,
            Value::List(_) => true,
        }
    }
}

/// Decoded entity fields by name; base fields are `base.<name>`.
pub type Fields = HashMap<String, Value>;

pub fn get_f64(fields: &Fields, key: &str, fallback: f64) -> f64 {
    match fields.get(key) {
        Some(value) => value.as_f64().unwrap_or(fallback),
        None => fallback,
    }
}

pub fn get_str(fields: &Fields, key: &str, fallback: &str) -> String {
    match fields.get(key) {
        Some(Value::Str(s)) => s.clone(),
        _ => fallback.to_string(),
    }
}

/// The field's truthiness, false when missing.
pub fn is_truthy(value: Option<&Value>) -> bool {
    value.map(Value::truthy).unwrap_or(false)
}

pub fn truthy(fields: &Fields, key: &str) -> bool {
    is_truthy(fields.get(key))
}

/// The entity id an id field names: the pid of a reference, a plain number, 0 for none.
pub fn ref_of(value: Option<&Value>) -> u32 {
    match value {
        Some(Value::Ref(pid)) => *pid,
        Some(Value::Num(n)) => *n as u32,
        Some(Value::Big(b)) => *b as u32,
        _ => 0,
    }
}

/// A field's list of enum flag names (empty when the field is missing or holds no flags).
pub fn flags_of(fields: &Fields, key: &str) -> Vec<String> {
    match fields.get(key) {
        Some(Value::List(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

pub fn has_flag(fields: &Fields, key: &str, flag: &str) -> bool {
    match fields.get(key) {
        Some(Value::List(items)) => items.iter().any(|item| item.as_str() == Some(flag)),
        _ => false,
    }
}

/// The x, y and z fields under a prefix, each with its own fallback.
pub fn vector_of(fields: &Fields, prefix: &str, fallback: [f64; 3]) -> [f64; 3] {
    [
        get_f64(fields, &format!("{prefix}.x"), fallback[0]),
        get_f64(fields, &format!("{prefix}.y"), fallback[1]),
        get_f64(fields, &format!("{prefix}.z"), fallback[2]),
    ]
}

pub fn position_of(fields: &Fields) -> [f64; 3] {
    vector_of(fields, "base.position", [0.0; 3])
}

/// The `#namespace-serial` text of a pid.
pub fn pid_string(pid: u32) -> String {
    format!("#{}-{}", pid >> 20, pid & 0xfffff)
}

#[derive(Debug, Clone)]
pub struct EntityRecord {
    pub pid: u32,
    pub type_index: usize,
    pub blob: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct EntitiesHeader {
    pub version: u16,
    pub base: u32,
    pub types: Vec<(String, u32)>,
}

#[derive(Debug, Clone)]
pub struct RawEntities {
    pub header: EntitiesHeader,
    pub records: Vec<EntityRecord>,
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub pid: u32,
    pub id: String,
    pub type_name: String,
    pub fields: Fields,
}

struct Layout {
    base: Vec<SchemaField>,
    derived: Vec<SchemaField>,
}

const ID_FIELD_NAMES: [&str; 10] = [
    "group_id",
    "riding_on_id",
    "extension_of",
    "map_label_marker_id",
    "target_id",
    "also_discover",
    "also_discover2",
    "also_exist_this_group_id",
    "last_taken_gem_id_for_autosave",
    "primary_view_reenablement_marker",
];
const INTEGER_TYPES: [&str; 8] = ["u8", "s8", "u16", "s16", "u32", "s32", "u64", "s64"];
const FULL_GAME_EXISTENCE: [&str; 2] = ["NONE", "EXISTS_IF_FULL_GAME"];
const MAX_SAFE: i128 = (1i128 << 53) - 1;

/// Whether a field holds the id of another entity: its name ends in _id (or _id2 to _id4), or is a known id name.
fn is_id_field(name: &str) -> bool {
    let leaf = name.rsplit('.').next().unwrap_or(name);
    if leaf.contains("material") {
        return false;
    }
    if ID_FIELD_NAMES.contains(&leaf) {
        return true;
    }
    if let Some(stem) = leaf.strip_suffix("_id") {
        let _ = stem;
        return true;
    }
    for suffix in ["_id2", "_id3", "_id4"] {
        if leaf.ends_with(suffix) {
            return true;
        }
    }
    false
}

fn safe_integer(value: i128) -> Value {
    if value >= -MAX_SAFE && value <= MAX_SAFE {
        Value::Num(value as f64)
    } else {
        Value::Big(value)
    }
}

/// A fixed-size number or boolean read from raw bytes, or None for any other type.
fn plain_value(raw: &[u8], kind: &str) -> Option<Value> {
    let size = raw.len();
    Some(match (kind, size) {
        ("f32", 4) => Value::Num(f32::from_le_bytes(raw.try_into().unwrap()) as f64),
        ("f64", 8) => Value::Num(f64::from_le_bytes(raw.try_into().unwrap())),
        ("u8", 1) => Value::Num(raw[0] as f64),
        ("s8", 1) => Value::Num(raw[0] as i8 as f64),
        ("u16", 2) => Value::Num(u16::from_le_bytes(raw.try_into().unwrap()) as f64),
        ("s16", 2) => Value::Num(i16::from_le_bytes(raw.try_into().unwrap()) as f64),
        ("u32", 4) => Value::Num(u32::from_le_bytes(raw.try_into().unwrap()) as f64),
        ("s32", 4) => Value::Num(i32::from_le_bytes(raw.try_into().unwrap()) as f64),
        ("u64", 8) => safe_integer(u64::from_le_bytes(raw.try_into().unwrap()) as i128),
        ("s64", 8) => safe_integer(i64::from_le_bytes(raw.try_into().unwrap()) as i128),
        ("bool", 1) => Value::Bool(raw[0] != 0),
        _ => return None,
    })
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The level archive with its schema.
pub struct Package {
    pub archive: Archive,
    pub schema: &'static Schema,
    layouts: Mutex<HashMap<(String, u32, u32), Arc<Layout>>>,
    raw_cache: Mutex<HashMap<String, Arc<RawEntities>>>,
}

impl Package {
    pub fn open(path: &Path) -> Result<Package, PackageError> {
        Ok(Package {
            archive: Archive::open(path)?,
            schema: Schema::embedded(),
            layouts: Mutex::new(HashMap::new()),
            raw_cache: Mutex::new(HashMap::new()),
        })
    }

    /// The names of the levels, in byte order.
    pub fn levels(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .archive
            .files
            .keys()
            .filter_map(|name| name.strip_suffix(".entities"))
            .map(|name| name.rsplit('/').next().unwrap_or(name).to_string())
            .collect();
        names.sort();
        names
    }

    /// One level per line; `#` starts a comment, and `[version]` and `*directive` lines are not levels.
    pub fn level_sets(&self) -> Result<BTreeMap<String, Vec<String>>, PackageError> {
        let mut sets = BTreeMap::new();
        for name in self.archive.files.keys() {
            let Some(stem) = name.strip_suffix(".level_set") else { continue };
            let text = String::from_utf8_lossy(&self.archive.read(name)?).into_owned();
            let mut members = Vec::new();
            for line in text.split('\n') {
                let line = line.strip_suffix('\r').unwrap_or(line);
                let entry = line.split('#').next().unwrap_or("").trim();
                if !entry.is_empty() && !entry.starts_with('*') && !entry.starts_with('[') {
                    members.push(entry.to_string());
                }
            }
            sets.insert(stem.rsplit('/').next().unwrap_or(stem).to_string(), members);
        }
        Ok(sets)
    }

    /// The level's records with the demo-only ones left out (cached per level).
    pub fn raw_entities(&self, level: &str) -> Result<Arc<RawEntities>, PackageError> {
        if let Some(raw) = self.raw_cache.lock().unwrap().get(level) {
            return Ok(raw.clone());
        }
        let all = self.all_entities(level)?;
        let records = self.without_demo_only(&all.header, all.records)?;
        let raw = Arc::new(RawEntities { header: all.header, records });
        self.raw_cache.lock().unwrap().insert(level.to_string(), raw.clone());
        Ok(raw)
    }

    /// Like `raw_entities`, with the demo-only records kept.
    pub fn all_entities(&self, level: &str) -> Result<RawEntities, PackageError> {
        let bytes = self.archive.read(&format!("data-common/{level}.entities"))?;
        let read = |source: ReadError| PackageError::Read { level: level.to_string(), source };
        let mut reader = Reader::new(&bytes);
        if reader.str(4).map_err(read)? != "enty" {
            return Err(PackageError::BadChunk(level.to_string()));
        }
        let version = reader.u16().map_err(read)?;
        if version <= 6 {
            return Err(PackageError::OldChunk { level: level.to_string(), version });
        }
        let base = reader.n64().map_err(read)? as u32;
        let type_count = reader.n64().map_err(read)?;
        let mut types = Vec::with_capacity(type_count);
        for _ in 0..type_count {
            let name = reader.str64().map_err(read)?;
            let type_version = reader.n64().map_err(read)? as u32;
            types.push((name, type_version));
        }
        let count = reader.u32().map_err(read)? as usize;
        let mut records = Vec::with_capacity(count);
        for _ in 0..count {
            let pid = reader.u32().map_err(read)?;
            let type_index = reader.u16().map_err(read)? as usize;
            let length = reader.u32().map_err(read)? as usize;
            let blob = reader.bytes(length).map_err(read)?.to_vec();
            records.push(EntityRecord { pid, type_index, blob });
        }
        if reader.left() > 0 {
            return Err(PackageError::Trailing(reader.left(), level.to_string()));
        }
        Ok(RawEntities { header: EntitiesHeader { version, base, types }, records })
    }

    fn type_of<'h>(header: &'h EntitiesHeader, record: &EntityRecord) -> Result<&'h (String, u32), PackageError> {
        header
            .types
            .get(record.type_index)
            .ok_or_else(|| PackageError::Other(format!("type index {} out of range", record.type_index)))
    }

    /// The records that exist in the full game: a Group whose demo_existence names a demo phase is left
    /// out with its members, and so are the Groups inside it and their members.
    fn without_demo_only(&self, header: &EntitiesHeader, records: Vec<EntityRecord>) -> Result<Vec<EntityRecord>, PackageError> {
        let mut parent_of: HashMap<u32, u32> = HashMap::new();
        let mut group_order: Vec<u32> = Vec::new();
        let mut demo_only: HashSet<u32> = HashSet::new();
        for record in &records {
            let (name, type_version) = Self::type_of(header, record)?;
            if name != "Group" {
                continue;
            }
            let fields = self.decode(&record.blob, name, *type_version, header.base)?;
            parent_of.insert(record.pid, ref_of(fields.get("base.group_id")));
            group_order.push(record.pid);
            if let Some(Value::Str(existence)) = fields.get("demo_existence") {
                if !FULL_GAME_EXISTENCE.contains(&existence.as_str()) {
                    demo_only.insert(record.pid);
                }
            }
        }
        if demo_only.is_empty() {
            return Ok(records);
        }
        let mut demo_only_groups = Vec::new();
        for &pid in &group_order {
            let mut seen = HashSet::new();
            let mut ancestor = pid;
            while ancestor != 0 && !seen.contains(&ancestor) {
                if demo_only.contains(&ancestor) {
                    demo_only_groups.push(pid);
                    break;
                }
                seen.insert(ancestor);
                ancestor = parent_of.get(&ancestor).copied().unwrap_or(0);
            }
        }
        demo_only.extend(demo_only_groups);
        let mut kept = Vec::with_capacity(records.len());
        for record in records {
            if demo_only.contains(&record.pid) {
                continue;
            }
            let (name, type_version) = Self::type_of(header, &record)?;
            let fields = self.decode(&record.blob, name, *type_version, header.base)?;
            if demo_only.contains(&ref_of(fields.get("base.group_id"))) {
                continue;
            }
            kept.push(record);
        }
        Ok(kept)
    }

    fn layout(&self, type_name: &str, type_version: u32, base_version: u32) -> Result<Arc<Layout>, PackageError> {
        let key = (type_name.to_string(), type_version, base_version);
        if let Some(layout) = self.layouts.lock().unwrap().get(&key) {
            return Ok(layout.clone());
        }
        let type_fields = self
            .schema
            .types
            .get(type_name)
            .and_then(|t| t.fields.as_ref())
            .ok_or_else(|| PackageError::NoSchema(type_name.to_string()))?;
        let layout = Arc::new(Layout {
            base: at_version(&self.schema.base.fields, base_version),
            derived: at_version(type_fields, type_version),
        });
        self.layouts.lock().unwrap().insert(key, layout.clone());
        Ok(layout)
    }

    fn read_value(&self, reader: &mut Reader, descriptor: &SchemaField, type_name: &str) -> Result<Value, PackageError> {
        let blob = |source: ReadError| PackageError::Blob { type_name: type_name.to_string(), source };
        if descriptor.k == "s" || descriptor.k == "r" {
            return Ok(Value::Str(reader.str64().map_err(blob)?));
        }
        if descriptor.k == "a" {
            let count = reader.n64().map_err(blob)?;
            let element = descriptor.e.as_ref().ok_or_else(|| PackageError::Other(format!("array {} without element", descriptor.n)))?;
            let mut items = Vec::with_capacity(count.min(1 << 20));
            for _ in 0..count {
                items.push(self.read_value(reader, element, type_name)?);
            }
            return Ok(Value::List(items));
        }
        let raw = reader.bytes(descriptor.sz.unwrap_or(0)).map_err(blob)?;
        let kind = descriptor.enum_t.as_deref().unwrap_or(&descriptor.t);
        if let Some(value) = plain_value(raw, kind) {
            if let Some(enum_name) = &descriptor.enum_name {
                return Ok(self.enum_value(enum_name, value));
            }
            return Ok(value);
        }
        if kind.starts_with("[]f32") {
            let floats = raw.chunks_exact(4).map(|c| Value::Num(f32::from_le_bytes(c.try_into().unwrap()) as f64)).collect();
            return Ok(Value::List(floats));
        }
        Ok(Value::Str(hex_of(raw)))
    }

    /// An enum value as its name, the names of the flags set (and the leftover bits), or the number when unnamed.
    pub fn enum_value(&self, name: &str, value: Value) -> Value {
        let Some(info) = self.schema.enums.get(name) else { return value };
        let Some(number) = value.as_i128() else { return value };
        if !info.flags {
            for (value_name, bits) in &info.values {
                if number == *bits as i128 {
                    return Value::Str(value_name.clone());
                }
            }
            return value;
        }
        let wanted = number;
        let mut names = Vec::new();
        let mut rest = wanted;
        for (flag_name, bits) in &info.values {
            if *bits == 0 {
                continue;
            }
            let mask = *bits as i128;
            if wanted & mask != mask {
                continue;
            }
            names.push(Value::Str(flag_name.clone()));
            rest &= !mask;
        }
        if rest != 0 {
            names.push(safe_integer(rest));
        }
        Value::List(names)
    }

    /// An entity blob as { field name: new value }. Base fields are named base.<name>; ids of other
    /// entities become references.
    pub fn decode(&self, blob: &[u8], type_name: &str, type_version: u32, base_version: u32) -> Result<Fields, PackageError> {
        let pairs = self.decode_pairs(blob, type_name, type_version, base_version)?;
        Ok(pairs.into_iter().map(|(name, _, new)| (name, new)).collect())
    }

    /// An entity blob as (field name, old value, new value) in blob order: the old value is the type default.
    pub fn decode_pairs(
        &self,
        blob: &[u8],
        type_name: &str,
        type_version: u32,
        base_version: u32,
    ) -> Result<Vec<(String, Value, Value)>, PackageError> {
        let layout = self.layout(type_name, type_version, base_version)?;
        let read = |source: ReadError| PackageError::Blob { type_name: type_name.to_string(), source };
        let mut reader = Reader::new(blob);
        let mut out = Vec::new();
        while reader.left() > 0 {
            let header = reader.u16().map_err(read)?;
            let is_derived = header & 0x1000 != 0;
            let index = (header & 0xfff) as usize;
            let list = if is_derived { &layout.derived } else { &layout.base };
            let descriptor = list.get(index).ok_or_else(|| PackageError::FieldIndex { index, type_name: type_name.to_string() })?;
            let mut old_value = self.read_value(&mut reader, descriptor, type_name)?;
            let mut new_value = self.read_value(&mut reader, descriptor, type_name)?;
            if reader.u8().map_err(read)? != 0xfd {
                return Err(PackageError::Terminator { field: descriptor.n.clone(), type_name: type_name.to_string() });
            }
            let name = if is_derived { descriptor.n.clone() } else { format!("base.{}", descriptor.n) };
            if is_id_field(&descriptor.n) && INTEGER_TYPES.contains(&descriptor.t.as_str()) {
                if let Value::Num(n) = new_value {
                    new_value = if n != 0.0 { Value::Ref(n as u32) } else { Value::Num(0.0) };
                    if let Value::Num(o) = old_value {
                        old_value = if o != 0.0 { Value::Ref(o as u32) } else { Value::Num(0.0) };
                    }
                }
            }
            out.push((name, old_value, new_value));
        }
        Ok(out)
    }

    /// Entities of the given type names (all when None) in file order.
    pub fn level(&self, level: &str, types: Option<&HashSet<&str>>) -> Result<Vec<Entity>, PackageError> {
        let raw = self.raw_entities(level)?;
        let header = &raw.header;
        let mut wanted: Vec<&EntityRecord> = Vec::new();
        for record in &raw.records {
            let (name, type_version) = Self::type_of(header, record)?;
            if types.map_or(true, |types| types.contains(name.as_str())) {
                // the type's layout once, here, so the threads find it ready
                self.layout(name, *type_version, header.base)?;
                wanted.push(record);
            }
        }
        // the records decoded on every core, in file order
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
        let chunk = wanted.len().div_ceil(threads).max(1);
        let decoded: Vec<Result<Vec<Entity>, PackageError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = wanted
                .chunks(chunk)
                .map(|records| {
                    scope.spawn(move || {
                        records
                            .iter()
                            .map(|record| {
                                let (name, type_version) = Self::type_of(header, record)?;
                                let fields = self.decode(&record.blob, name, *type_version, header.base)?;
                                Ok(Entity { pid: record.pid, id: pid_string(record.pid), type_name: name.clone(), fields })
                            })
                            .collect()
                    })
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap_or_else(|_| Err(PackageError::Other("a decoding thread failed".to_string())))).collect()
        });
        let mut entities = Vec::with_capacity(wanted.len());
        for part in decoded {
            entities.extend(part?);
        }
        Ok(entities)
    }

    /// Type name -> { field name: type default } for the given types, from every level of the package:
    /// each blob stores the type default of every field it holds as the old value. A type's scan ends
    /// once each of its fields has a default.
    pub fn type_defaults(&self, types: &HashSet<&str>) -> Result<HashMap<String, Fields>, PackageError> {
        let mut defaults: HashMap<String, Fields> = types.iter().map(|name| (name.to_string(), Fields::new())).collect();
        let mut open: HashSet<String> = types.iter().map(|name| name.to_string()).collect();
        for level in self.levels() {
            if open.is_empty() {
                break;
            }
            let raw = self.raw_entities(&level)?;
            for record in &raw.records {
                let (name, type_version) = Self::type_of(&raw.header, record)?;
                if !open.contains(name) {
                    continue;
                }
                let pairs = self.decode_pairs(&record.blob, name, *type_version, raw.header.base)?;
                let type_defaults = defaults.get_mut(name).unwrap();
                for (key, old, _) in pairs {
                    type_defaults.entry(key).or_insert(old);
                }
                let layout = self.layout(name, *type_version, raw.header.base)?;
                if type_defaults.len() == layout.base.len() + layout.derived.len() {
                    open.remove(name);
                }
            }
        }
        Ok(defaults)
    }

    /// Like `level`, with every field filled in: a field missing from a blob holds the type default.
    pub fn level_with_defaults(&self, level: &str, types: &HashSet<&str>) -> Result<Vec<Entity>, PackageError> {
        let defaults = self.type_defaults(types)?;
        let mut entities = self.level(level, Some(types))?;
        for entity in &mut entities {
            if let Some(type_defaults) = defaults.get(&entity.type_name) {
                for (key, value) in type_defaults {
                    entity.fields.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
        }
        Ok(entities)
    }
}

/// Entities grouped by type name, in file order within a type.
pub fn by_type(entities: Vec<Entity>) -> HashMap<String, Vec<Entity>> {
    let mut map: HashMap<String, Vec<Entity>> = HashMap::new();
    for entity in entities {
        map.entry(entity.type_name.clone()).or_default().push(entity);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_fields() {
        assert!(is_id_field("unlocked_by_id"));
        assert!(is_id_field("unlocked_by_id3"));
        assert!(is_id_field("base.group_id"));
        assert!(is_id_field("also_discover"));
        assert!(!is_id_field("material_id"));
        assert!(!is_id_field("level_name"));
        assert_eq!(pid_string(58720295), "#56-39");
    }
}
