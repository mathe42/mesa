//! The safe API of `mesa-lmdb` (ADR 0019): transactions, databases, scans,
//! reset/renew, the rules of LMDB, and a test under load with many readers
//! and one writer.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use mesa_lmdb::{Db, Env, Error, Read};

const MAP: usize = 16 << 20;

fn env(dir: &Path) -> Env {
    Env::open(dir, MAP, 8).unwrap()
}

fn create(env: &Env, name: &str) -> Db {
    let mut w = env.write_txn().unwrap();
    let db = w.create_db(name).unwrap();
    w.commit().unwrap();
    db
}

#[test]
fn put_get_del_and_commit() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    let mut w = env.write_txn().unwrap();
    w.put(db, b"a", b"1").unwrap();
    w.put(db, b"b", b"").unwrap();
    assert_eq!(w.get(db, b"a").unwrap(), Some(&b"1"[..]));
    w.commit().unwrap();

    let r = env.read_txn().unwrap();
    assert_eq!(r.get(db, b"a").unwrap(), Some(&b"1"[..]));
    assert_eq!(r.get(db, b"b").unwrap(), Some(&b""[..]));
    assert_eq!(r.get(db, b"c").unwrap(), None);
    drop(r);

    let mut w = env.write_txn().unwrap();
    assert!(w.del(db, b"a").unwrap());
    assert!(!w.del(db, b"a").unwrap());
    w.abort();
    let r = env.read_txn().unwrap();
    assert_eq!(r.get(db, b"a").unwrap(), Some(&b"1"[..]), "abort discards");
}

#[test]
fn scans_from_a_start_and_by_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    let mut w = env.write_txn().unwrap();
    for k in ["a", "ab", "abc", "abd", "b", "ba"] {
        w.put(db, k.as_bytes(), k.to_uppercase().as_bytes())
            .unwrap();
    }
    w.commit().unwrap();
    let r = env.read_txn().unwrap();
    let keys = |it: mesa_lmdb::Iter<'_>| -> Vec<String> {
        it.map(|e| String::from_utf8(e.unwrap().0.to_vec()).unwrap())
            .collect()
    };
    assert_eq!(keys(r.prefix(db, b"ab").unwrap()), ["ab", "abc", "abd"]);
    assert_eq!(keys(r.prefix(db, b"").unwrap()).len(), 6);
    assert_eq!(keys(r.prefix(db, b"c").unwrap()), Vec::<String>::new());
    assert_eq!(keys(r.iter(db, b"abd").unwrap()), ["abd", "b", "ba"]);
    assert_eq!(keys(r.iter(db, b"").unwrap()).len(), 6);
    let (k, v) = r.prefix(db, b"ba").unwrap().next().unwrap().unwrap();
    assert_eq!((k, v), (&b"ba"[..], &b"BA"[..]));
}

#[test]
fn nested_transactions_commit_into_their_parent() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    let mut w = env.write_txn().unwrap();
    w.put(db, b"outer", b"1").unwrap();
    {
        let mut child = w.nested().unwrap();
        child.put(db, b"kept", b"1").unwrap();
        child.commit().unwrap();
    }
    {
        let mut child = w.nested().unwrap();
        child.put(db, b"dropped", b"1").unwrap();
        child.abort();
    }
    w.commit().unwrap();
    let r = env.read_txn().unwrap();
    assert!(r.get(db, b"outer").unwrap().is_some());
    assert!(r.get(db, b"kept").unwrap().is_some());
    assert!(r.get(db, b"dropped").unwrap().is_none());
}

#[test]
fn reset_and_renew_see_the_last_commit() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    let r = env.read_txn().unwrap();
    assert_eq!(r.get(db, b"k").unwrap(), None);
    let mut reset = r.reset();
    for i in 0..50u32 {
        // Writes come from another thread; this one renews.
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut w = env.write_txn().unwrap();
                w.put(db, b"k", &i.to_be_bytes()).unwrap();
                w.commit().unwrap();
            });
        });
        let r = reset.renew().unwrap();
        assert_eq!(r.get(db, b"k").unwrap(), Some(&i.to_be_bytes()[..]));
        reset = r.reset();
    }
}

