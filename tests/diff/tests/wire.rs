//! The generated encoders and decoders against postcard (ADR 0018): for
//! stored rows, parameters, results of the server and records of the
//! client, the same bytes, and on any bytes the same value or both a
//! refusal. The byte copy of a projection gives the same response as the
//! typed function encoded by serde.

use mesa_clock::ManualClock;
use mesa_codec::row::{decode_row, encode_row};
use mesa_diff::create_store;
use mesa_proto::payload;
use mesa_runtime::service::Args;
use mesa_runtime::wire::{self, Wire};
use mesa_runtime::{Rows, StoredRow};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use todo_server as s;

fn priority() -> impl Strategy<Value = s::Priority> {
    prop_oneof![
        Just(s::Priority::Low),
        Just(s::Priority::Normal),
        Just(s::Priority::High)
    ]
}

fn title() -> impl Strategy<Value = String> {
    prop_oneof![".{0,12}", "[a-zäöü ]{0,200}"]
}

fn todos_row() -> impl Strategy<Value = s::TodosRow> {
    (
        any::<u64>(),
        title(),
        any::<bool>(),
        priority(),
        any::<Option<i64>>(),
        any::<i64>(),
    )
        .prop_map(
            |(list_id, title, done, priority, due, created)| s::TodosRow {
                list_id,
                title,
                done,
                priority,
                due,
                created,
            },
        )
}

fn todo_row() -> impl Strategy<Value = s::TodoRow> {
    (any::<u64>(), todos_row()).prop_map(|(id, r)| s::TodoRow {
        id,
        title: r.title,
        done: r.done,
        priority: r.priority,
        due: r.due,
        created: r.created,
    })
}

/// Bytes near valid encodings: an encoding with a few bytes changed,
/// cut or extended, or random bytes.
fn mangled(valid: Vec<u8>) -> impl Strategy<Value = Vec<u8>> {
    let n = valid.len();
    prop_oneof![
        Just(valid.clone()),
        (0..=n).prop_map({
            let v = valid.clone();
            move |cut| v[..cut].to_vec()
        }),
        (
            prop::collection::vec((0..n.max(1), any::<u8>()), 1..4),
            any::<bool>()
        )
            .prop_map({
                let v = valid.clone();
                move |(changes, extend)| {
                    let mut v = v.clone();
                    for (i, b) in changes {
                        if let Some(x) = v.get_mut(i) {
                            *x = b;
                        }
                    }
                    if extend {
                        v.push(0);
                    }
                    v
                }
            }),
        prop::collection::vec(any::<u8>(), 0..24),
    ]
}

/// A stored row of `todos` with the title as bytes: postcard encodes a
/// `Vec<u8>` like a `str`, without the UTF-8 check. What it accepts is the
/// form the field check of the server checks (ADR 0020, E5).
#[derive(serde::Deserialize)]
#[allow(dead_code)]
struct TodosRowForm {
    list_id: u64,
    title: Vec<u8>,
    done: bool,
    priority: s::Priority,
    due: Option<i64>,
    created: i64,
}

/// Generated writing gives the bytes of postcard; generated reading gives
/// the value back.
fn same_as_postcard<T>(v: &T) -> Result<(), TestCaseError>
where
    T: Wire + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let mut out = Vec::new();
    v.write(&mut out);
    prop_assert_eq!(&out, &payload::encode(v));
    let back = wire::exact(&out, T::read);
    prop_assert_eq!(back.as_ref(), Some(v));
    Ok(())
}

