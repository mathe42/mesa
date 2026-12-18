//! A store written by the state with heed reads the same through
//! `mesa-lmdb` and can be written on (ADR 0019): the fixture
//! `fixtures/heed-0.23/` against its dump. It has format version 1, so it
//! is migrated first (ADR 0020).

use std::path::Path;

use mesa_clock::ManualClock;
use mesa_diff::compat::{check_values, dump};
use mesa_diff::{InProcess, MAP_SIZE, create_store};
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher, Migration, RtError, Service, Store};
use todo_client::{Priority, RequestId, TodoClient};

fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/heed-0.23")
}

#[test]
fn a_store_of_heed_reads_the_same() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture().join("data.mdb"), dir.path().join("data.mdb")).unwrap();
    let expected = std::fs::read_to_string(fixture().join("expected.txt"))
        .unwrap()
        .replace("\r\n", "\n");

    let spec = <todo_server::Server as Service>::SPEC;
    let refused = Store::open(
        dir.path(),
        MAP_SIZE,
        &spec,
        ManualClock::new(0),
        mesa_runtime::IdKeys::Random,
    )
    .err()
    .expect("format version 1 is refused");
    assert!(
        matches!(refused, RtError::Format { found: Some(1), .. }),
        "{refused}"
    );
    match Store::open_for_migration(dir.path(), MAP_SIZE, &spec, ManualClock::new(0)).unwrap() {
        Migration::Format1(mut store) => {
            let db = todo_server::Dbs::new(&store);
            store
                .migrate(|w| todo_server::migrate_values(&db, w))
                .unwrap();
        }
        Migration::Current => panic!("the fixture has format version 1"),
    }

    let store = create_store(dir.path(), ManualClock::new(0));
    assert_eq!(dump(&store), expected);
    check_values(&store).unwrap();

    // Queries through the server read it, and it takes new writes.
    let (d, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let c = TodoClient::with_exchange(InProcess(d.clone()));
    let lists = c.all_lists().unwrap();
    assert_eq!(lists.len(), 3);
    let open = c.open_todos(lists[0].id).unwrap();
    assert!(!open.is_empty());
    let id = c
        .add_todo(RequestId::new(), lists[0].id, "neu", Priority::High, None)
        .unwrap();
    assert_eq!(c.get_todo(id).unwrap().unwrap().title, "neu");
    drop(c);
    drop(d);
    writer.join().unwrap();

    let store = create_store(dir.path(), ManualClock::new(0));
    let after = dump(&store);
    check_values(&store).unwrap();
    assert!(after.contains("\"neu\""));
    assert!(
        after.starts_with("counter lists 3\ncounter todos 25\n"),
        "{after}"
    );
}
