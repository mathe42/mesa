//! The LMDB binding of Mesa (ADR 0019): a narrow, safe API over the C
//! library in `lmdb-master-sys`, with exactly what Mesa needs.
//!
//! - [`Env`]: an environment, opened once per process;
//! - [`Db`]: a handle to a named database or the main database;
//! - [`RoTxn`], [`RwTxn`]: read and write transactions, the write
//!   transaction also nested; a read transaction can be reset and renewed
//!   ([`RoTxn::reset`], [`ResetTxn::renew`]);
//! - [`Read::get`], [`RwTxn::put`], [`RwTxn::del`], and [`Iter`], a cursor
//!   over keys from a start or with a prefix.
//!
//! This is the only crate of Mesa with `unsafe` code. Its rules: every
//! block carries a `// SAFETY:` comment, no raw pointer and no `unsafe fn`
//! leaves the crate, and lifetimes tie every byte slice to the
//! transaction it came from.
//!
//! The same steps done right (the counterparts of the examples that must
//! not compile, below):
//!
//! ```
//! # use mesa_lmdb::{Env, Read};
//! # fn f(env: &Env, db: mesa_lmdb::Db) {
//! let txn = env.read_txn().unwrap();
//! let value = txn.get(db, b"k").unwrap().map(<[u8]>::to_vec);
//! drop(txn);
//! println!("{value:?}");
//!
//! let mut txn = env.write_txn().unwrap();
//! let value = txn.get(db, b"k").unwrap().map(<[u8]>::to_vec);
//! txn.put(db, b"k", b"v").unwrap();
//! println!("{value:?}");
//! drop(txn);
//!
//! let txn = env.read_txn().unwrap();
//! let first = txn.iter(db, b"").unwrap().next().map(|e| e.map(|(k, _)| k.to_vec()));
//! let reset = txn.reset();
//! println!("{first:?}");
//! drop(reset);
//!
//! let mut parent = env.write_txn().unwrap();
//! let child = parent.nested().unwrap();
//! child.commit().unwrap();
//! parent.commit().unwrap();
//!
//! std::thread::scope(|s| {
//!     s.spawn(|| drop(env.read_txn().unwrap()));
//! });
//! # }
//! ```
//!
//! **Bytes do not outlive their transaction.** LMDB keeps returned data
//! valid until the transaction ends, and in a write transaction until the
//! next write. A slice borrows the transaction, and writing needs
//! `&mut`:
//!
//! ```compile_fail
//! # use mesa_lmdb::{Env, Read};
//! # fn f(env: &Env, db: mesa_lmdb::Db) {
//! let txn = env.read_txn().unwrap();
//! let value = txn.get(db, b"k").unwrap();
//! drop(txn);
//! println!("{value:?}"); // the slice cannot outlive the transaction
//! # }
//! ```
//!
//! ```compile_fail
//! # use mesa_lmdb::{Env, Read};
//! # fn f(env: &Env, db: mesa_lmdb::Db) {
//! let mut txn = env.write_txn().unwrap();
//! let value = txn.get(db, b"k").unwrap();
//! txn.put(db, b"k", b"v").unwrap(); // no write while a slice is alive
//! println!("{value:?}");
//! # }
//! ```
//!
//! ```compile_fail
//! # use mesa_lmdb::{Env, Read};
//! # fn f(env: &Env, db: mesa_lmdb::Db) {
//! let txn = env.read_txn().unwrap();
//! let mut it = txn.iter(db, b"").unwrap();
//! let first = it.next();
//! let reset = txn.reset(); // reset ends the snapshot the slices point into
//! println!("{first:?}");
//! # drop(reset);
//! # }
//! ```
//!
//! ```compile_fail
//! # use mesa_lmdb::Env;
//! # fn f(env: &Env) {
//! let mut parent = env.write_txn().unwrap();
//! let child = parent.nested().unwrap();
//! parent.commit().unwrap(); // the parent is borrowed by its child
//! # drop(child);
//! # }
//! ```
//!
//! ```compile_fail
//! # use mesa_lmdb::Env;
//! # fn f(env: &Env) {
//! let txn = env.read_txn().unwrap();
//! // A read transaction belongs to its thread (no MDB_NOTLS).
//! std::thread::scope(|s| {
//!     s.spawn(move || drop(txn));
//! });
//! # }
//! ```
//!
//! **Threads.** The environment is opened without `MDB_NOTLS`, as Mesa
//! always did: a read transaction is tied to its thread ([`RoTxn`] and
//! [`ResetTxn`] are not `Send`), and a thread holds at most one active read
//! transaction (LMDB refuses a second with `MDB_BAD_RSLOT`, an error, not
//! undefined behaviour). A write transaction stays on its thread too; LMDB
//! lets one writer in at a time. [`Env`] is `Send` and `Sync`.

