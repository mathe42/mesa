//! Generator of the fixture `tests/diff/fixtures/heed-0.23/` (ADR 0019).
//! Not compiled with the repository: it ran once as
//! `tests/diff/src/bin/heed-fixture.rs` on commit 94974cf (the last state
//! with heed 0.23.1), under Linux:
//!
//!   cargo run --bin heed-fixture -- <empty directory>
//!
//! It fills a TODO store through the generated client in the same process,
//! with a fixed clock and fixed permutation keys, and writes `expected.txt`
//! with the dump of `tests/diff/src/compat.rs` (copied below).

use std::path::PathBuf;

use mesa_clock::ManualClock;
use mesa_diff::{InProcess, create_store};
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher};
use todo_client::{ListsId, Priority, RequestId, TodoClient, TodosId};

fn rid(n: u8) -> RequestId {
    let mut b = [0x0F; 16];
    b[15] = n;
    RequestId(b)
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("directory"));
    let store = create_store(&dir, ManualClock::new(1_700_000_000_000_000));
    let (d, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let c = TodoClient::with_exchange(InProcess(d.clone()));
    let mut n = 0u8;
    let mut next = || {
        n += 1;
        rid(n)
    };
    let mut lists: Vec<ListsId> = Vec::new();
    for t in ["Einkauf", "Arbeit", "Größere Projekte – später"] {
        lists.push(c.create_list(next(), t).unwrap());
    }
    let mut todos: Vec<TodosId> = Vec::new();
    for i in 0..24u32 {
        let p = [Priority::Low, Priority::Normal, Priority::High][(i % 3) as usize];
        let due = (i % 3 == 0).then_some(1_800_000_000_000_000 + i64::from(i));
        let title = format!("Aufgabe {i} – äöü ß");
        todos.push(c.add_todo(next(), lists[(i % 3) as usize], &title, p, due).unwrap());
    }
    for t in todos.iter().step_by(4) {
        c.set_done(next(), *t, true).unwrap();
    }
    c.rename_todo(next(), todos[1], "umbenannt").unwrap();
    c.delete_todo(next(), todos[2]).unwrap();
    // Aborts are stored too.
    assert!(c.create_list(next(), "").is_err());
    assert!(c.delete_list(next(), lists[0]).is_err());
    drop(c);
    drop(d);
    writer.join().unwrap();
    let store = create_store(&dir, ManualClock::new(0));
    std::fs::write(dir.join("expected.txt"), dump(&store)).unwrap();
}

// ---- copy of tests/diff/src/compat.rs
use std::fmt::Write as _;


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
