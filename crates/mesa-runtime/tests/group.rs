//! Groups of transactions in one commit (ADR 0023), on the store: each
//! runs as `Store::execute` would, after the ones before it in the same
//! group; aborts and runtime errors stay with their transaction; the
//! commit takes all or nothing.

mod hand;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use hand::*;
use mesa_clock::Clock;
use mesa_proto::frame::{ErrorCode, RequestId, Response, Status};
use mesa_proto::ids::abort_code;
use mesa_runtime::{IdKeys, Outcome, RequestEntry, RtError, Store, TxnError, Write, table_rows};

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

fn keys(table: &str) -> [u8; 16] {
    let mut k = [3u8; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

fn open(dir: &Path, map: usize, clock: &CountingClock) -> Store<CountingClock> {
    Store::open(dir, map, &SPEC, clock.clone(), IdKeys::Fixed(&keys)).unwrap()
}

fn rid(n: u8) -> RequestId {
    let mut id = [0u8; 16];
    id[15] = n;
    RequestId(id)
}

fn fp(title: &str) -> [u8; 32] {
    mesa_proto::payload::fingerprint(title.as_bytes())
}

/// `create_list` as the server runs it.
fn body(db: &Dbs, title: &str) -> impl FnOnce(&mut Write<'_>) -> Result<Outcome, RtError> {
    move |w| match create_list(w, db, title) {
        Ok(id) => Ok(Outcome::Done(id.to_be_bytes().to_vec(), 0)),
        Err(TxnError::Abort(e)) => Ok(Outcome::Aborted(abort_code(&format!("{e:?}")))),
        Err(TxnError::Rt(e)) => Err(e),
    }
}

fn lists(store: &Store<CountingClock>) -> Vec<String> {
    let db = Dbs::new(store);
    store
        .read(|r| table_rows::<ListsRow>(r, &db.lists))
        .unwrap()
        .into_iter()
        .map(|(_, r)| r.title)
        .collect()
}

const MAP: usize = 10 << 20;

/// Calls of `create_list`: request ID and title.
const MIXED: &[(u8, &str)] = &[
    (1, "A"),
    (2, ""),  // EmptyTitle
    (3, "A"), // Conflict with 1 in the same group
    (4, "B"),
    (1, "A"), // repetition of 1 in the same group
    (5, "C"),
    (5, "D"), // the ID of 5 with other parameters
];

#[test]
fn a_group_writes_byte_for_byte_what_serial_execution_writes() {
    let clock = CountingClock::default();
    clock.time.store(100, Ordering::SeqCst);

    // Serially, one commit each.
    let serial_dir = tempfile::tempdir().unwrap();
    let mut serial = open(serial_dir.path(), MAP, &clock);
    let db = Dbs::new(&serial);
    let expected: Vec<Response> = MIXED
        .iter()
        .map(|&(n, t)| {
            serial
                .execute(&rid(n), CREATE_LIST, &fp(t), body(&db, t))
                .unwrap()
        })
        .collect();
    let serial_reads = clock.reads.swap(0, Ordering::SeqCst);

    // As one group.
    let group_dir = tempfile::tempdir().unwrap();
    let mut grouped = open(group_dir.path(), MAP, &clock);
    let db = Dbs::new(&grouped);
    let mut group = grouped.group().unwrap();
    let got: Vec<Response> = MIXED
        .iter()
        .map(|&(n, t)| {
            group
                .execute(&rid(n), CREATE_LIST, &fp(t), body(&db, t))
                .unwrap()
                .unwrap()
        })
        .collect();
    group.commit().unwrap();

    assert_eq!(got, expected);
    assert_eq!(clock.reads.load(Ordering::SeqCst), serial_reads);
    assert_eq!(got[0].status, Status::Ok);
    assert_eq!(got[1], Response::abort(abort_code("EmptyTitle")));
    assert_eq!(got[2], Response::abort(abort_code("Conflict")));
    assert_eq!(got[3].status, Status::Ok);
    assert_eq!(got[4], got[0], "the repetition answers the stored response");
    assert_eq!(got[6].code, ErrorCode::RequestIdReused as u32);

    // The same entries, times, counters and rows.
    let entries = |s: &Store<CountingClock>| -> Vec<(RequestId, RequestEntry)> {
        s.request_entries().unwrap()
    };
    assert_eq!(entries(&grouped), entries(&serial));
    assert_eq!(entries(&grouped).len(), 5);
    assert_eq!(grouped.last_time().unwrap(), serial.last_time().unwrap());
    assert_eq!(grouped.counter("lists").unwrap(), 3);
    assert_eq!(lists(&grouped), lists(&serial));
    // An abort in the group has the time the next success gets.
    let times: Vec<i64> = entries(&grouped).iter().map(|(_, e)| e.time).collect();
    assert_eq!(times, vec![100, 101, 101, 101, 102]);
}

#[test]
fn a_runtime_error_stays_with_its_transaction() {
    let clock = CountingClock::default();
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), MAP, &clock);
    let db = Dbs::new(&store);
    let mut group = store.group().unwrap();
    let a = group
        .execute(&rid(1), CREATE_LIST, &fp("A"), body(&db, "A"))
        .unwrap()
        .unwrap();
    let failed = group
        .execute(&rid(2), CREATE_LIST, &fp("boom"), |w| {
            create_list(w, &db, "boom").map_err(|_| RtError::Corrupt("x".into()))?;
            Err(RtError::Corrupt("im Test".into()))
        })
        .unwrap();
    assert!(failed.is_err());
    let c = group
        .execute(&rid(3), CREATE_LIST, &fp("C"), body(&db, "C"))
        .unwrap()
        .unwrap();
    group.commit().unwrap();
    assert_eq!((a.status, c.status), (Status::Ok, Status::Ok));
    assert_eq!(lists(&store), vec!["A", "C"]);
    assert_eq!(
        store.counter("lists").unwrap(),
        2,
        "the counter of 2 is gone"
    );
    let ids: Vec<RequestId> = store
        .request_entries()
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec![rid(1), rid(3)], "no entry for the failed one");
}

