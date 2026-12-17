//! Stored rows (`spec/storage.md`, ADR 0002).
//!
//! A row value is one format byte followed by the encoded fields. Format
//! `01` is postcard 1.x over the non-key fields in table order; the key is
//! the LMDB key and is not repeated. The format byte lets a later version
//! switch to a format with field access; old rows are rewritten when they
//! are next written. `00` is never a valid format byte, so zeroed or empty
//! values stand out.

use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// postcard 1.x over the non-key fields in table order.
pub const FORMAT_POSTCARD: u8 = 0x01;

/// Encodes a row: [`FORMAT_POSTCARD`], then postcard.
pub fn encode_row<T: Serialize>(row: &T) -> Vec<u8> {
    postcard::to_extend(row, vec![FORMAT_POSTCARD])
        .expect("rows consist of plain values that postcard always encodes")
}

/// Why bytes are not a stored row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowError {
    Empty,
    /// A format byte this version does not know.
    UnknownFormat(u8),
    /// The fields do not decode.
    Fields(String),
    /// Bytes left after the last field.
    TrailingBytes(usize),
}

impl fmt::Display for RowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RowError::Empty => write!(f, "leerer Zeilenwert"),
            RowError::UnknownFormat(b) => write!(f, "unbekanntes Formatbyte {b:02X}"),
            RowError::Fields(e) => write!(f, "Felder lassen sich nicht dekodieren: {e}"),
            RowError::TrailingBytes(n) => write!(f, "{n} Bytes nach dem letzten Feld"),
        }
    }
}

impl std::error::Error for RowError {}

/// Decodes a row written by [`encode_row`].
pub fn decode_row<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, RowError> {
    let (&format, fields) = bytes.split_first().ok_or(RowError::Empty)?;
    if format != FORMAT_POSTCARD {
        return Err(RowError::UnknownFormat(format));
    }
    let (row, rest) =
        postcard::take_from_bytes(fields).map_err(|e| RowError::Fields(e.to_string()))?;
    if rest.is_empty() {
        Ok(row)
    } else {
        Err(RowError::TrailingBytes(rest.len()))
    }
}