#![deny(unsafe_op_in_unsafe_fn)]

use std::collections::HashSet;
use std::ffi::{CStr, CString, c_uint, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use lmdb_master_sys as ffi;

/// An error of LMDB, or of this binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// `MDB_MAP_FULL`: the map size is used up; the write transaction
    /// cannot go on.
    MapFull,
    /// LMDB returned this code.
    Mdb(i32),
    /// The environment at this path is already open in this process; LMDB
    /// forbids opening it twice.
    AlreadyOpen(PathBuf),
    /// The path cannot be used (missing, or not UTF-8).
    Path(String),
    /// A database handle of another environment.
    WrongEnv,
    /// Another transaction of the environment is opening databases; LMDB
    /// allows only one at a time.
    DbiBusy,
}

impl Error {
    /// The error of an LMDB return code other than success.
    fn from_code(code: i32) -> Error {
        if code == ffi::MDB_MAP_FULL {
            Error::MapFull
        } else {
            Error::Mdb(code)
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::MapFull => write!(
                f,
                "die Map ist voll (MDB_MAP_FULL); eine größere Map-Größe ist nötig"
            ),
            Error::Mdb(code) if (ffi::MDB_KEYEXIST..=ffi::MDB_LAST_ERRCODE).contains(code) => {
                // SAFETY: for the codes of LMDB itself, mdb_strerror returns
                // a pointer into a static table of NUL-terminated strings
                // (for system codes it would use a buffer on its own stack
                // under Windows, so those take the path below).
                let text = unsafe { CStr::from_ptr(ffi::mdb_strerror(*code)) };
                write!(f, "{} (Code {code})", text.to_string_lossy())
            }
            Error::Mdb(code) => write!(
                f,
                "{} (Code {code})",
                std::io::Error::from_raw_os_error(*code)
            ),
            Error::AlreadyOpen(p) => write!(
                f,
                "die Umgebung {} ist in diesem Prozess schon geöffnet",
                p.display()
            ),
            Error::Path(m) => write!(f, "Pfad: {m}"),
            Error::WrongEnv => write!(f, "Datenbank-Handle einer anderen Umgebung"),
            Error::DbiBusy => write!(
                f,
                "eine andere Transaktion öffnet gerade Datenbanken dieser Umgebung"
            ),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn check(code: i32) -> Result<()> {
    if code == ffi::MDB_SUCCESS {
        Ok(())
    } else {
        Err(Error::from_code(code))
    }
}

/// The canonical paths of the environments open in this process.
fn opened() -> &'static Mutex<HashSet<PathBuf>> {
    static OPENED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    OPENED.get_or_init(Default::default)
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Inner {
    ptr: *mut ffi::MDB_env,
    path: PathBuf,
    id: u64,
    /// Held by the one transaction that opens databases (LMDB: "must not be
    /// called from multiple concurrent transactions in the same process").
    dbi: Mutex<()>,
}

// SAFETY: an MDB_env may be used from several threads at once; LMDB
// synchronises its shared state itself (reader table, writer mutex). The
// only process-wide state that is not, opening database handles, is
// guarded by `dbi`.
unsafe impl Send for Inner {}
// SAFETY: as above.
unsafe impl Sync for Inner {}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: the pointer came from mdb_env_create and was opened; every
        // transaction borrows an `Env` that holds this `Inner`, so none is
        // alive any more; closing happens exactly once.
        unsafe { ffi::mdb_env_close(self.ptr) };
        opened()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.path);
    }
}

