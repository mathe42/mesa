//! The read building blocks on their own: prefix scans with filter and
//! limit over both index kinds, and the `exists` checks
//! (`spec/semantics.md`, section 3.4).

mod hand;

use hand::*;
use mesa_clock::ManualClock;
use mesa_codec::key::KeyBuf;
use mesa_runtime::{IdKeys, Store, key_exists, prefix_exists, prefix_scan};

const MAP_SIZE: usize = 10 << 20;

fn keys(table: &str) -> [u8; 16] {
    let mut k = [7u8; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

/// A store with one list and `n` open todos, priority high on every third.
fn store_with(dir: &std::path::Path, n: usize) -> (Store<ManualClock>, Dbs, u64) {
    let clock = ManualClock::new(10);
    let mut store = Store::open(dir, MAP_SIZE, &SPEC, clock.clone(), IdKeys::Fixed(&keys)).unwrap();
    let db = Dbs::new(&store);
    let list = store.write(|w| create_list(w, &db, "L")).unwrap().unwrap();
    for i in 0..n {
        let prio = if i % 3 == 0 {
            Priority::High
        } else {
            Priority::Low
        };
        clock.set(100 + i as i64);
        store
            .write(|w| add_todo(w, &db, list, &format!("t{i}"), prio, None))
            .unwrap()
            .unwrap();
    }
    (store, db, list)
}

fn high(_: u64, row: &TodosRow) -> bool {
    row.priority == Priority::High
}

#[test]
fn filter_counts_before_limit() {
    let dir = tempfile::tempdir().unwrap();
    // 9 todos, 3 of them high: positions 0, 3, 6.
    let (store, db, list) = store_with(dir.path(), 9);
    let prefix = KeyBuf::new().id(list).bool(false);
    let scan = |limit| {
        store
            .read(|r| {
                prefix_scan(
                    r,
                    &db.todos_by_list,
                    &db.todos,
                    &prefix,
                    limit,
                    high,
                    |_, row: TodosRow| row.title,
                )
            })
            .unwrap()
    };
    let three = scan(3);
    assert_eq!(three.rows, ["t0", "t3", "t6"]);
    assert!(!three.truncated, "exactly 3 rows pass the filter");
    let two = scan(2);
    assert_eq!(two.rows, ["t0", "t3"]);
    assert!(two.truncated, "a third row passes the filter");
    let all = scan(100);
    assert_eq!(all.rows.len(), 3);
    assert!(!all.truncated);
}

#[test]
fn unfiltered_limit_marks_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db, list) = store_with(dir.path(), 4);
    let prefix = KeyBuf::new().id(list);
    for (limit, truncated) in [(3, true), (4, false), (5, false)] {
        let rows = store
            .read(|r| {
                prefix_scan(
                    r,
                    &db.todos_by_list,
                    &db.todos,
                    &prefix,
                    limit,
                    |_, _: &TodosRow| true,
                    |id, _| id,
                )
            })
            .unwrap();
        assert_eq!(rows.rows.len(), limit.min(4));
        assert_eq!(rows.truncated, truncated, "limit {limit}");
    }
}

#[test]
fn scan_over_a_unique_index() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    let mut store = Store::open(
        dir.path(),
        MAP_SIZE,
        &SPEC,
        clock.clone(),
        IdKeys::Fixed(&keys),
    )
    .unwrap();
    let db = Dbs::new(&store);
    let mut ids = Vec::new();
    for title in ["b", "a", "c"] {
        ids.push(
            store
                .write(|w| create_list(w, &db, title))
                .unwrap()
                .unwrap(),
        );
    }
    let rows = store
        .read(|r| {
            prefix_scan(
                r,
                &db.lists_by_title,
                &db.lists,
                &KeyBuf::new(),
                10,
                |_, _: &ListsRow| true,
                |id, row: ListsRow| (id, row.title),
            )
        })
        .unwrap();
    assert_eq!(
        rows.rows,
        [
            (ids[1], "a".to_string()),
            (ids[0], "b".to_string()),
            (ids[2], "c".to_string())
        ]
    );
    let one = store
        .read(|r| {
            prefix_scan(
                r,
                &db.lists_by_title,
                &db.lists,
                &KeyBuf::new().str("c"),
                10,
                |_, _: &ListsRow| true,
                |id, _| id,
            )
        })
        .unwrap();
    assert_eq!(one.rows, [ids[2]]);
}

#[test]
fn exists_checks() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db, list) = store_with(dir.path(), 1);
    store
        .read(|r| {
            assert!(key_exists(r, &db.lists, list)?);
            assert!(!key_exists(r, &db.lists, list ^ 1)?);
            assert!(prefix_exists(
                r,
                &db.todos_by_list,
                &KeyBuf::new().id(list)
            )?);
            assert!(!prefix_exists(
                r,
                &db.todos_by_list,
                &KeyBuf::new().id(list).bool(true)
            )?);
            assert!(!prefix_exists(
                r,
                &db.todos_by_list,
                &KeyBuf::new().id(list ^ 1)
            )?);
            assert!(prefix_exists(
                r,
                &db.lists_by_title,
                &KeyBuf::new().str("L")
            )?);
            assert!(!prefix_exists(
                r,
                &db.lists_by_title,
                &KeyBuf::new().str("M")
            )?);
            Ok(())
        })
        .unwrap();
}
