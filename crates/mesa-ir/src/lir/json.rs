//! JSON form of the L-IR, with a version check before anything else is read.

use std::fmt;

use super::{Module, Op, VERSION};

/// Why an L-IR document could not be loaded.
#[derive(Debug)]
pub enum LoadError {
    /// Not JSON, or not a valid L-IR document of this version.
    Json(serde_json::Error),
    /// `lir_version` is missing or names another version.
    Version(Option<u64>),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Json(e) => write!(f, "ungültige L-IR: {e}"),
            LoadError::Version(None) => write!(f, "der L-IR fehlt `lir_version`"),
            LoadError::Version(Some(v)) => {
                write!(f, "L-IR v{v} wird nicht unterstützt, erwartet v{VERSION}")
            }
        }
    }
}

impl std::error::Error for LoadError {}

impl Module {
    /// Reads a module. The version is checked first, so a document of
    /// another version is rejected as such and not as malformed.
    pub fn from_json(text: &str) -> Result<Module, LoadError> {
        let doc: serde_json::Value = serde_json::from_str(text).map_err(LoadError::Json)?;
        let version = doc.get("lir_version").and_then(serde_json::Value::as_u64);
        if version != Some(u64::from(VERSION)) {
            return Err(LoadError::Version(version));
        }
        serde_json::from_value(doc).map_err(LoadError::Json)
    }

    /// Pretty JSON with a trailing newline.
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("the L-IR always serializes");
        s.push('\n');
        s
    }
}

impl Op {
    /// Pretty JSON of a single operation, with a trailing newline.
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("the L-IR always serializes");
        s.push('\n');
        s
    }
}