/// An open LMDB environment. Cheap to clone; closed when the last clone is
/// dropped.
#[derive(Clone)]
pub struct Env {
    inner: Arc<Inner>,
}

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env")
            .field("path", &self.inner.path)
            .finish()
    }
}

/// The path as LMDB takes it: canonical, UTF-8; under Windows without the
/// `\\?\` prefix of `canonicalize`, which LMDB does not understand.
fn lmdb_path(dir: &Path) -> Result<(PathBuf, CString)> {
    let canonical = dir
        .canonicalize()
        .map_err(|e| Error::Path(format!("{}: {e}", dir.display())))?;
    let text = canonical
        .to_str()
        .ok_or_else(|| Error::Path(format!("{} ist kein UTF-8", canonical.display())))?;
    let text = if cfg!(windows) {
        text.strip_prefix(r"\\?\")
            .filter(|t| !t.starts_with("UNC"))
            .unwrap_or(text)
    } else {
        text
    };
    let c =
        CString::new(text).map_err(|_| Error::Path(format!("{text} enthält ein NUL-Zeichen")))?;
    Ok((canonical, c))
}

impl Env {
    /// Opens (and creates, if empty) the environment in the existing
    /// directory `dir`: files `data.mdb` and `lock.mdb`, no flags (no
    /// `MDB_NOTLS`, synchronous commits), mode `0o600`, this map size and
    /// room for `max_dbs` named databases.
    ///
    /// **Precondition, not checked:** LMDB maps `data.mdb` into memory. If
    /// anything outside LMDB modifies the file or the lock file while it is
    /// mapped, reads are undefined behaviour. Mesa requires that the data
    /// directory belongs to the Mesa server alone, is not on a network file
    /// system and is only changed through LMDB (`spec/storage.md`, section
    /// 1; ADR 0013 and 0019). Opening the same directory twice in one
    /// process is refused here ([`Error::AlreadyOpen`]).
    pub fn open(dir: &Path, map_size: usize, max_dbs: u32) -> Result<Env> {
        let (canonical, c_path) = lmdb_path(dir)?;
        let mut opened = opened().lock().unwrap_or_else(|p| p.into_inner());
        if opened.contains(&canonical) {
            return Err(Error::AlreadyOpen(canonical));
        }
        let mut env: *mut ffi::MDB_env = ptr::null_mut();
        // SAFETY: mdb_env_create writes a new handle into `env`; on error
        // nothing is allocated.
        check(unsafe { ffi::mdb_env_create(&mut env) })?;
        // SAFETY: `env` is a fresh handle, not yet opened, as mdb_env_set_*
        // require; `c_path` is a valid NUL-terminated string that outlives
        // the call. The precondition on the mapped file is the documented
        // one of this function. On any error the handle is closed and
        // never used again.
        let result = unsafe {
            let r = ffi::mdb_env_set_mapsize(env, map_size);
            let r = if r == 0 {
                ffi::mdb_env_set_maxdbs(env, max_dbs)
            } else {
                r
            };
            let r = if r == 0 {
                ffi::mdb_env_open(env, c_path.as_ptr(), 0, 0o600 as ffi::mdb_mode_t)
            } else {
                r
            };
            if r != 0 {
                ffi::mdb_env_close(env);
            }
            r
        };
        check(result)?;
        opened.insert(canonical.clone());
        Ok(Env {
            inner: Arc::new(Inner {
                ptr: env,
                path: canonical,
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                dbi: Mutex::new(()),
            }),
        })
    }

    /// The canonical path of the environment.
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    fn begin(&self, parent: *mut ffi::MDB_txn, flags: c_uint) -> Result<*mut ffi::MDB_txn> {
        let mut txn: *mut ffi::MDB_txn = ptr::null_mut();
        // SAFETY: the environment is open while `self` lives; `parent` is
        // null or a live write transaction of this environment that the
        // caller borrows exclusively for the child's lifetime.
        check(unsafe { ffi::mdb_txn_begin(self.inner.ptr, parent, flags, &mut txn) })?;
        Ok(txn)
    }

    /// A read transaction: the last committed state. One per thread at a
    /// time.
    pub fn read_txn(&self) -> Result<RoTxn<'_>> {
        Ok(RoTxn {
            env: self,
            ptr: self.begin(ptr::null_mut(), ffi::MDB_RDONLY)?,
            dbi: None,
            _thread: PhantomData,
        })
    }

    /// The write transaction; it waits while another one is running.
    pub fn write_txn(&self) -> Result<RwTxn<'_>> {
        Ok(RwTxn {
            env: self,
            ptr: self.begin(ptr::null_mut(), 0)?,
            dbi: None,
            _parent: PhantomData,
        })
    }
}

