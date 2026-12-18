//! The store: creating, reopening and refusing databases, the catalog,
//! atomic transactions and the monotone clock (`spec/storage.md`).

mod hand;

use std::path::Path;

use hand::*;
use mesa_clock::ManualClock;
use mesa_lmdb::Env;
use mesa_runtime::{IdKeys, Migration, RtError, Store, StoreSpec, TxnError, table_rows};

const MAP_SIZE: usize = 10 << 20;

fn keys(table: &str) -> [u8; 16] {
    let mut k = [0u8; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

fn open(dir: &Path, clock: &ManualClock) -> Store<ManualClock> {
    Store::open(dir, MAP_SIZE, &SPEC, clock.clone(), IdKeys::Fixed(&keys)).expect("opens")
}

fn new_list(store: &mut Store<ManualClock>, title: &str) -> Result<u64, CreateListError> {
    let db = Dbs::new(store);
    store
        .write(|w| create_list(w, &db, title))
        .expect("no runtime error")
}

#[test]
fn a_new_database_is_created_and_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(1_000);
    let id = {
        let mut store = open(dir.path(), &clock);
        assert_eq!(store.counter("lists").unwrap(), 0);
        assert_eq!(store.last_time().unwrap(), None);
        new_list(&mut store, "Einkauf").unwrap()
    };
    let store = open(dir.path(), &clock);
    let db = Dbs::new(&store);
    assert_eq!(store.counter("lists").unwrap(), 1);
    assert_eq!(store.counter("todos").unwrap(), 0);
    assert_eq!(store.last_time().unwrap(), Some(1_000));
    assert_eq!(id, db.lists.ids().id(1));
    assert_eq!(db.lists.ids().counter(id), 1);
    let rows: Vec<(u64, ListsRow)> = store.read(|r| table_rows(r, &db.lists)).unwrap();
    assert_eq!(
        rows,
        vec![(
            id,
            ListsRow {
                title: "Einkauf".into(),
                created: 1_000
            }
        )]
    );
}

#[test]
fn random_keys_differ_per_table_and_database_and_persist() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let clock = ManualClock::new(0);
    let random = |dir: &Path| {
        let store = Store::open(dir, MAP_SIZE, &SPEC, clock.clone(), IdKeys::Random).unwrap();
        let db = Dbs::new(&store);
        (db.lists.ids().key(), db.todos.ids().key())
    };
    let (lists_a, todos_a) = random(a.path());
    let (lists_b, _) = random(b.path());
    assert_ne!(lists_a, todos_a);
    assert_ne!(lists_a, lists_b);
    // Reopening keeps the stored keys; `Random` only applies to new
    // databases.
    assert_eq!(random(a.path()), (lists_a, todos_a));
}

#[test]
fn another_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    new_list(&mut open(dir.path(), &clock), "x").unwrap();
    let mut other = SPEC;
    other.schema_digest[0] ^= 1;
    let err = Store::open(dir.path(), MAP_SIZE, &other, clock.clone(), IdKeys::Random)
        .err()
        .expect("refused");
    assert!(matches!(err, RtError::SchemaMismatch { .. }), "{err}");
    assert!(err.to_string().contains("anderen Schema"), "{err}");
    // Nothing changed: the right schema still opens with its data.
    let store = open(dir.path(), &clock);
    assert_eq!(store.counter("lists").unwrap(), 1);
}

/// Writes into `_catalog` behind the store's back.
fn tamper(dir: &Path, key: &[u8], value: &[u8]) {
    let env = Env::open(dir, MAP_SIZE, 8).unwrap();
    let mut w = env.write_txn().unwrap();
    let catalog = w.create_db("_catalog").unwrap();
    w.put(catalog, key, value).unwrap();
    w.commit().unwrap();
}

