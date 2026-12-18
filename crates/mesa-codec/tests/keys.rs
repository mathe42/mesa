//! Tests of the key encoding (`spec/keys.md`).
//!
//! Part 1 pins the examples from `spec/keys.md` byte for byte.
//!
//! Part 2 checks the properties the MVP concept (section 9) and later
//! theorem N4 demand, for random composite keys of up to four parts:
//!
//! - **order-preserving:** comparing two encodings bytewise gives the same
//!   result as comparing the tuples with the value order of the reference
//!   interpreter (`mesa_ref::compare`, `spec/semantics.md` section 1),
//!   part by part;
//! - **injective:** different tuples have different encodings;
//! - **reversible:** decoding an encoding gives back the tuple;
//! - **canonical:** whatever decodes re-encodes to exactly the same bytes,
//!   so no two byte strings stand for the same tuple;
//! - **prefix:** a tuple starts with the values `p` exactly when its
//!   encoding starts with the encoding of `p`. Index scans rely on this.
//!
//! The generators lean towards edge cases: extreme numbers, the empty
//! string, zero bytes, strings that are prefixes of each other, non-ASCII,
//! enums with 1 to 255 variants. The second tuple of a pair copies parts
//! of the first, so that ties in leading parts are common and later parts
//! decide.

use std::cmp::Ordering;
use std::sync::LazyLock;

use mesa_codec::key::{KeyBuf, KeyError, KeyReader};
use mesa_ir::lir::{Enum, Schema, Value};
use proptest::prelude::*;

// ----- part 1: the examples from spec/keys.md ----------------------------------

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn assert_key(key: KeyBuf, expected: &str) {
    assert_eq!(hex(key.as_bytes()), expected);
}

#[test]
fn examples_from_the_spec() {
    // u64 and Id<T>
    assert_key(KeyBuf::new().u64(0), "00 00 00 00 00 00 00 00");
    assert_key(KeyBuf::new().u64(1), "00 00 00 00 00 00 00 01");
    assert_key(KeyBuf::new().id(u64::MAX), "FF FF FF FF FF FF FF FF");
    // i64 and timestamp
    assert_key(KeyBuf::new().i64(i64::MIN), "00 00 00 00 00 00 00 00");
    assert_key(KeyBuf::new().i64(-1), "7F FF FF FF FF FF FF FF");
    assert_key(KeyBuf::new().i64(0), "80 00 00 00 00 00 00 00");
    assert_key(KeyBuf::new().i64(1), "80 00 00 00 00 00 00 01");
    assert_key(KeyBuf::new().timestamp(i64::MAX), "FF FF FF FF FF FF FF FF");
    // bool
    assert_key(KeyBuf::new().bool(false), "00");
    assert_key(KeyBuf::new().bool(true), "01");
    // enum: Priority { low, normal, high }
    assert_key(KeyBuf::new().enum_variant(0), "00");
    assert_key(KeyBuf::new().enum_variant(2), "02");
    assert_key(KeyBuf::new().enum_variant(254), "FE");
    // str
    assert_key(KeyBuf::new().str(""), "00 00");
    assert_key(KeyBuf::new().str("a"), "61 00 00");
    assert_key(KeyBuf::new().str("a\0"), "61 00 FF 00 00");
    assert_key(KeyBuf::new().str("ab"), "61 62 00 00");
    assert_key(KeyBuf::new().str("\0\0"), "00 FF 00 FF 00 00");
    assert_key(KeyBuf::new().str("ä"), "C3 A4 00 00");
    // composite: todos.by_list(list_id = 7, done = false, created = 1000),
    // followed by the row key 42 as in `i/todos/by_list`.
    assert_key(
        KeyBuf::new().id(7).bool(false).timestamp(1000).id(42),
        "00 00 00 00 00 00 00 07 00 80 00 00 00 00 00 03 E8 00 00 00 00 00 00 00 2A",
    );
}