/// A handle to a database of an environment. A plain value: using it with
/// the wrong environment is refused, after an aborted open LMDB refuses
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Db {
    dbi: ffi::MDB_dbi,
    env: u64,
}

/// What every transaction can do: read.
pub trait Read: sealed::Sealed {
    /// The value of `key`, borrowed from the transaction.
    fn get<'t>(&'t self, db: Db, key: &[u8]) -> Result<Option<&'t [u8]>> {
        let (txn, dbi) = self.raw(db)?;
        let mut k = val(key);
        let mut v = val(&[]);
        // SAFETY: `txn` is live while `self` is borrowed; `k` points into
        // `key`, which outlives the call; LMDB checks the handle.
        let r = unsafe { ffi::mdb_get(txn, dbi, &mut k, &mut v) };
        if r == ffi::MDB_NOTFOUND {
            return Ok(None);
        }
        check(r)?;
        // SAFETY: on success `v` points to `mv_size` bytes in the map that
        // stay valid until the transaction ends, or for a write
        // transaction until its next write; the slice borrows `self`, and
        // writing needs `&mut self`.
        Ok(Some(unsafe { slice(&v) }))
    }

    /// All entries with key `>= start` (from the first if `start` is
    /// empty), in key order.
    fn iter<'t>(&'t self, db: Db, start: &[u8]) -> Result<Iter<'t>> {
        Iter::open(self, db, start, false)
    }

    /// All entries whose key starts with `prefix` (all of them if it is
    /// empty), in key order.
    fn prefix<'t>(&'t self, db: Db, prefix: &[u8]) -> Result<Iter<'t>> {
        Iter::open(self, db, prefix, true)
    }

    /// Opens a database by name (`None`: the main database); `None` if it
    /// does not exist. The handle is usable by other transactions once this
    /// one commits ([`RoTxn::commit`], [`RwTxn::commit`]). Only one
    /// transaction of an environment opens databases at a time; another
    /// gets [`Error::DbiBusy`].
    fn open_db(&mut self, name: Option<&str>) -> Result<Option<Db>> {
        self.dbi_open(name, 0)
    }

    #[doc(hidden)]
    fn raw(&self, db: Db) -> Result<(*mut ffi::MDB_txn, ffi::MDB_dbi)>;
    #[doc(hidden)]
    fn dbi_open(&mut self, name: Option<&str>, flags: c_uint) -> Result<Option<Db>>;
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::RoTxn<'_> {}
    impl Sealed for super::RwTxn<'_> {}
}

fn val(bytes: &[u8]) -> ffi::MDB_val {
    ffi::MDB_val {
        mv_size: bytes.len(),
        mv_data: bytes.as_ptr() as *mut c_void,
    }
}

