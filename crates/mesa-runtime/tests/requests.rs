//! The replay protection of `Store::execute` (`spec/protocol.md`,
//! section 5; `spec/storage.md`, section 6): one effect per request ID,
//! the same response on every repetition, also after a restart and also
//! for an abort.

mod hand;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use hand::*;
use mesa_clock::Clock;
use mesa_proto::frame::{ErrorCode, RequestId, Response, Status};
use mesa_proto::ids::abort_code;
use mesa_runtime::{IdKeys, Outcome, RtError, Store, TxnError, Write, table_rows};

const MAP_SIZE: usize = 10 << 20;
const CREATE_LIST: u32 = 0xf152_2acd;

/// A clock that counts how often it is read.
#[derive(Clone, Default)]
struct CountingClock {
    time: Arc<AtomicI64>,
    reads: Arc<AtomicUsize>,
}

impl Clock for CountingClock {
    fn now(&mut self) -> i64 {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.time.load(Ordering::SeqCst)
    }
}

impl CountingClock {
    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

fn keys(table: &str) -> [u8; 16] {
    let mut k = [3u8; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

fn open(dir: &Path, clock: &CountingClock) -> Store<CountingClock> {
    Store::open(dir, MAP_SIZE, &SPEC, clock.clone(), IdKeys::Fixed(&keys)).unwrap()
}

fn rid(n: u8) -> RequestId {
    let mut id = [0u8; 16];
    id[15] = n;
    RequestId(id)
}

/// `create_list` as the server runs it: the outcome as response parts.
fn body(db: &Dbs, title: &str) -> impl FnOnce(&mut Write<'_>) -> Result<Outcome, RtError> {
    move |w| match create_list(w, db, title) {
        Ok(id) => Ok(Outcome::Done(id.to_be_bytes().to_vec(), 0)),
        Err(TxnError::Abort(e)) => Ok(Outcome::Aborted(abort_code(&format!("{e:?}")))),
        Err(TxnError::Rt(e)) => Err(e),
    }
}

fn run(store: &mut Store<CountingClock>, id: RequestId, title: &str) -> Response {
    let db = Dbs::new(store);
    let fp = mesa_proto::payload::fingerprint(title.as_bytes());
    store
        .execute(&id, CREATE_LIST, &fp, body(&db, title))
        .unwrap()
}

fn lists(store: &Store<CountingClock>) -> usize {
    let db = Dbs::new(store);
    store
        .read(|r| table_rows::<ListsRow>(r, &db.lists))
        .unwrap()
        .len()
}

#[test]
fn a_repetition_returns_the_stored_response_without_running() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    clock.time.store(100, Ordering::SeqCst);
    let mut store = open(dir.path(), &clock);

    let first = run(&mut store, rid(1), "Einkauf");
    assert_eq!(first.status, Status::Ok);
    assert_eq!(clock.reads(), 1);
    assert_eq!(store.counter("lists").unwrap(), 1);

    let again = run(&mut store, rid(1), "Einkauf");
    assert_eq!(again, first, "byte for byte the same response");
    assert_eq!(clock.reads(), 1, "a repetition does not read the clock");
    assert_eq!(store.counter("lists").unwrap(), 1, "and has no effect");
    assert_eq!(lists(&store), 1);
    assert_eq!(store.last_time().unwrap(), Some(100));
}

#[test]
fn reuse_with_other_parameters_or_method_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    let mut store = open(dir.path(), &clock);
    run(&mut store, rid(1), "A");

    let other = run(&mut store, rid(1), "B");
    assert_eq!(other.status, Status::Error);
    assert_eq!(other.code, ErrorCode::RequestIdReused as u32);

    let db = Dbs::new(&store);
    let fp = mesa_proto::payload::fingerprint(b"A");
    let other_method = store
        .execute(&rid(1), CREATE_LIST ^ 1, &fp, body(&db, "A"))
        .unwrap();
    assert_eq!(other_method.code, ErrorCode::RequestIdReused as u32);

    assert_eq!(clock.reads(), 1);
    assert_eq!(lists(&store), 1);
    // The original still replays.
    assert_eq!(run(&mut store, rid(1), "A").status, Status::Ok);
}

#[test]
fn an_abort_is_stored_and_replayed_even_after_the_data_changed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    clock.time.store(50, Ordering::SeqCst);
    let mut store = open(dir.path(), &clock);
    run(&mut store, rid(1), "A");
    let last = store.last_time().unwrap();