#[test]
fn another_format_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    drop(open(dir.path(), &clock));
    tamper(dir.path(), b"format", &3u32.to_be_bytes());
    let err = Store::open(dir.path(), MAP_SIZE, &SPEC, clock, IdKeys::Random)
        .err()
        .expect("refused");
    assert!(
        matches!(
            err,
            RtError::Format {
                found: Some(3),
                expected: 2
            }
        ),
        "{err}"
    );
}

/// Format version 1 is refused with the way out (`spec/storage.md`,
/// section 7); `open_for_migration` takes it, and `migrate` turns it into
/// format version 2 (ADR 0020).
#[test]
fn format_version_1_needs_the_migration() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    drop(open(dir.path(), &clock));
    // As a store of format version 1 looks: its digest has no `include`.
    tamper(dir.path(), b"format", &1u32.to_be_bytes());
    tamper(dir.path(), b"schema", &SCHEMA_DIGEST_FORMAT1);
    let err = Store::open(dir.path(), MAP_SIZE, &SPEC, clock.clone(), IdKeys::Random)
        .err()
        .expect("refused");
    assert!(
        matches!(
            err,
            RtError::Format {
                found: Some(1),
                expected: 2
            }
        ),
        "{err}"
    );
    assert!(err.to_string().contains("--migrate"), "{err}");

    let Migration::Format1(mut store) =
        Store::open_for_migration(dir.path(), MAP_SIZE, &SPEC, clock.clone()).unwrap()
    else {
        panic!("format version 1 expected");
    };
    // A failing fill changes nothing.
    let err = store
        .migrate(|_| Err(RtError::Corrupt("Test".into())))
        .unwrap_err();
    assert!(matches!(err, RtError::Corrupt(_)), "{err}");
    drop(store);
    assert!(Store::open(dir.path(), MAP_SIZE, &SPEC, clock.clone(), IdKeys::Random).is_err());

    let Migration::Format1(mut store) =
        Store::open_for_migration(dir.path(), MAP_SIZE, &SPEC, clock.clone()).unwrap()
    else {
        panic!("format version 1 expected");
    };
    store.migrate(|_| Ok(())).unwrap();
    drop(store);
    Store::open(dir.path(), MAP_SIZE, &SPEC, clock.clone(), IdKeys::Random).unwrap();
    assert!(matches!(
        Store::open_for_migration(dir.path(), MAP_SIZE, &SPEC, clock).unwrap(),
        Migration::Current
    ));
}

/// The migration never creates a database, and refuses another schema.
#[test]
fn the_migration_refuses_what_it_cannot_turn() {
    let empty = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    assert!(matches!(
        Store::open_for_migration(empty.path(), MAP_SIZE, &SPEC, clock.clone()),
        Err(RtError::NotMesa(_))
    ));
    assert!(!empty.path().join("data.mdb").exists());

    let dir = tempfile::tempdir().unwrap();
    drop(open(dir.path(), &clock));
    tamper(dir.path(), b"format", &1u32.to_be_bytes());
    tamper(dir.path(), b"schema", &[7u8; 32]);
    assert!(matches!(
        Store::open_for_migration(dir.path(), MAP_SIZE, &SPEC, clock),
        Err(RtError::SchemaMismatch { .. })
    ));
}

#[test]
fn a_foreign_lmdb_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    {
        let env = Env::open(dir.path(), MAP_SIZE, 8).unwrap();
        let mut w = env.write_txn().unwrap();
        w.create_db("foreign").unwrap();
        w.commit().unwrap();
    }
    let err = Store::open(
        dir.path(),
        MAP_SIZE,
        &SPEC,
        ManualClock::new(0),
        IdKeys::Random,
    )
    .err()
    .expect("refused");
    assert!(matches!(err, RtError::NotMesa(_)), "{err}");
}

#[test]
fn a_broken_catalog_entry_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    drop(open(dir.path(), &clock));
    tamper(dir.path(), b"idkey/todos", &[1, 2, 3]);
    let err = Store::open(dir.path(), MAP_SIZE, &SPEC, clock, IdKeys::Random)
        .err()
        .expect("refused");
    assert!(matches!(err, RtError::Corrupt(_)), "{err}");
}

