//! The entity schema (`assets/schema.json`): entity types, their fields by version, and enums.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// One field of an entity type. `k` is `p` plain (`sz` bytes), `s` string, `r` resource name or `a`
/// array of `e`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaField {
    /// Absent on an array's element descriptor.
    #[serde(default)]
    pub i: u32,
    #[serde(default)]
    pub n: String,
    /// [first version, last version] of the type that has it; -1 for no bound.
    #[serde(default = "no_bounds")]
    pub v: [i32; 2],
    pub k: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sz: Option<usize>,
    pub t: String,
    #[serde(default, rename = "enum", skip_serializing_if = "Option::is_none")]
    pub enum_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_t: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e: Option<Box<SchemaField>>,
}

fn no_bounds() -> [i32; 2] {
    [-1, -1]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaType {
    pub version: u32,
    pub size: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<SchemaField>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaEnum {
    pub flags: bool,
    /// Values as the schema lists them; a u64 value above i64::MAX (an "all bits" flag) is kept as i64 bits.
    #[serde(deserialize_with = "enum_values")]
    pub values: Vec<(String, i64)>,
}

fn enum_values<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<(String, i64)>, D::Error> {
    let raw: Vec<(String, serde_json::Value)> = Vec::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .map(|(name, value)| {
            let number = value.as_i64().or_else(|| value.as_u64().map(|u| u as i64)).or_else(|| value.as_f64().map(|f| f as i64)).unwrap_or(0);
            (name, number)
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaBase {
    pub name: String,
    pub fields: Vec<SchemaField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schema {
    pub base: SchemaBase,
    pub types: HashMap<String, SchemaType>,
    pub enums: HashMap<String, SchemaEnum>,
}

const SCHEMA_JSON: &str = include_str!("../../../assets/schema.json");

impl Schema {
    /// The embedded schema, parsed once.
    pub fn embedded() -> &'static Schema {
        static SCHEMA: OnceLock<Schema> = OnceLock::new();
        SCHEMA.get_or_init(|| serde_json::from_str(SCHEMA_JSON).expect("assets/schema.json is valid"))
    }

    pub fn enum_value(&self, enum_name: &str, value_name: &str) -> Option<i64> {
        let info = self.enums.get(enum_name)?;
        info.values.iter().find(|(name, _)| name == value_name).map(|(_, value)| *value)
    }

    /// The names of an enum's values with a value above zero, in value order as listed.
    pub fn enum_names(&self, enum_name: &str) -> Vec<String> {
        self.enums
            .get(enum_name)
            .map(|info| info.values.iter().filter(|(_, v)| *v > 0).map(|(n, _)| n.clone()).collect())
            .unwrap_or_default()
    }
}

/// The fields a blob of `version` holds: those first seen at or before it.
pub fn at_version(fields: &[SchemaField], version: u32) -> Vec<SchemaField> {
    fields.iter().filter(|field| field.v[0] == -1 || field.v[0] <= version as i32).cloned().collect()
}