    // Conflict: the insert ran in the nested transaction and is discarded,
    // counter and last time included.
    clock.time.store(60, Ordering::SeqCst);
    let conflict = run(&mut store, rid(2), "A");
    assert_eq!(conflict, Response::abort(1), "Conflict has code 1");
    assert_eq!(store.counter("lists").unwrap(), 1);
    assert_eq!(store.last_time().unwrap(), last);
    assert_eq!(lists(&store), 1);

    // The data change: list "A" goes away (by hand, the hand-written
    // functions have no `delete_list`).
    let db = Dbs::new(&store);
    let ids: Vec<u64> = store
        .read(|r| table_rows::<ListsRow>(r, &db.lists))
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    store
        .write(|w| -> Result<(), TxnError<()>> {
            let row: ListsRow = w.get_row(&db.lists, ids[0])?.unwrap();
            w.unique_remove(&db.lists_by_title, &lists_by_title_key(&row))?;
            w.delete_row(&db.lists, ids[0])?;
            Ok(())
        })
        .unwrap()
        .unwrap();
    assert_eq!(lists(&store), 0);

    // Now "A" would succeed, but the repetition answers the stored abort.
    assert_eq!(run(&mut store, rid(2), "A"), Response::abort(1));
    assert_eq!(lists(&store), 0);
}

#[test]
fn entries_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    let (ok, abort) = {
        let mut store = open(dir.path(), &clock);
        (run(&mut store, rid(7), "X"), run(&mut store, rid(8), ""))
    };
    assert_eq!(abort.status, Status::Abort);
    assert_eq!(abort.code, abort_code("EmptyTitle"));
    let reads = clock.reads();
    let mut store = open(dir.path(), &clock);
    assert_eq!(run(&mut store, rid(7), "X"), ok);
    assert_eq!(run(&mut store, rid(8), ""), abort);
    assert_eq!(clock.reads(), reads);
    assert_eq!(lists(&store), 1);
}

#[test]
fn a_runtime_error_leaves_no_entry() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    let mut store = open(dir.path(), &clock);
    let fp = [0u8; 32];
    let db = Dbs::new(&store);
    let err = store.execute(&rid(9), CREATE_LIST, &fp, |w| {
        create_list(w, &db, "boom").map_err(|_| RtError::Corrupt("x".into()))?;
        Err(RtError::Corrupt("im Test".into()))
    });
    assert!(err.is_err());
    assert_eq!(lists(&store), 0, "the insert was discarded");
    assert_eq!(store.counter("lists").unwrap(), 0);
    // The request ID is free: the call can be repeated.
    let fp = mesa_proto::payload::fingerprint(b"ok");
    let ok = store
        .execute(&rid(9), CREATE_LIST, &fp, body(&db, "ok"))
        .unwrap();
    assert_eq!(ok.status, Status::Ok);
}

#[test]
fn request_entries_list_what_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let clock = CountingClock::default();
    clock.time.store(42, Ordering::SeqCst);
    let mut store = open(dir.path(), &clock);
    assert!(store.request_entries().unwrap().is_empty());
    let ok = run(&mut store, rid(2), "X");
    let abort = run(&mut store, rid(1), "");
    let reads = clock.reads();
    let entries = store.request_entries().unwrap();
    assert_eq!(
        clock.reads(),
        reads,
        "reading entries does not read the clock"
    );
    assert_eq!(entries.len(), 2);
    // In key order: rid(1) before rid(2).
    assert_eq!(entries[0].0, rid(1));
    assert_eq!(entries[0].1.response, abort);
    assert_eq!(entries[1].0, rid(2));
    assert_eq!(entries[1].1.response, ok);
    assert_eq!(entries[1].1.method, CREATE_LIST);
    assert_eq!(entries[1].1.time, 42);
    assert_eq!(
        entries[1].1.fingerprint,
        mesa_proto::payload::fingerprint(b"X")
    );
    // The abort has the time the transaction would have had.
    assert_eq!(entries[0].1.time, 43);
}
