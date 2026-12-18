//! The server copies stored strings without checking UTF-8 (ADR 0020,
//! E5). A string that is no longer UTF-8 in storage, which only damage to
//! the file can cause, reaches the client and is refused there as a bad
//! response, for `get_todo` (from the row) and `open_todos` (from the
//! index entry) alike. Other rows are not affected.

use mesa_clock::ManualClock;
use mesa_diff::{InProcess, create_store};
use mesa_lmdb::{Env, Read};
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher};
use todo_client::{Error, Priority, RequestId, TodoClient};

/// Replaces the first byte of the title "Ümlaut" (`C3 9C`) in every value
/// of `db` with `FF`.
fn damage(data: &std::path::Path, db: &str) {
    let env = Env::open(data, 64 << 20, 16).unwrap();
    let mut w = env.write_txn().unwrap();
    let handle = w.open_db(Some(db)).unwrap().unwrap();
    let entries: Vec<(Vec<u8>, Vec<u8>)> = w
        .iter(handle, b"")
        .unwrap()
        .map(|e| {
            let (k, v) = e.unwrap();
            (k.to_vec(), v.to_vec())
        })
        .collect();
    let mut hit = 0;
    for (k, mut v) in entries {
        if let Some(i) = v.windows(2).position(|p| p == [0xC3, 0x9C]) {
            v[i] = 0xFF;
            w.put(handle, &k, &v).unwrap();
            hit += 1;
        }
    }
    assert_eq!(hit, 1, "{db}");
    w.commit().unwrap();
}

#[test]
fn a_damaged_string_is_refused_by_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let store = create_store(&data, ManualClock::new(1));
    let (d, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let c = TodoClient::with_exchange(InProcess(d));
    let list = c.create_list(RequestId::new(), "Liste").unwrap();
    let bad = c
        .add_todo(RequestId::new(), list, "Ümlaut", Priority::Low, None)
        .unwrap();
    let good = c
        .add_todo(RequestId::new(), list, "gut", Priority::High, Some(3))
        .unwrap();
    drop(c);
    writer.join().unwrap();

    damage(&data, "t/todos");
    damage(&data, "i/todos/by_list");

    let store = create_store(&data, ManualClock::new(1));
    let (d, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let c = TodoClient::with_exchange(InProcess(d));
    assert!(
        matches!(c.get_todo(bad), Err(Error::BadResponse(_))),
        "{:?}",
        c.get_todo(bad)
    );
    assert!(
        matches!(c.open_todos(list), Err(Error::BadResponse(_))),
        "{:?}",
        c.open_todos(list)
    );
    assert_eq!(c.get_todo(good).unwrap().unwrap().title, "gut");
    drop(c);
    writer.join().unwrap();
}
