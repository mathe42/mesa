//! The order-preserving key encoding (`spec/keys.md`, final).
//!
//! | type                 | encoding                                         |
//! | -------------------- | ------------------------------------------------ |
//! | `u64`, `Id<T>`       | 8 bytes big-endian                               |
//! | `i64`, `timestamp`   | 8 bytes big-endian with the sign bit flipped     |
//! | `bool`               | `00` or `01`                                     |
//! | `enum`               | one byte `00`..=`FE`, the variant number; `FF` reserved |
//! | `str`                | the bytes, `00` becomes `00 FF`, ends with `00 00` |
//! | composite            | the parts one after another                      |
//!
//! Every part is self-delimiting, so a composite key needs no separators,
//! and comparing two encodings bytewise compares the values in the order of
//! `spec/semantics.md`, section 1. Decoding accepts exactly the bytes the
//! encoder produces and nothing else.

use std::fmt;

/// The reserved enum byte. Nothing produces it today; a later version may
/// use it to introduce an extended form (ADR 0012).
pub const ENUM_ESCAPE: u8 = 0xFF;

/// The sign bit of a 64-bit integer.
const SIGN: u64 = 1 << 63;

/// `u64` and `Id<T>`: 8 bytes big-endian.
pub fn u64_bytes(v: u64) -> [u8; 8] {
    v.to_be_bytes()
}

/// `i64` and `timestamp`: 8 bytes big-endian with the sign bit flipped, so
/// that negative numbers sort before positive ones.
pub fn i64_bytes(v: i64) -> [u8; 8] {
    ((v as u64) ^ SIGN).to_be_bytes()
}

/// Builds an encoded key part by part.
///
/// ```
/// use mesa_codec::key::KeyBuf;
/// let key = KeyBuf::new().u64(7).bool(false).str("a\0");
/// assert_eq!(
///     key.as_bytes(),
///     [0, 0, 0, 0, 0, 0, 0, 7, 0x00, 0x61, 0x00, 0xFF, 0x00, 0x00]
/// );
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyBuf(Vec<u8>);

impl KeyBuf {
    pub fn new() -> Self {
        KeyBuf(Vec::new())
    }

    pub fn u64(mut self, v: u64) -> Self {
        self.0.extend_from_slice(&u64_bytes(v));
        self
    }

    /// An `Id<T>`: encoded like `u64`.
    pub fn id(self, v: u64) -> Self {
        self.u64(v)
    }

    pub fn i64(mut self, v: i64) -> Self {
        self.0.extend_from_slice(&i64_bytes(v));
        self
    }

    /// A `timestamp`: encoded like `i64`.
    pub fn timestamp(self, v: i64) -> Self {
        self.i64(v)
    }

    pub fn bool(mut self, v: bool) -> Self {
        self.0.push(u8::from(v));
        self
    }

    /// An enum variant by its number in declaration order.
    ///
    /// # Panics
    ///
    /// For [`ENUM_ESCAPE`]: an enum has at most 255 variants (M2306).
    pub fn enum_variant(mut self, v: u8) -> Self {
        assert_ne!(v, ENUM_ESCAPE, "Enum-Variante 255 gibt es nicht (M2306)");
        self.0.push(v);
        self
    }

