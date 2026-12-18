//! The content of a TODO store as text, for the compatibility test of
//! ADR 0019: a store written by the old state (heed) must read the same
//! through `mesa-lmdb`. The fixture `fixtures/heed-0.23/` holds such a
//! store and this dump of it, made by the old state with a copy of this
//! function (`fixtures/heed-0.23/generator.rs`).

use std::fmt::Write as _;

use mesa_clock::ManualClock;
use mesa_runtime::{Store, index_entries, table_rows, unique_entries};
use todo_server::{Dbs, ListsRow, TodosRow};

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
            for k in index_entries(r, &db.todos_by_list)? {
                writeln!(out, "by_list {}", hex(&k)).unwrap();
            }
            for (k, id) in unique_entries(r, &db.lists_by_title)? {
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