/// # Safety
///
/// `v` must point to `mv_size` readable bytes that stay valid and unchanged
/// for `'a`.
unsafe fn slice<'a>(v: &ffi::MDB_val) -> &'a [u8] {
    if v.mv_size == 0 {
        &[]
    } else {
        // SAFETY: guaranteed by the caller.
        unsafe { std::slice::from_raw_parts(v.mv_data as *const u8, v.mv_size) }
    }
}

/// Opens a database in `txn`, under the environment's lock for opening
/// databases, which the transaction keeps until it ends.
fn dbi_open<'e>(
    env: &'e Env,
    txn: *mut ffi::MDB_txn,
    lock: &mut Option<MutexGuard<'e, ()>>,
    name: Option<&str>,
    flags: c_uint,
) -> Result<Option<Db>> {
    if lock.is_none() {
        *lock = Some(env.inner.dbi.try_lock().map_err(|_| Error::DbiBusy)?);
    }
    let name = name
        .map(|n| CString::new(n).map_err(|_| Error::Path(format!("Datenbankname {n:?}"))))
        .transpose()?;
    let mut dbi: ffi::MDB_dbi = 0;
    // SAFETY: `txn` is live; this transaction holds the environment's lock
    // for opening databases, so no other transaction calls mdb_dbi_open
    // concurrently; the name is NUL-terminated or null for the main
    // database.
    let r = unsafe {
        ffi::mdb_dbi_open(
            txn,
            name.as_ref().map_or(ptr::null(), |n| n.as_ptr()),
            flags,
            &mut dbi,
        )
    };
    if r == ffi::MDB_NOTFOUND {
        return Ok(None);
    }
    check(r)?;
    Ok(Some(Db {
        dbi,
        env: env.inner.id,
    }))
}

/// A read transaction. Not `Send`: it belongs to its thread.
pub struct RoTxn<'e> {
    env: &'e Env,
    ptr: *mut ffi::MDB_txn,
    dbi: Option<MutexGuard<'e, ()>>,
    _thread: PhantomData<*mut ()>,
}

impl<'e> RoTxn<'e> {
    /// Ends the transaction and keeps the database handles it opened.
    pub fn commit(self) -> Result<()> {
        let txn = std::mem::ManuallyDrop::new(self);
        // SAFETY: the transaction is live and ends here exactly once (no
        // Drop runs); for a read transaction commit only publishes opened
        // handles.
        let r = unsafe { ffi::mdb_txn_commit(txn.ptr) };
        // SAFETY: `txn` is not used again; its lock guard is dropped here.
        drop(unsafe { ptr::read(&txn.dbi) });
        check(r)
    }

    /// Releases the snapshot and keeps the handle, for [`ResetTxn::renew`]
    /// (`mdb_txn_reset`). Slices of the transaction end here.
    pub fn reset(self) -> ResetTxn<'e> {
        let txn = std::mem::ManuallyDrop::new(self);
        // SAFETY: the transaction is a live read transaction; after reset
        // only renew or abort may follow, which `ResetTxn` enforces.
        unsafe { ffi::mdb_txn_reset(txn.ptr) };
        // SAFETY: `txn` is not used again; its lock guard is dropped here.
        drop(unsafe { ptr::read(&txn.dbi) });
        ResetTxn {
            env: txn.env,
            ptr: txn.ptr,
            _thread: PhantomData,
        }
    }
}

impl Read for RoTxn<'_> {
    fn raw(&self, db: Db) -> Result<(*mut ffi::MDB_txn, ffi::MDB_dbi)> {
        if db.env != self.env.inner.id {
            return Err(Error::WrongEnv);
        }
        Ok((self.ptr, db.dbi))
    }

    fn dbi_open(&mut self, name: Option<&str>, flags: c_uint) -> Result<Option<Db>> {
        dbi_open(self.env, self.ptr, &mut self.dbi, name, flags)
    }
}

impl Drop for RoTxn<'_> {
    fn drop(&mut self) {
        // SAFETY: the transaction is live; it ends here exactly once.
        unsafe { ffi::mdb_txn_abort(self.ptr) };
    }
}