    pub fn str(mut self, v: &str) -> Self {
        for &b in v.as_bytes() {
            if b == 0 {
                self.0.extend_from_slice(&[0x00, 0xFF]);
            } else {
                self.0.push(b);
            }
        }
        self.0.extend_from_slice(&[0x00, 0x00]);
        self
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// Why bytes are not a valid key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// The key ends inside a part.
    UnexpectedEnd,
    /// A `bool` byte other than `00` and `01`.
    InvalidBool(u8),
    /// The reserved enum byte `FF`.
    ReservedEnumByte,
    /// An enum byte beyond the last variant.
    UnknownVariant { byte: u8, variants: usize },
    /// After `00` in a string only `00` (end) or `FF` (a zero byte) may
    /// follow.
    InvalidStrEscape(u8),
    /// The string bytes are not UTF-8.
    InvalidUtf8,
    /// Bytes left after the last part.
    TrailingBytes(usize),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyError::UnexpectedEnd => write!(f, "Schlüssel endet mitten in einem Teil"),
            KeyError::InvalidBool(b) => write!(f, "ungültiges bool-Byte {b:02X}"),
            KeyError::ReservedEnumByte => write!(f, "reserviertes Enum-Byte FF"),
            KeyError::UnknownVariant { byte, variants } => write!(
                f,
                "Enum-Byte {byte:02X}, das Enum hat nur {variants} Varianten"
            ),
            KeyError::InvalidStrEscape(b) => {
                write!(f, "nach 00 in einer Zeichenkette steht {b:02X}")
            }
            KeyError::InvalidUtf8 => write!(f, "Zeichenkette ist kein UTF-8"),
            KeyError::TrailingBytes(n) => write!(f, "{n} Bytes nach dem letzten Teil"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Reads an encoded key part by part. The caller knows the types of the
/// parts; [`KeyReader::finish`] checks that nothing is left.
#[derive(Clone, Debug)]
pub struct KeyReader<'a> {
    rest: &'a [u8],
}

impl<'a> KeyReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        KeyReader { rest: bytes }
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], KeyError> {
        let (head, rest) = self
            .rest
            .split_first_chunk::<N>()
            .ok_or(KeyError::UnexpectedEnd)?;
        self.rest = rest;
        Ok(*head)
    }

    pub fn u64(&mut self) -> Result<u64, KeyError> {
        Ok(u64::from_be_bytes(self.take::<8>()?))
    }

    pub fn id(&mut self) -> Result<u64, KeyError> {
        self.u64()
    }

    pub fn i64(&mut self) -> Result<i64, KeyError> {
        Ok((u64::from_be_bytes(self.take::<8>()?) ^ SIGN) as i64)
    }

    pub fn timestamp(&mut self) -> Result<i64, KeyError> {
        self.i64()
    }

    pub fn bool(&mut self) -> Result<bool, KeyError> {
        match self.take::<1>()? {
            [0x00] => Ok(false),
            [0x01] => Ok(true),
            [b] => Err(KeyError::InvalidBool(b)),
        }
    }

    /// An enum variant number; `variants` is the number of variants of
    /// the enum (at most 255).
    pub fn enum_variant(&mut self, variants: usize) -> Result<u8, KeyError> {
        let [b] = self.take::<1>()?;
        if b == ENUM_ESCAPE {
            Err(KeyError::ReservedEnumByte)
        } else if usize::from(b) >= variants {
            Err(KeyError::UnknownVariant { byte: b, variants })
        } else {
            Ok(b)
        }
    }

    pub fn str(&mut self) -> Result<String, KeyError> {
        let mut out = Vec::new();
        loop {
            match self.take::<1>()? {
                [0x00] => match self.take::<1>()? {
                    [0x00] => break,
                    [0xFF] => out.push(0x00),
                    [b] => return Err(KeyError::InvalidStrEscape(b)),
                },
                [b] => out.push(b),
            }
        }
        String::from_utf8(out).map_err(|_| KeyError::InvalidUtf8)
    }

    /// Steps over a string, checking only its escapes: for reading a later
    /// part of an index key (ADR 0020). Its bytes are not returned.
    pub fn skip_str(&mut self) -> Result<(), KeyError> {
        loop {
            if self.take::<1>()? == [0x00] {
                match self.take::<1>()? {
                    [0x00] => return Ok(()),
                    [0xFF] => {}
                    [b] => return Err(KeyError::InvalidStrEscape(b)),
                }
            }
        }
    }

    /// The bytes not read yet.
    pub fn rest(&self) -> &'a [u8] {
        self.rest
    }

    /// Succeeds if every byte was read.
    pub fn finish(self) -> Result<(), KeyError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(KeyError::TrailingBytes(self.rest.len()))
        }
    }
}
