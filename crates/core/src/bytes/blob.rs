//! Entity diff blobs: a blob holds the base and type versions,
//! then fields as `u16 header` (index in the low 12 bits, derived type when any higher bit is set),
//! an optional old value, the new value and a `0xFD` terminator.

use std::collections::HashMap;

use thiserror::Error;

use super::reader::{ReadError, Reader};
use crate::schema::{at_version, Schema, SchemaField};

#[derive(Debug, Error)]
pub enum BlobError {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error("no schema for entity type {0}")]
    NoSchema(String),
    #[error("field index {index} out of range for {type_name}")]
    FieldIndex { index: usize, type_name: String },
    #[error("bad terminator 0x{terminator:02x} after {field}")]
    Terminator { terminator: u8, field: String },
    #[error("cannot decode field type {0}")]
    FieldType(String),
}

/// A decoded value: raw bytes of a plain field, a string, or an array with its raw bytes or items.
#[derive(Debug, Clone, Default)]
pub struct FieldValue {
    pub raw: Option<Vec<u8>>,
    pub str: Option<String>,
    pub arr: Option<usize>,
    pub items: Option<Vec<FieldValue>>,
}

impl FieldValue {
    pub fn f32(&self) -> Option<f32> {
        let raw = self.raw.as_ref()?;
        if raw.len() < 4 {
            return None;
        }
        Some(f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    pub fn u8(&self) -> Option<u8> {
        self.raw.as_ref()?.first().copied()
    }

    pub fn u32(&self) -> Option<u32> {
        let raw = self.raw.as_ref()?;
        if raw.len() < 4 {
            return None;
        }
        Some(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    pub fn s32(&self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }

    pub fn u64(&self) -> Option<u64> {
        let raw = self.raw.as_ref()?;
        if raw.len() < 8 {
            return None;
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&raw[..8]);
        Some(u64::from_le_bytes(bytes))
    }
}

/// One field of a blob: its descriptor, whether it belongs to the derived type, the old value (when
/// the blob holds one) and the new.
#[derive(Debug, Clone)]
pub struct DecodedField {
    pub f: SchemaField,
    pub derived: bool,
    pub old: Option<FieldValue>,
    pub new: FieldValue,
}

impl DecodedField {
    /// The field's full name: `base.<name>` for a base field.
    pub fn name(&self) -> String {
        if self.derived {
            self.f.n.clone()
        } else {
            format!("base.{}", self.f.n)
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecodedBlob {
    pub base_version: u32,
    pub type_version: u32,
    pub fields: Vec<DecodedField>,
}

pub fn read_value(reader: &mut Reader, descriptor: &SchemaField) -> Result<FieldValue, BlobError> {
    match descriptor.k.as_str() {
        "p" => {
            let size = descriptor.sz.unwrap_or(0);
            Ok(FieldValue { raw: Some(reader.bytes(size)?.to_vec()), ..Default::default() })
        }
        "s" | "r" => Ok(FieldValue { str: Some(reader.str64()?), ..Default::default() }),
        "a" => {
            let count = reader.n64()?;
            let element = descriptor.e.as_ref().ok_or_else(|| BlobError::FieldType(descriptor.t.clone()))?;
            if element.k == "p" {
                let size = element.sz.unwrap_or(0);
                let raw = reader.bytes(count * size)?.to_vec();
                return Ok(FieldValue { arr: Some(count), raw: Some(raw), ..Default::default() });
            }
            let mut items = Vec::with_capacity(count.min(1 << 16));
            for _ in 0..count {
                items.push(read_value(reader, element)?);
            }
            Ok(FieldValue { arr: Some(count), items: Some(items), ..Default::default() })
        }
        other => Err(BlobError::FieldType(other.to_string())),
    }
}

/// A decoder for the blobs of the entity types in a schema, with a per (type, version) field cache.
pub struct BlobDecoder<'s> {
    schema: &'s Schema,
    cache: std::cell::RefCell<HashMap<(String, u32), std::rc::Rc<Vec<SchemaField>>>>,
}

impl<'s> BlobDecoder<'s> {
    pub fn new(schema: &'s Schema) -> Self {
        BlobDecoder { schema, cache: Default::default() }
    }

    pub fn schema(&self) -> &'s Schema {
        self.schema
    }

    /// The base fields (`derived` false) or the type's own fields at a version.
    pub fn fields_for(&self, type_name: &str, version: u32, derived: bool) -> Result<std::rc::Rc<Vec<SchemaField>>, BlobError> {
        let key = (if derived { type_name.to_string() } else { "#base".to_string() }, version);
        if let Some(fields) = self.cache.borrow().get(&key) {
            return Ok(fields.clone());
        }
        let source = if derived {
            let entity_type = self.schema.types.get(type_name).ok_or_else(|| BlobError::NoSchema(type_name.to_string()))?;
            if entity_type.missing.unwrap_or(false) {
                return Err(BlobError::NoSchema(type_name.to_string()));
            }
            entity_type.fields.as_ref().ok_or_else(|| BlobError::NoSchema(type_name.to_string()))?
        } else {
            &self.schema.base.fields
        };
        let fields = std::rc::Rc::new(at_version(source, version));
        self.cache.borrow_mut().insert(key, fields.clone());
        Ok(fields)
    }

    /// Decodes a blob of `type_name`; `has_old` for level data, whose fields carry the type default first.
    pub fn decode(&self, blob: &[u8], type_name: &str, has_old: bool) -> Result<DecodedBlob, BlobError> {
        let mut reader = Reader::new(blob);
        let base_version = reader.u16()? as u32;
        let type_version = reader.u16()? as u32;
        match self.schema.types.get(type_name) {
            Some(entity_type) if !entity_type.missing.unwrap_or(false) => {}
            _ => return Err(BlobError::NoSchema(type_name.to_string())),
        }
        let mut decoded = DecodedBlob { base_version, type_version, fields: Vec::new() };
        let mut base_fields: Option<std::rc::Rc<Vec<SchemaField>>> = None;
        let mut own_fields: Option<std::rc::Rc<Vec<SchemaField>>> = None;
        while reader.left() > 0 {
            let header = reader.u16()?;
            let index = (header & 0xfff) as usize;
            let derived = header > 0xfff;
            let list = if derived {
                own_fields.get_or_insert(self.fields_for(type_name, type_version, true)?).clone()
            } else {
                base_fields.get_or_insert(self.fields_for(type_name, base_version, false)?).clone()
            };
            let field = list.get(index).ok_or_else(|| BlobError::FieldIndex {
                index,
                type_name: if derived { type_name.to_string() } else { "base".to_string() },
            })?;
            let old = if has_old { Some(read_value(&mut reader, field)?) } else { None };
            let value = read_value(&mut reader, field)?;
            let terminator = reader.u8()?;
            if terminator != 0xfd {
                return Err(BlobError::Terminator { terminator, field: field.n.clone() });
            }
            decoded.fields.push(DecodedField { f: field.clone(), derived, old, new: value });
        }
        Ok(decoded)
    }
}