/// A read transaction after [`RoTxn::reset`]: no snapshot, only the
/// handle. Not `Send`.
pub struct ResetTxn<'e> {
    env: &'e Env,
    ptr: *mut ffi::MDB_txn,
    _thread: PhantomData<*mut ()>,
}

impl<'e> ResetTxn<'e> {
    /// A read transaction again, on the last committed state
    /// (`mdb_txn_renew`).
    pub fn renew(self) -> Result<RoTxn<'e>> {
        let txn = std::mem::ManuallyDrop::new(self);
        // SAFETY: the handle was reset and not renewed yet, on this thread
        // (the type is not Send).
        let r = unsafe { ffi::mdb_txn_renew(txn.ptr) };
        if r != 0 {
            // SAFETY: a failed renew leaves a reset handle, which abort frees.
            unsafe { ffi::mdb_txn_abort(txn.ptr) };
            return Err(Error::from_code(r));
        }
        Ok(RoTxn {
            env: txn.env,
            ptr: txn.ptr,
            dbi: None,
            _thread: PhantomData,
        })
    }
}

impl Drop for ResetTxn<'_> {
    fn drop(&mut self) {
        // SAFETY: a reset handle is freed with abort, exactly once.
        unsafe { ffi::mdb_txn_abort(self.ptr) };
    }
}

/// A write transaction, or a transaction nested in one. Not `Send`.
pub struct RwTxn<'e> {
    env: &'e Env,
    ptr: *mut ffi::MDB_txn,
    dbi: Option<MutexGuard<'e, ()>>,
    /// A nested transaction borrows its parent exclusively.
    _parent: PhantomData<*mut ()>,
}

impl<'e> RwTxn<'e> {
    /// A transaction nested in this one: its changes reach this one only
    /// when it commits. This one cannot be used while the child lives.
    pub fn nested(&mut self) -> Result<RwTxn<'_>> {
        Ok(RwTxn {
            env: self.env,
            ptr: self.env.begin(self.ptr, 0)?,
            dbi: None,
            _parent: PhantomData,
        })
    }

    /// Creates a database by name if it does not exist, and opens it.
    pub fn create_db(&mut self, name: &str) -> Result<Db> {
        self.dbi_open(Some(name), ffi::MDB_CREATE)?
            .ok_or(Error::Mdb(ffi::MDB_NOTFOUND))
    }

    /// Stores `value` under `key`, replacing an existing value.
    pub fn put(&mut self, db: Db, key: &[u8], value: &[u8]) -> Result<()> {
        let (txn, dbi) = self.raw(db)?;
        let mut k = val(key);
        let mut v = val(value);
        // SAFETY: the transaction is live and borrowed exclusively, so no
        // slice of it is alive (they borrow it shared); key and value
        // outlive the call, LMDB copies them; LMDB checks the handle.
        check(unsafe { ffi::mdb_put(txn, dbi, &mut k, &mut v, 0) })
    }

    /// Removes `key`; true if it was there.
    pub fn del(&mut self, db: Db, key: &[u8]) -> Result<bool> {
        let (txn, dbi) = self.raw(db)?;
        let mut k = val(key);
        // SAFETY: as in `put`; a null data pointer deletes the key.
        let r = unsafe { ffi::mdb_del(txn, dbi, &mut k, ptr::null_mut()) };
        if r == ffi::MDB_NOTFOUND {
            return Ok(false);
        }
        check(r)?;
        Ok(true)
    }

    /// Commits; for a nested transaction into its parent, else to disk,
    /// synchronously.
    pub fn commit(self) -> Result<()> {
        let txn = std::mem::ManuallyDrop::new(self);
        // SAFETY: the transaction is live and ends here exactly once (no
        // Drop runs); its cursors borrowed it and are gone, a child borrowed
        // it exclusively and is gone too.
        let r = unsafe { ffi::mdb_txn_commit(txn.ptr) };
        // SAFETY: `txn` is not used again; its lock guard is dropped here.
        drop(unsafe { ptr::read(&txn.dbi) });
        check(r)
    }

    /// Discards everything of this transaction.
    pub fn abort(self) {
        drop(self);
    }
}