#[test]
fn ordering_examples_from_the_spec() {
    let lt = |a: KeyBuf, b: KeyBuf| assert!(a.as_bytes() < b.as_bytes(), "{a:?} < {b:?}");
    lt(KeyBuf::new().i64(-1), KeyBuf::new().i64(0));
    lt(KeyBuf::new().str(""), KeyBuf::new().str("\0"));
    lt(KeyBuf::new().str("a"), KeyBuf::new().str("a\0"));
    lt(KeyBuf::new().str("a\0"), KeyBuf::new().str("a\u{1}"));
    lt(KeyBuf::new().str("a\u{1}"), KeyBuf::new().str("ab"));
    lt(KeyBuf::new().str("Zebra"), KeyBuf::new().str("apfel"));
    // A shorter string sorts first even when more parts follow.
    lt(
        KeyBuf::new().str("a").u64(u64::MAX),
        KeyBuf::new().str("a\0").u64(0),
    );
}

#[test]
fn decoding_rejects_everything_the_encoder_never_writes() {
    let err = |bytes: &[u8], read: fn(&mut KeyReader) -> Result<(), KeyError>| {
        let mut r = KeyReader::new(bytes);
        read(&mut r).and_then(|()| r.finish()).unwrap_err()
    };
    assert_eq!(
        err(&[0x02], |r| r.bool().map(drop)),
        KeyError::InvalidBool(2)
    );
    assert_eq!(
        err(&[0xFF], |r| r.enum_variant(255).map(drop)),
        KeyError::ReservedEnumByte
    );
    assert_eq!(
        err(&[0x03], |r| r.enum_variant(3).map(drop)),
        KeyError::UnknownVariant {
            byte: 3,
            variants: 3
        }
    );
    assert_eq!(
        err(&[0x61, 0x00, 0x01], |r| r.str().map(drop)),
        KeyError::InvalidStrEscape(1)
    );
    assert_eq!(
        err(&[0x61, 0x00], |r| r.str().map(drop)),
        KeyError::UnexpectedEnd
    );
    assert_eq!(
        err(&[0xC3, 0x00, 0x00], |r| r.str().map(drop)),
        KeyError::InvalidUtf8
    );
    assert_eq!(err(&[0; 7], |r| r.u64().map(drop)), KeyError::UnexpectedEnd);
    assert_eq!(
        err(&[0; 9], |r| r.u64().map(drop)),
        KeyError::TrailingBytes(1)
    );
}

#[test]
#[should_panic(expected = "M2306")]
fn the_reserved_enum_byte_cannot_be_encoded() {
    let _ = KeyBuf::new().enum_variant(0xFF);
}

// ----- part 2: properties -------------------------------------------------------

/// The type of one key part.
#[derive(Clone, Copy, Debug)]
enum Part {
    Bool,
    U64,
    Id,
    I64,
    Timestamp,
    Str,
    /// An enum with this many variants (1 to 255).
    Enum(u8),
}

/// One enum `E<n>` with variants `v0` to `v<n-1>` for every n from 1 to
/// 255, so that the reference interpreter can compare enum values.
static SCHEMA: LazyLock<Schema> = LazyLock::new(|| Schema {
    enums: (1..=255u16)
        .map(|n| Enum {
            name: format!("E{n}"),
            variants: (0..n).map(|i| format!("v{i}")).collect(),
        })
        .collect(),
    ..Schema::default()
});

fn encode(parts: &[Part], values: &[Value]) -> Vec<u8> {
    assert_eq!(parts.len(), values.len());
    let mut key = KeyBuf::new();
    for (part, value) in parts.iter().zip(values) {
        key = match (part, value) {
            (Part::Bool, Value::Bool(v)) => key.bool(*v),
            (Part::U64, Value::U64(v)) => key.u64(*v),
            (Part::Id, Value::Id(v)) => key.id(*v),
            (Part::I64, Value::I64(v)) => key.i64(*v),
            (Part::Timestamp, Value::Timestamp(v)) => key.timestamp(*v),
            (Part::Str, Value::Str(v)) => key.str(v),
            (Part::Enum(_), Value::Enum { variant, .. }) => {
                key.enum_variant(variant[1..].parse().expect("variant v<i>"))
            }
            _ => panic!("{value:?} passt nicht zu {part:?}"),
        };
    }
    key.into_bytes()
}

