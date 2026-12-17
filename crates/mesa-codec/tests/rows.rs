//! Tests of the row format (`spec/storage.md`, section 4).

use mesa_codec::row::{FORMAT_POSTCARD, RowError, decode_row, encode_row};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Priority {
    Low,
    Normal,
    High,
}

/// The non-key fields of `todos` in table order, as generated code will
/// declare them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TodosRow {
    list_id: u64,
    title: String,
    done: bool,
    priority: Priority,
    due: Option<i64>,
    created: i64,
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The example from `spec/storage.md`, byte for byte.
#[test]
fn example_from_the_spec() {
    let row = TodosRow {
        list_id: 300,
        title: "Milch".into(),
        done: false,
        priority: Priority::High,
        due: None,
        created: -2,
    };
    let bytes = encode_row(&row);
    assert_eq!(hex(&bytes), "01 AC 02 05 4D 69 6C 63 68 00 02 00 03");
    assert_eq!(decode_row::<TodosRow>(&bytes), Ok(row.clone()));

    let due = TodosRow {
        due: Some(1),
        ..row
    };
    assert_eq!(
        hex(&encode_row(&due)),
        "01 AC 02 05 4D 69 6C 63 68 00 02 01 02 03"
    );
}

#[test]
fn foreign_bytes_are_rejected() {
    let good = encode_row(&(1u64, true));
    assert_eq!(good[0], FORMAT_POSTCARD);
    assert_eq!(decode_row::<(u64, bool)>(&[]), Err(RowError::Empty));
    assert_eq!(
        decode_row::<(u64, bool)>(&[0x00, 0x01, 0x01]),
        Err(RowError::UnknownFormat(0))
    );
    assert_eq!(
        decode_row::<(u64, bool)>(&[0x02, 0x01, 0x01]),
        Err(RowError::UnknownFormat(2))
    );
    let mut long = good.clone();
    long.push(0);
    assert_eq!(
        decode_row::<(u64, bool)>(&long),
        Err(RowError::TrailingBytes(1))
    );
    assert!(matches!(
        decode_row::<(u64, bool)>(&good[..2]),
        Err(RowError::Fields(_))
    ));
}

fn priority() -> impl Strategy<Value = Priority> {
    prop_oneof![
        Just(Priority::Low),
        Just(Priority::Normal),
        Just(Priority::High)
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn rows_survive_encoding(
        list_id in any::<u64>(),
        title in any::<String>(),
        done in any::<bool>(),
        priority in priority(),
        due in any::<Option<i64>>(),
        created in any::<i64>(),
    ) {
        let row = TodosRow { list_id, title, done, priority, due, created };
        prop_assert_eq!(decode_row::<TodosRow>(&encode_row(&row)), Ok(row));
    }
}