impl Read for RwTxn<'_> {
    fn raw(&self, db: Db) -> Result<(*mut ffi::MDB_txn, ffi::MDB_dbi)> {
        if db.env != self.env.inner.id {
            return Err(Error::WrongEnv);
        }
        Ok((self.ptr, db.dbi))
    }

    fn dbi_open(&mut self, name: Option<&str>, flags: c_uint) -> Result<Option<Db>> {
        dbi_open(self.env, self.ptr, &mut self.dbi, name, flags)
    }
}

impl Drop for RwTxn<'_> {
    fn drop(&mut self) {
        // SAFETY: the transaction is live; it ends here exactly once; a
        // child is gone (it borrowed this one).
        unsafe { ffi::mdb_txn_abort(self.ptr) };
    }
}

/// A cursor over the entries of a database, in key order: from a start
/// key, or only those with a prefix. Keys and values borrow the
/// transaction.
pub struct Iter<'t> {
    cursor: *mut ffi::MDB_cursor,
    /// The start key; with `prefix`, also the prefix every key must have.
    start: Vec<u8>,
    prefix: bool,
    /// The next operation: positioned (first entry), then `MDB_NEXT`.
    op: Option<ffi::MDB_cursor_op>,
    _txn: PhantomData<&'t ()>,
}

impl<'t> Iter<'t> {
    fn open<T: Read + ?Sized>(txn: &'t T, db: Db, start: &[u8], prefix: bool) -> Result<Iter<'t>> {
        let (raw, dbi) = txn.raw(db)?;
        let mut cursor: *mut ffi::MDB_cursor = ptr::null_mut();
        // SAFETY: `raw` is live while `txn` is borrowed for `'t`, which the
        // cursor does; LMDB checks the handle.
        check(unsafe { ffi::mdb_cursor_open(raw, dbi, &mut cursor) })?;
        // LMDB refuses an empty key for MDB_SET_RANGE: from the first then.
        let op = if start.is_empty() {
            ffi::MDB_FIRST
        } else {
            ffi::MDB_SET_RANGE
        };
        Ok(Iter {
            cursor,
            start: start.to_vec(),
            prefix,
            op: Some(op),
            _txn: PhantomData,
        })
    }
}

impl<'t> Iterator for Iter<'t> {
    type Item = Result<(&'t [u8], &'t [u8])>;

    fn next(&mut self) -> Option<Self::Item> {
        let op = self.op?;
        let mut k = val(&self.start);
        let mut v = val(&[]);
        // SAFETY: the cursor is open and its transaction live for `'t`;
        // for MDB_SET_RANGE `k` points into `self.start`, which outlives
        // the call.
        let r = unsafe { ffi::mdb_cursor_get(self.cursor, &mut k, &mut v, op) };
        if r == ffi::MDB_NOTFOUND {
            self.op = None;
            return None;
        }
        if r != 0 {
            self.op = None;
            return Some(Err(Error::from_code(r)));
        }
        self.op = Some(ffi::MDB_NEXT);
        // SAFETY: on success both point into the map and stay valid while
        // the transaction lives, and in a write transaction until its next
        // write; both slices borrow the transaction for `'t`, and writing
        // needs it exclusively.
        let (key, value): (&'t [u8], &'t [u8]) = unsafe { (slice(&k), slice(&v)) };
        if self.prefix && !key.starts_with(&self.start) {
            self.op = None;
            return None;
        }
        Some(Ok((key, value)))
    }
}

impl Drop for Iter<'_> {
    fn drop(&mut self) {
        // SAFETY: the cursor was opened and is closed once; its transaction
        // is still live (the cursor borrows it), as a write transaction
        // requires.
        unsafe { ffi::mdb_cursor_close(self.cursor) };
    }
}