fn decode(parts: &[Part], bytes: &[u8]) -> Result<Vec<Value>, KeyError> {
    let mut r = KeyReader::new(bytes);
    let mut values = Vec::new();
    for part in parts {
        values.push(match part {
            Part::Bool => Value::Bool(r.bool()?),
            Part::U64 => Value::U64(r.u64()?),
            Part::Id => Value::Id(r.id()?),
            Part::I64 => Value::I64(r.i64()?),
            Part::Timestamp => Value::Timestamp(r.timestamp()?),
            Part::Str => Value::Str(r.str()?),
            Part::Enum(n) => enum_value(*n, r.enum_variant(usize::from(*n))?),
        });
    }
    r.finish()?;
    Ok(values)
}

fn enum_value(n: u8, variant: u8) -> Value {
    Value::Enum {
        name: format!("E{n}"),
        variant: format!("v{variant}"),
    }
}

/// Tuples in the order of the reference interpreter: part by part, the
/// first difference decides.
fn compare_tuples(a: &[Value], b: &[Value]) -> Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| mesa_ref::compare(&SCHEMA, x, y))
        .find(|o| o.is_ne())
        .unwrap_or(a.len().cmp(&b.len()))
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        Just(Part::Bool),
        Just(Part::U64),
        Just(Part::Id),
        Just(Part::I64),
        Just(Part::Timestamp),
        Just(Part::Str),
        Just(Part::Enum(1)),
        Just(Part::Enum(3)),
        Just(Part::Enum(255)),
        (1..=255u8).prop_map(Part::Enum),
    ]
}

fn unsigned() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0),
        Just(1),
        Just(u64::MAX),
        Just(u64::MAX - 1),
        Just(1 << 63),
        0..4u64,
        any::<u64>(),
    ]
}

fn signed() -> impl Strategy<Value = i64> {
    prop_oneof![
        Just(i64::MIN),
        Just(i64::MIN + 1),
        Just(-1),
        Just(0),
        Just(1),
        Just(i64::MAX),
        -3..3i64,
        any::<i64>(),
    ]
}

/// Strings over a small alphabet with zero bytes, so that equal strings,
/// prefixes and zero bytes are frequent; sometimes any string.
fn string() -> impl Strategy<Value = String> {
    let small = prop::collection::vec(
        prop::sample::select(vec!['\0', '\u{1}', 'a', 'b', '\u{7f}', 'ä', 'ÿ', '😀']),
        0..5,
    )
    .prop_map(|chars| chars.into_iter().collect::<String>());
    prop_oneof![4 => small, 1 => any::<String>()]
}

fn value(part: Part) -> BoxedStrategy<Value> {
    match part {
        Part::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        Part::U64 => unsigned().prop_map(Value::U64).boxed(),
        Part::Id => unsigned().prop_map(Value::Id).boxed(),
        Part::I64 => signed().prop_map(Value::I64).boxed(),
        Part::Timestamp => signed().prop_map(Value::Timestamp).boxed(),
        Part::Str => string().prop_map(Value::Str).boxed(),
        Part::Enum(n) => prop_oneof![Just(0), Just(n - 1), 0..n]
            .prop_map(move |v| enum_value(n, v))
            .boxed(),
    }
}

fn tuple(parts: &[Part]) -> impl Strategy<Value = Vec<Value>> + use<> {
    parts.iter().map(|&p| value(p)).collect::<Vec<_>>()
}