/// On any bytes: both read the same value, or both refuse.
fn reads_as_postcard<T>(bytes: &[u8]) -> Result<(), TestCaseError>
where
    T: Wire + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    prop_assert_eq!(
        wire::exact(bytes, T::read),
        payload::decode::<T>(bytes).ok()
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn stored_rows(row in todos_row(), list in (title(), any::<i64>())) {
        let bytes = encode_row(&row);
        let mut out = vec![0x01];
        row.write(&mut out);
        prop_assert_eq!(&out, &bytes);
        prop_assert_eq!(s::TodosRow::fast(&bytes), Some(row.clone()));
        let fields = s::todos_fields(&bytes).unwrap();
        prop_assert_eq!(fields[0], 1);
        prop_assert_eq!(fields[6], bytes.len());
        let lists = s::ListsRow { title: list.0, created: list.1 };
        same_as_postcard(&lists)?;
        prop_assert_eq!(s::ListsRow::fast(&encode_row(&lists)), Some(lists));
    }

    /// Mangled rows: the fast way accepts exactly what serde accepts. The
    /// field check of the byte copy checks the form, not UTF-8 (ADR 0020,
    /// E5): it accepts exactly what serde accepts with the strings read as
    /// bytes, and so everything serde accepts.
    #[test]
    fn mangled_rows(bytes in todos_row().prop_flat_map(|r| mangled(encode_row(&r)))) {
        let serde = decode_row::<s::TodosRow>(&bytes).ok();
        prop_assert_eq!(s::TodosRow::fast(&bytes), serde.clone());
        let form = decode_row::<TodosRowForm>(&bytes).is_ok();
        prop_assert_eq!(s::todos_fields(&bytes).is_some(), form);
        prop_assert!(form || serde.is_none());
    }

    /// The same for the entry value of `todos.by_list` with
    /// `include(title, priority, due)` (ADR 0020): its reader accepts what
    /// serde accepts, its check the form.
    #[test]
    fn mangled_entry_values(
        bytes in todos_row().prop_flat_map(|r| mangled(s::todos_by_list_value(&r)))
    ) {
        let serde = decode_row::<(String, s::Priority, Option<i64>)>(&bytes).ok();
        prop_assert_eq!(s::todos_by_list_read(&bytes), serde.clone());
        let form = decode_row::<(Vec<u8>, s::Priority, Option<i64>)>(&bytes).is_ok();
        prop_assert_eq!(s::todos_by_list_include(&bytes).is_some(), form);
        prop_assert!(form || serde.is_none());
    }

    #[test]
    fn parameters(
        list in any::<u64>(),
        title in title(),
        priority in priority(),
        due in any::<Option<i64>>(),
        done in any::<bool>(),
    ) {
        let add = s::AddTodoArgs { list, title: title.clone(), priority, due };
        same_as_postcard(&add)?;
        same_as_postcard(&s::CreateListArgs { title: title.clone() })?;
        same_as_postcard(&s::SetDoneArgs { todo: list, done })?;
        same_as_postcard(&s::RenameTodoArgs { todo: list, title })?;
        same_as_postcard(&s::OpenTodosArgs { list })?;
        same_as_postcard(&s::GetTodoArgs { todo: list })?;
        same_as_postcard(&s::AllListsArgs {})?;
        // `fast` is the generated reading of a whole payload.
        prop_assert_eq!(s::AddTodoArgs::fast(&payload::encode(&add)), Some(add));
    }

    #[test]
    fn mangled_parameters(
        bytes in (any::<u64>(), title(), priority(), any::<Option<i64>>())
            .prop_flat_map(|(list, title, priority, due)| {
                mangled(payload::encode(&s::AddTodoArgs { list, title, priority, due }))
            })
    ) {
        reads_as_postcard::<s::AddTodoArgs>(&bytes)?;
        reads_as_postcard::<s::SetDoneArgs>(&bytes)?;
        reads_as_postcard::<s::CreateListArgs>(&bytes)?;
        prop_assert_eq!(s::AddTodoArgs::fast(&bytes), payload::decode::<s::AddTodoArgs>(&bytes).ok());
    }

    /// Results of the server, and the same bytes read by the client.
    #[test]
    fn results(rows in prop::collection::vec(todo_row(), 0..6), one in prop::option::of(todo_row())) {
        for r in &rows {
            same_as_postcard(r)?;
        }
        let mut seq = Vec::new();
        wire::write_seq(&rows, &mut seq);
        prop_assert_eq!(&seq, &payload::encode(&rows));
        let mut opt = Vec::new();
        wire::write_option(&one, &mut opt);
        prop_assert_eq!(&opt, &payload::encode(&one));

        let client: Vec<todo_client::TodoRow> = payload::decode(&seq).unwrap();
        prop_assert_eq!(wire::exact(&seq, wire::read_seq::<todo_client::TodoRow>), Some(client));
        let client: Option<todo_client::TodoRow> = payload::decode(&opt).unwrap();
        prop_assert_eq!(wire::exact(&opt, wire::read_option::<todo_client::TodoRow>), Some(client));
    }

    #[test]
    fn mangled_results(
        bytes in prop::collection::vec(todo_row(), 0..3)
            .prop_flat_map(|rows| mangled(payload::encode(&rows)))
    ) {
        prop_assert_eq!(
            wire::exact(&bytes, wire::read_seq::<todo_client::TodoRow>),
            payload::decode::<Vec<todo_client::TodoRow>>(&bytes).ok()
        );
        prop_assert_eq!(
            wire::exact(&bytes, wire::read_option::<todo_client::TodoRow>),
            payload::decode::<Option<todo_client::TodoRow>>(&bytes).ok()
        );
        reads_as_postcard::<todo_client::ListRow>(&bytes)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// The byte copy gives the bytes of the typed result encoded by serde,
    /// with the same flags, also at and beyond the limit of `open_todos`.
    #[test]
    fn byte_copy_is_the_typed_result(
        rows in prop::collection::vec((prop::bool::weighted(0.97), todos_row()), 0..540),
        list in 1u64..4,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = create_store(dir.path(), ManualClock::new(1));
        let dbs = s::Dbs::new(&store);
        let mut ids = Vec::new();
        store
            .write(|w| -> Result<(), mesa_runtime::TxnError<()>> {
                for (i, (in_list, row)) in rows.iter().enumerate() {
                    let id = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    let mut row = row.clone();
                    if *in_list {
                        row.list_id = list;
                    }
                    w.put_row(&dbs.todos, id, &row)?;
                    w.index_put(
                        &dbs.todos_by_list,
                        &s::todos_by_list_key(id, &row),
                        id,
                        &s::todos_by_list_value(&row),
                    )?;
                    ids.push(id);
                }
                Ok(())
            })
            .unwrap()
            .unwrap();
        store
            .read(|txn| {
                for id in ids.iter().copied().chain([0, 7]) {
                    let a = s::GetTodoArgs { todo: id };
                    let mut out = Vec::new();
                    assert_eq!(s::get_todo_into(txn, &dbs, &a, &mut out)?, 0);
                    assert_eq!(out, payload::encode(&s::get_todo(txn, &dbs, &a)?));
                }
                for l in [list, 0, 9] {
                    let a = s::OpenTodosArgs { list: l };
                    let mut out = vec![7, 7];
                    let flags = s::open_todos_into(txn, &dbs, &a, &mut out)?;
                    let typed: Rows<s::TodoRow> = s::open_todos(txn, &dbs, &a)?;
                    assert_eq!(out[..2], [7, 7]);
                    assert_eq!(out[2..], payload::encode(&typed.rows)[..]);
                    assert_eq!(flags, mesa_runtime::service::truncated_flag(typed.truncated));
                }
                Ok(())
            })
            .unwrap();
    }
}