#[test]
fn a_snapshot_stays_while_others_write() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    let r = env.read_txn().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut w = env.write_txn().unwrap();
            w.put(db, b"k", b"new").unwrap();
            w.commit().unwrap();
        });
    });
    assert_eq!(r.get(db, b"k").unwrap(), None, "the old snapshot");
}

#[test]
fn databases_open_by_name_and_main() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let mut r = env.read_txn().unwrap();
    assert_eq!(r.open_db(Some("missing")).unwrap(), None);
    let main = r.open_db(None).unwrap().unwrap();
    assert!(r.iter(main, b"").unwrap().next().is_none(), "empty");
    r.commit().unwrap();

    let t = create(&env, "t");
    let mut r = env.read_txn().unwrap();
    assert_eq!(r.open_db(Some("t")).unwrap(), Some(t));
    // The main database lists the named ones.
    let main = r.open_db(None).unwrap().unwrap();
    let names: Vec<_> = r.iter(main, b"").unwrap().map(|e| e.unwrap().0).collect();
    assert_eq!(names, [&b"t"[..]]);
}

#[test]
fn rules_of_lmdb_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let db = create(&env, "t");
    // Twice in one process: refused; after the last clone is gone: fine.
    assert!(matches!(
        Env::open(dir.path(), MAP, 8),
        Err(Error::AlreadyOpen(_))
    ));
    let other_dir = tempfile::tempdir().unwrap();
    let other = Env::open(other_dir.path(), MAP, 8).unwrap();
    // A handle of another environment.
    assert_eq!(
        other.read_txn().unwrap().get(db, b"k").err(),
        Some(Error::WrongEnv)
    );
    // Two read transactions in one thread: LMDB refuses the second.
    let first = env.read_txn().unwrap();
    let second = env.read_txn();
    assert!(second.is_err(), "MDB_BAD_RSLOT");
    drop(second);
    drop(first);
    // One transaction opens databases at a time.
    let mut r = env.read_txn().unwrap();
    r.open_db(Some("t")).unwrap();
    let mut w = env.write_txn().unwrap();
    assert_eq!(w.create_db("u").err(), Some(Error::DbiBusy));
    drop(w);
    drop(r);
    let clone = env.clone();
    drop(env);
    assert!(
        Env::open(dir.path(), MAP, 8).is_err(),
        "a clone keeps it open"
    );
    drop(clone);
    let again = Env::open(dir.path(), MAP, 8).unwrap();
    // A handle belongs to its environment, also after reopening.
    assert_eq!(
        again.read_txn().unwrap().get(db, b"x").err(),
        Some(Error::WrongEnv)
    );
    let mut r = again.read_txn().unwrap();
    let t = r.open_db(Some("t")).unwrap().unwrap();
    assert_eq!(r.get(t, b"x").unwrap(), None);
    // Messages: LMDB's own and the system's.
    assert!(Error::Mdb(-30798).to_string().contains("MDB_NOTFOUND"));
    assert!(Error::Mdb(2).to_string().contains("Code 2"));
}

#[test]
fn a_full_map_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::open(dir.path(), 1 << 20, 2).unwrap();
    let db = create(&env, "t");
    let mut w = env.write_txn().unwrap();
    let big = vec![7u8; 64 << 10];
    let err = (0..100u32)
        .map(|i| w.put(db, &i.to_be_bytes(), &big))
        .find_map(Result::err)
        .expect("the map fills up");
    assert_eq!(err, Error::MapFull, "{err}");
}