/// Key types of one to four parts and two tuples of them. The second
/// tuple takes each part from the first with probability 1/2.
fn pair() -> impl Strategy<Value = (Vec<Part>, Vec<Value>, Vec<Value>)> {
    prop::collection::vec(part(), 1..=4).prop_flat_map(|parts| {
        let n = parts.len();
        (
            tuple(&parts),
            tuple(&parts),
            prop::collection::vec(any::<bool>(), n),
            Just(parts),
        )
            .prop_map(|(a, other, keep, parts)| {
                let b = a
                    .iter()
                    .zip(other)
                    .zip(keep)
                    .map(|((x, y), keep)| if keep { x.clone() } else { y })
                    .collect();
                (parts, a, b)
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn encoding_preserves_order((parts, a, b) in pair()) {
        let (ea, eb) = (encode(&parts, &a), encode(&parts, &b));
        prop_assert_eq!(ea.cmp(&eb), compare_tuples(&a, &b));
    }

    #[test]
    fn encoding_is_injective((parts, a, b) in pair()) {
        if a != b {
            prop_assert_ne!(encode(&parts, &a), encode(&parts, &b));
        }
    }

    #[test]
    fn decoding_reverses_encoding((parts, a, _b) in pair()) {
        prop_assert_eq!(decode(&parts, &encode(&parts, &a)), Ok(a));
    }

    #[test]
    fn prefixes_match_exactly_on_equal_leading_values((parts, a, b) in pair()) {
        let eb = encode(&parts, &b);
        for k in 0..=parts.len() {
            let prefix = encode(&parts[..k], &a[..k]);
            prop_assert_eq!(eb.starts_with(&prefix), a[..k] == b[..k], "k = {}", k);
        }
    }

    /// Changes one byte of a valid key, inserts one or removes one: if the
    /// result still decodes, it must be the encoding of what it decodes to.
    #[test]
    fn only_canonical_bytes_decode(
        (parts, a, _b) in pair(),
        pos in any::<prop::sample::Index>(),
        byte in prop_oneof![Just(0x00u8), Just(0x01), Just(0xFF), any::<u8>()],
        edit in 0..3u8,
    ) {
        let mut bytes = encode(&parts, &a);
        let i = pos.index(bytes.len() + 1);
        match edit {
            0 if i < bytes.len() => bytes[i] = byte,
            1 => bytes.insert(i, byte),
            _ if i < bytes.len() => { bytes.remove(i); }
            _ => bytes.push(byte),
        }
        if let Ok(values) = decode(&parts, &bytes) {
            prop_assert_eq!(encode(&parts, &values), bytes);
        }
    }

    #[test]
    fn random_bytes_decode_only_canonically(
        parts in prop::collection::vec(part(), 1..=3),
        bytes in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        if let Ok(values) = decode(&parts, &bytes) {
            prop_assert_eq!(encode(&parts, &values), bytes);
        }
    }
}

proptest! {
    /// `skip_str` steps over exactly one encoded string, whatever it holds,
    /// so a later part of an index key reads right (ADR 0020).
    #[test]
    fn skip_str_steps_over_one_string(s in "(\\PC|\u{0}){0,12}", n in any::<i64>()) {
        let key = KeyBuf::new().str(&s).timestamp(n).into_bytes();
        let mut r = KeyReader::new(&key);
        r.skip_str().unwrap();
        prop_assert_eq!(r.timestamp().unwrap(), n);
        prop_assert!(r.finish().is_ok());
    }
}

#[test]
fn skip_str_refuses_what_str_refuses() {
    assert!(matches!(
        KeyReader::new(&[0x61, 0x00, 0x01]).skip_str(),
        Err(KeyError::InvalidStrEscape(0x01))
    ));
    assert!(matches!(
        KeyReader::new(&[0x61, 0x00]).skip_str(),
        Err(KeyError::UnexpectedEnd)
    ));
}
