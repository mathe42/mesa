//! The schema checksum (`spec/storage.md`, section 3; ADR 0013).
//!
//! The catalog of every database stores the SHA-256 of the canonical JSON
//! form of the schema it was created with. A server with a different
//! schema refuses to start. The canonical form contains exactly what
//! shapes stored data and is defined on its own, not by the serde form of
//! the L-IR, so a new L-IR version does not invalidate databases:
//!
//! - one object `{"enums": [...], "tables": [...]}`, keys in exactly the
//!   order given here, no whitespace;
//! - enums `{"name", "variants"}`, sorted by name, variants in
//!   declaration order (their number is stored);
//! - tables `{"name", "key", "fields", "indexes"}`, sorted by name;
//! - fields `{"name", "ty", "ref"}` in declaration order (rows store them
//!   in this order); `ty` in Mesa notation such as `"str[..200]"`,
//!   `"Id<lists>"` or `"timestamp?"`; `ref` the target table or `null`;
//! - indexes `{"name", "fields", "unique"}`, sorted by name, and
//!   `"include"` after `"unique"` only if the index has `include` fields
//!   (format version 2, ADR 0020): a schema without `include` keeps the
//!   digest it had in format version 1;
//! - records are left out: they never reach storage.
//!
//! Names are ASCII identifiers, so no string needs escaping.

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::lir::Schema;

#[derive(Serialize)]
struct CanonicalSchema<'a> {
    enums: Vec<CanonicalEnum<'a>>,
    tables: Vec<CanonicalTable<'a>>,
}

#[derive(Serialize)]
struct CanonicalEnum<'a> {
    name: &'a str,
    variants: &'a [String],
}

#[derive(Serialize)]
struct CanonicalTable<'a> {
    name: &'a str,
    key: &'a str,
    fields: Vec<CanonicalField<'a>>,
    indexes: Vec<CanonicalIndex<'a>>,
}

#[derive(Serialize)]
struct CanonicalField<'a> {
    name: &'a str,
    ty: String,
    #[serde(rename = "ref")]
    reference: Option<&'a str>,
}

#[derive(Serialize)]
struct CanonicalIndex<'a> {
    name: &'a str,
    fields: &'a [String],
    unique: bool,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    include: &'a [String],
}

/// The canonical JSON form of the schema.
pub fn canonical_schema(schema: &Schema) -> String {
    let mut enums: Vec<CanonicalEnum> = schema
        .enums
        .iter()
        .map(|e| CanonicalEnum {
            name: &e.name,
            variants: &e.variants,
        })
        .collect();
    enums.sort_by(|a, b| a.name.cmp(b.name));
    let mut tables: Vec<CanonicalTable> = schema
        .tables
        .iter()
        .map(|t| {
            let mut indexes: Vec<CanonicalIndex> = t
                .indexes
                .iter()
                .map(|i| CanonicalIndex {
                    name: &i.name,
                    fields: &i.fields,
                    unique: i.unique,
                    include: &i.include,
                })
                .collect();
            indexes.sort_by(|a, b| a.name.cmp(b.name));
            CanonicalTable {
                name: &t.name,
                key: &t.key,
                fields: t
                    .fields
                    .iter()
                    .map(|f| CanonicalField {
                        name: &f.name,
                        ty: f.ty.to_string(),
                        reference: f.reference.as_deref(),
                    })
                    .collect(),
                indexes,
            }
        })
        .collect();
    tables.sort_by(|a, b| a.name.cmp(b.name));
    serde_json::to_string(&CanonicalSchema { enums, tables })
        .expect("the canonical schema is plain JSON")
}

/// SHA-256 of [`canonical_schema`].
pub fn schema_digest(schema: &Schema) -> [u8; 32] {
    Sha256::digest(canonical_schema(schema).as_bytes()).into()
}

/// A digest as lowercase hex, as error messages and `spec/storage.md`
/// show it.
pub fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests;