#[test]
fn a_group_dropped_without_commit_leaves_nothing() {
    let clock = CountingClock::default();
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), MAP, &clock);
    let db = Dbs::new(&store);
    let mut group = store.group().unwrap();
    for (n, t) in [(1, "A"), (2, "B")] {
        group
            .execute(&rid(n), CREATE_LIST, &fp(t), body(&db, t))
            .unwrap()
            .unwrap();
    }
    drop(group);
    assert!(lists(&store).is_empty());
    assert!(store.request_entries().unwrap().is_empty());
    assert_eq!(store.last_time().unwrap(), None);
}

/// Groups of new lists with long titles until the map is full: every
/// transaction is either in the store with its entry and the answer it got,
/// or not at all; a failed commit leaves nothing of its group.
#[test]
fn map_full_in_a_group_leaves_all_or_nothing() {
    let clock = CountingClock::default();
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 256 << 10, &clock);
    let db = Dbs::new(&store);
    let mut n = 0u32;
    let mut failed_commits = 0;
    let mut failed_bodies = 0;
    let mut committed = 0;
    for _round in 0..200 {
        let before = lists(&store).len();
        let entries_before = store.request_entries().unwrap().len();
        let mut group = store.group().unwrap();
        let mut answers = Vec::new();
        for _ in 0..8 {
            n += 1;
            let title = format!("{n:06}-{}", "x".repeat(300));
            let mut id = [0u8; 16];
            id[12..].copy_from_slice(&n.to_be_bytes());
            let id = RequestId(id);
            let answer = group
                .execute(&id, CREATE_LIST, &fp(&title), body(&db, &title))
                .unwrap();
            answers.push((id, title, answer));
        }
        let result = group.commit();
        let now: Vec<String> = lists(&store);
        let entries = store.request_entries().unwrap();
        match result {
            Ok(()) => {
                committed += 1;
                for (id, title, answer) in &answers {
                    let stored = entries.iter().find(|(e, _)| e == id);
                    match answer {
                        Ok(response) => {
                            assert_eq!(response.status, Status::Ok);
                            assert_eq!(&stored.unwrap().1.response, response);
                            assert!(now.contains(title));
                        }
                        Err(e) => {
                            assert!(matches!(e, RtError::Lmdb(mesa_lmdb::Error::MapFull)));
                            failed_bodies += 1;
                            assert!(stored.is_none());
                            assert!(!now.contains(title));
                        }
                    }
                }
            }
            Err(e) => {
                assert_eq!(e, mesa_lmdb::Error::MapFull);
                failed_commits += 1;
                assert_eq!(now.len(), before, "nothing of the group is visible");
                assert_eq!(entries.len(), entries_before, "no request ID is taken");
                break;
            }
        }
    }
    assert!(committed > 0);
    assert!(failed_commits + failed_bodies > 0, "the map was never full");
}