#[test]
fn an_abort_leaves_rows_counters_and_time_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(100);
    let mut store = open(dir.path(), &clock);
    new_list(&mut store, "Einkauf").unwrap();
    clock.set(200);
    // `next_id` runs before the conflict is found and is rolled back.
    assert_eq!(
        new_list(&mut store, "Einkauf"),
        Err(CreateListError::Conflict)
    );
    assert_eq!(new_list(&mut store, ""), Err(CreateListError::EmptyTitle));
    assert_eq!(store.counter("lists").unwrap(), 1);
    assert_eq!(store.last_time().unwrap(), Some(100));
    let db = Dbs::new(&store);
    let rows: Vec<(u64, ListsRow)> = store.read(|r| table_rows(r, &db.lists)).unwrap();
    assert_eq!(rows.len(), 1);
    // The next list gets counter 2.
    let id = new_list(&mut store, "Baumarkt").unwrap();
    assert_eq!(db.lists.ids().counter(id), 2);
    assert_eq!(store.last_time().unwrap(), Some(200));
}

#[test]
fn a_runtime_error_rolls_back_as_well() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(5);
    let mut store = open(dir.path(), &clock);
    let db = Dbs::new(&store);
    let result: Result<Result<u64, ()>, RtError> = store.write(|w| {
        w.next_id(&db.lists)?;
        Err(TxnError::Rt(RtError::Corrupt("Test".into())))
    });
    assert!(matches!(result, Err(RtError::Corrupt(_))));
    assert_eq!(store.counter("lists").unwrap(), 0);
    assert_eq!(store.last_time().unwrap(), None);
}

/// MVP concept, section 9: the clock is set back, `created` stays strictly
/// monotone, also across a restart.
#[test]
fn created_stays_strictly_monotone_when_the_clock_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(5_000);
    let mut created = Vec::new();
    {
        let mut store = open(dir.path(), &clock);
        for (t, title) in [(5_000, "a"), (10, "b"), (-3_000, "c"), (9_000, "d")] {
            clock.set(t);
            new_list(&mut store, title).unwrap();
        }
    }
    clock.set(0);
    let mut store = open(dir.path(), &clock);
    new_list(&mut store, "e").unwrap();
    let db = Dbs::new(&store);
    let mut rows: Vec<(u64, ListsRow)> = store.read(|r| table_rows(r, &db.lists)).unwrap();
    rows.sort_by_key(|(id, _)| db.lists.ids().counter(*id));
    created.extend(rows.iter().map(|(_, r)| r.created));
    assert_eq!(created, [5_000, 5_001, 5_002, 9_000, 9_001]);
}

/// The constants written by hand are those the L-IR of `todo.mesa` gives.
#[test]
fn the_hand_spec_matches_the_lir() {
    let src = include_str!("../../../examples/todo/todo.mesa");
    let file = mesa_syntax::parse(0, src).expect("parses");
    let program = mesa_check::check(vec![file]).expect("checks");
    let module = mesa_check::lower(
        &program,
        "todo",
        &[mesa_check::Source {
            name: "todo.mesa",
            text: src,
        }],
    );
    let schema = &module.schema;
    assert_eq!(mesa_ir::digest::schema_digest(schema), SCHEMA_DIGEST);
    let spec: &StoreSpec = &SPEC;
    assert_eq!(spec.tables.len(), schema.tables.len());
    for (t, lt) in spec.tables.iter().zip(&schema.tables) {
        assert_eq!(t.name, lt.name);
        let indexes: Vec<(&str, bool)> = t.indexes.iter().map(|i| (i.name, i.unique)).collect();
        let lir: Vec<(&str, bool)> = lt
            .indexes
            .iter()
            .map(|i| (i.name.as_str(), i.unique))
            .collect();
        assert_eq!(indexes, lir);
    }
}
