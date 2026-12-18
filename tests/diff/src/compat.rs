//! The content of a TODO store as text, for the compatibility test of
//! ADR 0019: a store written by the old state (heed) must read the same
//! through `mesa-lmdb`. The fixture `fixtures/heed-0.23/` holds such a
//! store and this dump of it, made by the old state with a copy of this
//! function (`fixtures/heed-0.23/generator.rs`).
//!
//! The store is of format version 1; since O3 it is read after
//! `--migrate` (ADR 0020). The dump leaves out the entry values of
//! `include`, which format version 1 does not have; [`check_values`]
//! checks them against the rows.

use std::fmt::Write as _;

use mesa_clock::ManualClock;
use mesa_runtime::{Store, index_entries, table_rows, unique_entries};
use todo_server::{Dbs, ListsRow, TodosRow, lists_by_title_value, todos_by_list_value};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Everything stored, line by line, in key order.
pub fn dump(store: &Store<ManualClock>) -> String {
    let db = Dbs::new(store);
    let mut out = String::new();
    for t in ["lists", "todos"] {
        writeln!(out, "counter {t} {}", store.counter(t).unwrap()).unwrap();
    }
    writeln!(out, "last_time {:?}", store.last_time().unwrap()).unwrap();
    store
        .read(|r| {
            for (id, l) in table_rows::<ListsRow>(r, &db.lists)? {
                writeln!(out, "list {id:016x} {} {:?}", l.created, l.title).unwrap();
            }
            for (id, t) in table_rows::<TodosRow>(r, &db.todos)? {
                writeln!(
                    out,
                    "todo {id:016x} {:016x} {} {} {:?} {} {:?}",
                    t.list_id,
                    t.done,
                    t.priority.variant(),
                    t.due,
                    t.created,
                    t.title
                )
                .unwrap();
            }
            for (k, _) in index_entries(r, &db.todos_by_list)? {
                writeln!(out, "by_list {}", hex(&k)).unwrap();
            }
            for (k, id, _) in unique_entries(r, &db.lists_by_title)? {
                writeln!(out, "by_title {} {id:016x}", hex(&k)).unwrap();
            }
            Ok(())
        })
        .unwrap();
    for (rid, e) in store.request_entries().unwrap() {
        writeln!(
            out,
            "request {} {:08x} {} {}",
            hex(&rid.0),
            e.method,
            e.time,
            hex(&e.response.to_stored())
        )
        .unwrap();
    }
    out
}

/// Every index entry carries the entry value of its row (`spec/storage.md`,
/// section 2): an error names the first that does not.
pub fn check_values(store: &Store<ManualClock>) -> Result<(), String> {
    let db = Dbs::new(store);
    store
        .read(|r| {
            let todos: std::collections::HashMap<u64, TodosRow> =
                table_rows::<TodosRow>(r, &db.todos)?.into_iter().collect();
            for (k, v) in index_entries(r, &db.todos_by_list)? {
                let id = u64::from_be_bytes(k[k.len() - 8..].try_into().unwrap());
                if todos.get(&id).map(todos_by_list_value) != Some(v) {
                    return Ok(Err(format!("by_list {}: falscher Wert", hex(&k))));
                }
            }
            let lists: std::collections::HashMap<u64, ListsRow> =
                table_rows::<ListsRow>(r, &db.lists)?.into_iter().collect();
            for (k, id, v) in unique_entries(r, &db.lists_by_title)? {
                if lists.get(&id).map(lists_by_title_value) != Some(v) {
                    return Ok(Err(format!("by_title {}: falscher Wert", hex(&k))));
                }
            }
            Ok(Ok(()))
        })
        .map_err(|e| e.to_string())?
}