/// Many readers, some with reset/renew, and one writer. Every commit
/// writes a counter twice and one key per step under a prefix; a reader
/// must always see both counters equal and exactly as many keys as the
/// counter says, and never go back in time.
#[test]
fn many_readers_and_one_writer() {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::open(dir.path(), 64 << 20, 4).unwrap();
    let db = create(&env, "t");
    let done = AtomicBool::new(false);
    const COMMITS: u32 = 600;
    std::thread::scope(|s| {
        for reader in 0..8 {
            let (env, done) = (&env, &done);
            s.spawn(move || {
                let mut last = 0u32;
                let mut reset = None;
                let mut rounds = 0u32;
                while !done.load(Ordering::Acquire) || rounds < 5 {
                    rounds += 1;
                    let txn = match reset.take() {
                        Some(r) if reader % 2 == 0 => mesa_lmdb::ResetTxn::renew(r).unwrap(),
                        _ => env.read_txn().unwrap(),
                    };
                    let a = txn
                        .get(db, b"a")
                        .unwrap()
                        .map(|v| u32::from_be_bytes(v.try_into().unwrap()));
                    let b = txn
                        .get(db, b"b")
                        .unwrap()
                        .map(|v| u32::from_be_bytes(v.try_into().unwrap()));
                    assert_eq!(a, b, "reader {reader}: one commit, both counters");
                    let n = a.unwrap_or(0);
                    assert!(n >= last, "reader {reader}: back in time");
                    last = n;
                    let keys = txn.prefix(db, b"k/").unwrap().count() as u32;
                    assert_eq!(keys, n, "reader {reader}: keys of the snapshot");
                    reset = Some(txn.reset());
                }
            });
        }
        s.spawn(|| {
            for i in 1..=COMMITS {
                let mut w = env.write_txn().unwrap();
                w.put(db, b"a", &i.to_be_bytes()).unwrap();
                w.put(db, format!("k/{i:08}").as_bytes(), &[0u8; 100])
                    .unwrap();
                w.put(db, b"b", &i.to_be_bytes()).unwrap();
                w.commit().unwrap();
            }
            done.store(true, Ordering::Release);
        });
    });
    let r = env.read_txn().unwrap();
    assert_eq!(r.prefix(db, b"k/").unwrap().count() as u32, COMMITS);
}

/// What the group commit relies on (ADR 0023): a nested transaction that
/// runs out of map space is aborted and leaves its parent as it was; the
/// parent goes on, and its commit takes everything or nothing.
#[test]
fn map_full_in_a_nested_transaction_leaves_the_parent_usable() {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::open(dir.path(), 256 << 10, 4).unwrap();
    let db = create(&env, "t");
    let mut parent = env.write_txn().unwrap();
    parent.put(db, b"parent", b"p").unwrap();
    let mut n = 0u32;
    let mut children = 0;
    loop {
        let mut child = parent.nested().unwrap();
        let mut full = false;
        for _ in 0..4 {
            n += 1;
            match child.put(db, &n.to_be_bytes(), &[7u8; 700]) {
                Ok(()) => {}
                Err(e) => {
                    assert_eq!(e, Error::MapFull);
                    full = true;
                    break;
                }
            }
        }
        if full {
            child.abort();
            break;
        }
        child.commit().unwrap();
        children += 1;
    }
    assert!(children > 0);
    // The parent still sees its own writes and those of committed children,
    // and can write more.
    assert_eq!(parent.get(db, b"parent").unwrap(), Some(&b"p"[..]));
    assert!(parent.get(db, &1u32.to_be_bytes()).unwrap().is_some());
    parent.put(db, b"after", b"a").unwrap();
    let committed = parent.commit();
    let r = env.read_txn().unwrap();
    let entries = r.iter(db, b"").unwrap().count();
    match committed {
        // Everything of the committed children, nothing of the aborted one.
        Ok(()) => assert_eq!(entries, children * 4 + 2),
        Err(e) => {
            assert_eq!(e, Error::MapFull);
            assert_eq!(entries, 0, "a failed commit leaves nothing");
        }
    }
}
