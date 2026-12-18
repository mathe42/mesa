//! The store: one LMDB environment with the layout of `spec/storage.md`,
//! its catalog, and read and write transactions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mesa_clock::{Clock, next_time};
use mesa_codec::ids::IdPermutation;
use mesa_codec::key::{KeyBuf, i64_bytes, u64_bytes};
use mesa_codec::row::{FORMAT_POSTCARD, RowError, decode_row, encode_row};
use mesa_lmdb::{Env, Read, RoTxn, RwTxn};
use mesa_proto::frame::{ErrorCode, RequestId, Response};
use mesa_proto::wire::{self, Reader};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A stored row type. Generated rows read themselves without serde
/// ([`StoredRow::fast`], ADR 0018); serde decodes whatever `fast` refuses,
/// so errors keep their messages. A hand-written row needs only
/// `impl StoredRow for MyRow {}`.
pub trait StoredRow: DeserializeOwned {
    /// The row from its stored bytes, format byte included, or `None`
    /// for anything that is not a valid row of format `01`.
    fn fast(_bytes: &[u8]) -> Option<Self> {
        None
    }
}

/// Reads a row of format `01` with `read`: for [`StoredRow::fast`] in
/// generated code.
#[inline]
pub fn wire_row<T>(bytes: &[u8], read: impl FnOnce(&mut Reader<'_>) -> Option<T>) -> Option<T> {
    match bytes.split_first() {
        Some((&FORMAT_POSTCARD, fields)) => wire::exact(fields, read),
        _ => None,
    }
}

/// Decodes a stored row: the fast way, else serde with its errors.
#[inline]
fn decode_stored<R: StoredRow>(bytes: &[u8]) -> Result<R, RowError> {
    match R::fast(bytes) {
        Some(row) => Ok(row),
        None => decode_row(bytes),
    }
}

/// The error for stored bytes that a generated check refused: the error
/// serde reports for them, as before ADR 0018.
pub fn row_error<R: StoredRow>(bytes: &[u8]) -> RtError {
    match decode_row::<R>(bytes) {
        Err(e) => e.into(),
        Ok(_) => RtError::Corrupt(
            "eine Zeile wurde abgelehnt, die serde annimmt (Fehler im Generat)".into(),
        ),
    }
}

use crate::{RtError, TxnError};

/// The storage format version this runtime reads and writes
/// (`spec/storage.md`).
pub const FORMAT_VERSION: u32 = 2;

/// The format version before `include`; `--migrate` turns it into
/// [`FORMAT_VERSION`] (`spec/storage.md`, section 8; ADR 0020).
pub const FORMAT_VERSION_1: u32 = 1;

/// A database with byte keys and byte values.
pub(crate) type Db = mesa_lmdb::Db;

pub(crate) const CATALOG: &str = "_catalog";
pub(crate) const REQUESTS: &str = "_requests";

const KEY_FORMAT: &[u8] = b"format";
const KEY_SCHEMA: &[u8] = b"schema";
const KEY_LAST_TIME: &[u8] = b"last_time";

fn counter_key(table: &str) -> Vec<u8> {
    format!("auto/{table}").into_bytes()
}

fn idkey_key(table: &str) -> Vec<u8> {
    format!("idkey/{table}").into_bytes()
}

/// What a store holds: the schema digest and the tables with their
/// indexes. Generated code declares it as a constant.
#[derive(Clone, Copy, Debug)]
pub struct StoreSpec {
    pub schema_digest: [u8; 32],
    /// The digest of the same schema without `include`: what a database
    /// of format version 1 stores (`spec/storage.md`, section 8).
    pub format1_digest: [u8; 32],
    pub tables: &'static [TableSpec],
}

#[derive(Clone, Copy, Debug)]
pub struct TableSpec {
    pub name: &'static str,
    pub indexes: &'static [IndexSpec],
}

#[derive(Clone, Copy, Debug)]
pub struct IndexSpec {
    pub name: &'static str,
    pub unique: bool,
}

impl StoreSpec {
    /// The names of all databases in the order they are created.
    fn database_names(&self) -> Vec<String> {
        let mut names = vec![CATALOG.to_string(), REQUESTS.to_string()];
        for t in self.tables {
            names.push(format!("t/{}", t.name));
            for i in t.indexes {
                let kind = if i.unique { "iu" } else { "i" };
                names.push(format!("{kind}/{}/{}", t.name, i.name));
            }
        }
        names
    }
}

/// Where the permutation keys of a new database come from.
pub enum IdKeys<'a> {
    /// From the random source of the operating system.
    Random,
    /// Fixed per table, for tests.
    Fixed(&'a dyn Fn(&str) -> [u8; 16]),
}

/// A table: `t/<table>` and the permutation of its `auto` keys.
#[derive(Clone, Copy, Debug)]
pub struct Table {
    name: &'static str,
    db: Db,
    ids: IdPermutation,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The permutation behind `auto` (to show the counter of a key).
    pub fn ids(&self) -> IdPermutation {
        self.ids
    }
}

/// A non-unique index `i/<table>/<index>`: key = fields, then row key.
#[derive(Clone, Copy, Debug)]
pub struct Index {
    db: Db,
}

/// A unique index `iu/<table>/<index>`: key = fields, value = row key,
/// then the entry value of `include` if the index has one.
#[derive(Clone, Copy, Debug)]
pub struct UniqueIndex {
    db: Db,
}

/// The rows of a `Seq` result and whether more rows were cut off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows<T> {
    pub rows: Vec<T>,
    pub truncated: bool,
}

/// What [`Store::open_for_migration`] found.
pub enum Migration<C> {
    /// Format version 2 with this schema: nothing to do.
    Current,
    /// Format version 1 of the same schema, opened for [`Store::migrate`].
    Format1(Store<C>),
}

/// An open store.
pub struct Store<C> {
    env: Env,
    catalog: Db,
    requests: Db,
    dbs: HashMap<String, Db>,
    ids: HashMap<&'static str, IdPermutation>,
    clock: C,
    /// The format version found or created: [`FORMAT_VERSION`], or
    /// [`FORMAT_VERSION_1`] only when opened for the migration.
    format: u32,
    schema_digest: [u8; 32],
}

impl<C: Clock> Store<C> {
    /// Opens the store in `dir`, or creates it if the directory holds no
    /// database yet (`spec/storage.md`, section 7).
    pub fn open(
        dir: &Path,
        map_size: usize,
        spec: &StoreSpec,
        clock: C,
        keys: IdKeys<'_>,
    ) -> Result<Self, RtError> {
        std::fs::create_dir_all(dir).map_err(RtError::Io)?;
        Self::open_as(dir, map_size, spec, clock, keys, false)
    }

    /// Opens an existing store for the migration from format version 1
    /// (`spec/storage.md`, section 8): [`Migration::Current`] if it already
    /// has format version 2 and this schema, [`Migration::Format1`] if it
    /// has format version 1 and the same schema without `include`.
    /// Anything else is refused; nothing is created or changed.
    pub fn open_for_migration(
        dir: &Path,
        map_size: usize,
        spec: &StoreSpec,
        clock: C,
    ) -> Result<Migration<C>, RtError> {
        if !dir.join("data.mdb").is_file() {
            return Err(RtError::NotMesa(dir.to_path_buf()));
        }
        let store = Self::open_as(dir, map_size, spec, clock, IdKeys::Random, true)?;
        Ok(if store.format == FORMAT_VERSION {
            Migration::Current
        } else {
            Migration::Format1(store)
        })
    }

    /// Turns a store opened with [`Store::open_for_migration`] into format
    /// version 2, in one write transaction: `fill` writes the values of
    /// every index with `include` (generated code), then `format` and
    /// `schema` follow, and everything is committed synchronously. If
    /// anything fails, nothing is written.
    pub fn migrate(
        &mut self,
        fill: impl FnOnce(&mut Write<'_>) -> Result<(), RtError>,
    ) -> Result<(), RtError> {
        if self.format != FORMAT_VERSION_1 {
            return Err(RtError::Format {
                found: Some(self.format),
                expected: FORMAT_VERSION_1,
            });
        }
        let txn = self.env.write_txn()?;
        let mut w = Write {
            txn,
            catalog: self.catalog,
            now: 0,
        };
        if let Err(e) = fill(&mut w) {
            w.txn.abort();
            return Err(e);
        }
        let Write { mut txn, .. } = w;
        txn.put(self.catalog, KEY_FORMAT, &FORMAT_VERSION.to_be_bytes())?;
        txn.put(self.catalog, KEY_SCHEMA, &self.schema_digest)?;
        txn.commit()?;
        self.format = FORMAT_VERSION;
        Ok(())
    }

    fn open_as(
        dir: &Path,
        map_size: usize,
        spec: &StoreSpec,
        clock: C,
        keys: IdKeys<'_>,
        migrating: bool,
    ) -> Result<Self, RtError> {
        let names = spec.database_names();
        let max_dbs = u32::try_from(names.len()).expect("few databases");
        let env = Env::open(dir, map_size, max_dbs)?;

        // The main database lists the named ones; empty means new.
        let fresh = {
            let mut rtxn = env.read_txn()?;
            let main = rtxn
                .open_db(None)?
                .ok_or_else(|| RtError::Corrupt("die Hauptdatenbank fehlt".into()))?;
            let empty = rtxn.iter(main, b"")?.next().is_none();
            rtxn.commit()?;
            empty
        };

        if fresh && migrating {
            return Err(RtError::NotMesa(dir.to_path_buf()));
        }
        let (dbs, format) = if fresh {
            (create(&env, spec, &names, keys)?, FORMAT_VERSION)
        } else {
            open_existing(&env, spec, &names, dir, migrating)?
        };
        let dbs: HashMap<String, Db> = names.into_iter().zip(dbs).collect();
        let catalog = dbs[CATALOG];
        let requests = dbs[REQUESTS];

        let rtxn = env.read_txn()?;
        let mut ids = HashMap::new();
        for t in spec.tables {
            let key = rtxn
                .get(catalog, &idkey_key(t.name))?
                .ok_or_else(|| missing(&format!("idkey/{}", t.name)))?;
            let key: [u8; 16] = key
                .try_into()
                .map_err(|_| RtError::Corrupt(format!("`idkey/{}` hat nicht 16 Bytes", t.name)))?;
            ids.insert(t.name, IdPermutation::new(key));
            let counter = rtxn
                .get(catalog, &counter_key(t.name))?
                .ok_or_else(|| missing(&format!("auto/{}", t.name)))?;
            if counter.len() != 8 {
                return Err(RtError::Corrupt(format!(
                    "`auto/{}` hat nicht 8 Bytes",
                    t.name
                )));
            }
        }
        if let Some(last) = rtxn.get(catalog, KEY_LAST_TIME)?
            && last.len() != 8
        {
            return Err(RtError::Corrupt("`last_time` hat nicht 8 Bytes".into()));
        }
        drop(rtxn);

        Ok(Store {
            env,
            catalog,
            requests,
            dbs,
            ids,
            clock,
            format,
            schema_digest: spec.schema_digest,
        })
    }

    pub(crate) fn env(&self) -> &Env {
        &self.env
    }

    pub fn table(&self, name: &'static str) -> Option<Table> {
        Some(Table {
            name,
            db: *self.dbs.get(&format!("t/{name}"))?,
            ids: *self.ids.get(name)?,
        })
    }

    pub fn index(&self, table: &str, index: &str) -> Option<Index> {
        Some(Index {
            db: *self.dbs.get(&format!("i/{table}/{index}"))?,
        })
    }

    pub fn unique_index(&self, table: &str, index: &str) -> Option<UniqueIndex> {
        Some(UniqueIndex {
            db: *self.dbs.get(&format!("iu/{table}/{index}"))?,
        })
    }

    /// Runs `f` in a read transaction: it sees the last committed state.
    pub fn read<T>(&self, f: impl FnOnce(&RoTxn) -> Result<T, RtError>) -> Result<T, RtError> {
        let rtxn = self.env.read_txn()?;
        f(&rtxn)
    }

    /// Runs `f` in the write transaction. The clock is read exactly once,
    /// before `f`; the time of the transaction is `max(clock, last + 1)`.
    /// If `f` succeeds, the time becomes the last time and everything is
    /// committed synchronously. If it aborts or fails, nothing is written:
    /// no rows, no counters, no time (`spec/semantics.md`, section 5.1).
    pub fn write<T, E>(
        &mut self,
        f: impl FnOnce(&mut Write<'_>) -> Result<T, TxnError<E>>,
    ) -> Result<Result<T, E>, RtError> {
        let txn = self.env.write_txn()?;
        let last = read_last_time(&txn, self.catalog)?;
        let now = next_time(self.clock.now(), last);
        let mut w = Write {
            txn,
            catalog: self.catalog,
            now,
        };
        match f(&mut w) {
            Ok(value) => {
                let Write {
                    mut txn, catalog, ..
                } = w;
                txn.put(catalog, KEY_LAST_TIME, &i64_bytes(now))?;
                txn.commit()?;
                Ok(Ok(value))
            }
            Err(TxnError::Abort(e)) => {
                w.txn.abort();
                Ok(Err(e))
            }
            Err(TxnError::Rt(e)) => {
                w.txn.abort();
                Err(e)
            }
        }
    }

    /// Runs a transaction under a request ID (`spec/protocol.md`, section
    /// 5; `spec/storage.md`, section 6), in one write transaction:
    ///
    /// 1. If `_requests` holds the request ID with the same method and
    ///    fingerprint, the stored response comes back; with another method
    ///    or fingerprint, `RequestIdReused`. Neither reads the clock nor
    ///    writes anything.
    /// 2. Otherwise the clock is read once and `body` runs in a nested
    ///    transaction. [`Outcome::Done`] commits it, [`Outcome::Aborted`]
    ///    discards it: rows, indexes and counters stay as they were.
    /// 3. The response (`Ok` or `Abort`) is stored under the request ID,
    ///    after `Done` also the new last time, and everything is committed
    ///    synchronously.
    ///
    /// A runtime error discards everything, the entry included.
    ///
    /// A group of one ([`Store::group`]).
    pub fn execute(
        &mut self,
        request_id: &RequestId,
        method: u32,
        fingerprint: &[u8; 32],
        body: impl FnOnce(&mut Write<'_>) -> Result<Outcome, RtError>,
    ) -> Result<Response, RtError> {
        let mut group = self.group()?;
        let response = group.execute(request_id, method, fingerprint, body)??;
        group.commit()?;
        Ok(response)
    }

    /// A group of transactions in one write transaction with one
    /// synchronous commit (ADR 0023): [`Group::execute`] runs each as
    /// [`Store::execute`] would, in order, each seeing the effects of the
    /// ones before; [`Group::commit`] makes all of them durable together.
    /// Dropped without commit, the group leaves nothing.
    pub fn group(&mut self) -> Result<Group<'_, C>, RtError> {
        Ok(Group {
            txn: self.env.write_txn()?,
            clock: &mut self.clock,
            catalog: self.catalog,
            requests: self.requests,
        })
    }

    /// The time of the last committed transaction.
    pub fn last_time(&self) -> Result<Option<i64>, RtError> {
        let rtxn = self.env.read_txn()?;
        read_last_time(&rtxn, self.catalog)
    }

    /// Every entry of `_requests` with its request ID, in key order: for
    /// invariant checks in tests and after a crash. Changes nothing.
    pub fn request_entries(&self) -> Result<Vec<(RequestId, RequestEntry)>, RtError> {
        let rtxn = self.env.read_txn()?;
        let mut out = Vec::new();
        for entry in rtxn.iter(self.requests, b"")? {
            let (key, value) = entry?;
            let id: [u8; 16] = key.try_into().map_err(|_| {
                RtError::Corrupt("ein Schlüssel in `_requests` hat nicht 16 Bytes".into())
            })?;
            out.push((RequestId(id), RequestEntry::decode(value)?));
        }
        Ok(out)
    }

    /// The `auto` counter of a table.
    pub fn counter(&self, table: &str) -> Result<u64, RtError> {
        let rtxn = self.env.read_txn()?;
        read_counter(&rtxn, self.catalog, table)
    }
}

/// Transactions under request IDs that commit together ([`Store::group`]).
pub struct Group<'s, C> {
    txn: RwTxn<'s>,
    clock: &'s mut C,
    catalog: Db,
    requests: Db,
}

impl<C: Clock> Group<'_, C> {
    /// Runs one transaction of the group, as [`Store::execute`] describes,
    /// after the ones before it. Its response holds only once
    /// [`Group::commit`] succeeds.
    ///
    /// - `Ok(Ok(response))`: it ran, or was answered from `_requests`
    ///   (also from an entry of this group);
    /// - `Ok(Err(e))`: its body failed; it left nothing, the group goes on;
    /// - `Err(e)`: the group itself failed; drop it, nothing of it is
    ///   written.
    pub fn execute(
        &mut self,
        request_id: &RequestId,
        method: u32,
        fingerprint: &[u8; 32],
        body: impl FnOnce(&mut Write<'_>) -> Result<Outcome, RtError>,
    ) -> Result<Result<Response, RtError>, RtError> {
        if let Some(stored) = self.txn.get(self.requests, request_id.as_bytes())? {
            let entry = RequestEntry::decode(stored)?;
            return Ok(Ok(
                if entry.method == method && entry.fingerprint == *fingerprint {
                    entry.response
                } else {
                    Response::error(
                        ErrorCode::RequestIdReused,
                        format!(
                            "die Vorgangs-ID {request_id} wurde schon mit einer anderen Methode \
                             oder anderen Parametern benutzt"
                        ),
                    )
                },
            ));
        }

        let last = read_last_time(&self.txn, self.catalog)?;
        let now = next_time(self.clock.now(), last);
        // The body runs in a nested transaction that ends within this
        // block; only then can the group take the entry. LMDB leaves the
        // group as it was when the nested one is aborted.
        let outcome = {
            let nested = self.txn.nested()?;
            let mut w = Write {
                txn: nested,
                catalog: self.catalog,
                now,
            };
            let outcome = body(&mut w);
            let Write { txn: nested, .. } = w;
            match outcome {
                Ok(Outcome::Done(..)) => nested.commit()?,
                Ok(Outcome::Aborted(_)) | Err(_) => nested.abort(),
            }
            outcome
        };
        let response = match outcome {
            Ok(Outcome::Done(payload, flags)) => {
                self.txn.put(self.catalog, KEY_LAST_TIME, &i64_bytes(now))?;
                Response::ok(payload, flags)
            }
            Ok(Outcome::Aborted(code)) => Response::abort(code),
            Err(e) => return Ok(Err(e)),
        };
        let entry = RequestEntry {
            method,
            fingerprint: *fingerprint,
            time: now,
            response,
        };
        self.txn
            .put(self.requests, request_id.as_bytes(), &entry.encode())?;
        Ok(Ok(entry.response))
    }

    /// Commits every transaction of the group synchronously, or none.
    /// Writes nothing (and does not sync) if none of them wrote.
    pub fn commit(self) -> Result<(), mesa_lmdb::Error> {
        self.txn.commit()
    }
}

/// How a transaction body under [`Store::execute`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It ran to the end: the encoded result and the response flags.
    Done(Vec<u8>, u16),
    /// It aborted with this code (`spec/protocol.md`, section 3.2).
    Aborted(u32),
}

/// An entry of `_requests` (`spec/storage.md`, section 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestEntry {
    pub method: u32,
    /// SHA-256 over the canonical encoding of the parameters.
    pub fingerprint: [u8; 32],
    /// The time of the transaction, also of an abort.
    pub time: i64,
    /// The stored response: `Ok` or `Abort`.
    pub response: Response,
}

/// The format byte of an entry in `_requests`.
const REQUEST_FORMAT: u8 = 0x01;

impl RequestEntry {
    fn encode(&self) -> Vec<u8> {
        let mut out = vec![REQUEST_FORMAT];
        out.extend_from_slice(&self.method.to_be_bytes());
        out.extend_from_slice(&self.fingerprint);
        out.extend_from_slice(&i64_bytes(self.time));
        out.extend_from_slice(&self.response.to_stored());
        out
    }

    fn decode(b: &[u8]) -> Result<RequestEntry, RtError> {
        let bad = || RtError::Corrupt("ein Eintrag in `_requests` ist ungültig".into());
        if b.len() < 45 || b[0] != REQUEST_FORMAT {
            return Err(bad());
        }
        let mut r = mesa_codec::key::KeyReader::new(&b[37..45]);
        let time = r.i64().map_err(|_| bad())?;
        Ok(RequestEntry {
            method: u32::from_be_bytes(b[1..5].try_into().expect("4 bytes")),
            fingerprint: b[5..37].try_into().expect("32 bytes"),
            time,
            response: Response::from_stored(&b[45..]).ok_or_else(bad)?,
        })
    }
}

fn missing(what: &str) -> RtError {
    RtError::Corrupt(format!("im Katalog fehlt `{what}`"))
}

fn read_last_time(txn: &(impl Read + ?Sized), catalog: Db) -> Result<Option<i64>, RtError> {
    match txn.get(catalog, KEY_LAST_TIME)? {
        None => Ok(None),
        Some(bytes) => {
            let mut r = mesa_codec::key::KeyReader::new(bytes);
            let t = r.i64()?;
            r.finish()?;
            Ok(Some(t))
        }
    }
}

fn read_counter(txn: &(impl Read + ?Sized), catalog: Db, table: &str) -> Result<u64, RtError> {
    let bytes = txn
        .get(catalog, &counter_key(table))?
        .ok_or_else(|| missing(&format!("auto/{table}")))?;
    let mut r = mesa_codec::key::KeyReader::new(bytes);
    let c = r.u64()?;
    r.finish()?;
    Ok(c)
}

/// Creates every database and the catalog in one write transaction.
fn create(
    env: &Env,
    spec: &StoreSpec,
    names: &[String],
    keys: IdKeys<'_>,
) -> Result<Vec<Db>, RtError> {
    let mut idkeys = Vec::new();
    for t in spec.tables {
        let key = match &keys {
            IdKeys::Random => {
                let mut key = [0u8; 16];
                getrandom::fill(&mut key).map_err(|e| RtError::Random(e.to_string()))?;
                key
            }
            IdKeys::Fixed(f) => f(t.name),
        };
        idkeys.push((t.name, key));
    }
    let mut wtxn = env.write_txn()?;
    let mut dbs = Vec::new();
    for name in names {
        dbs.push(wtxn.create_db(name)?);
    }
    let catalog = dbs[0];
    wtxn.put(catalog, KEY_FORMAT, &FORMAT_VERSION.to_be_bytes())?;
    wtxn.put(catalog, KEY_SCHEMA, &spec.schema_digest)?;
    for (table, key) in &idkeys {
        wtxn.put(catalog, &counter_key(table), &u64_bytes(0))?;
        wtxn.put(catalog, &idkey_key(table), key)?;
    }
    wtxn.commit()?;
    Ok(dbs)
}

/// Opens an existing store: catalog first, then format, schema and every
/// database. With `migrating`, format version 1 of the same schema
/// without `include` is accepted too. Returns the format version.
fn open_existing(
    env: &Env,
    spec: &StoreSpec,
    names: &[String],
    dir: &Path,
    migrating: bool,
) -> Result<(Vec<Db>, u32), RtError> {
    let dir: PathBuf = dir.to_path_buf();
    let mut rtxn = env.read_txn()?;
    let format = {
        let catalog = rtxn.open_db(Some(CATALOG))?.ok_or(RtError::NotMesa(dir))?;
        let format = match rtxn.get(catalog, KEY_FORMAT)? {
            None => None,
            Some(bytes) => {
                Some(u32::from_be_bytes(bytes.try_into().map_err(|_| {
                    RtError::Corrupt("`format` hat nicht 4 Bytes".into())
                })?))
            }
        };
        let expected = match format {
            Some(FORMAT_VERSION) => spec.schema_digest,
            Some(FORMAT_VERSION_1) if migrating => spec.format1_digest,
            _ => {
                return Err(RtError::Format {
                    found: format,
                    expected: FORMAT_VERSION,
                });
            }
        };
        let stored: [u8; 32] = rtxn
            .get(catalog, KEY_SCHEMA)?
            .ok_or_else(|| missing("schema"))?
            .try_into()
            .map_err(|_| RtError::Corrupt("`schema` hat nicht 32 Bytes".into()))?;
        if stored != expected {
            return Err(RtError::SchemaMismatch { stored, expected });
        }
        format.expect("checked above")
    };
    let mut dbs = Vec::new();
    for name in names {
        dbs.push(
            rtxn.open_db(Some(name))?
                .ok_or_else(|| RtError::Corrupt(format!("die Datenbank `{name}` fehlt")))?,
        );
    }
    rtxn.commit()?;
    Ok((dbs, format))
}

/// The write transaction handed to a transaction body.
pub struct Write<'e> {
    txn: RwTxn<'e>,
    catalog: Db,
    now: i64,
}

impl Write<'_> {
    /// The time of this transaction (`now()`).
    pub fn now(&self) -> i64 {
        self.now
    }

    /// Hands out the next `auto` key of the table: increments its counter
    /// and permutes it (`spec/keys.md`, section 2).
    pub fn next_id(&mut self, table: &Table) -> Result<u64, RtError> {
        let counter = read_counter(&self.txn, self.catalog, table.name)?
            .checked_add(1)
            .ok_or_else(|| RtError::CounterExhausted(table.name.to_string()))?;
        self.txn
            .put(self.catalog, &counter_key(table.name), &u64_bytes(counter))?;
        Ok(table.ids.id(counter))
    }

    pub fn get_row<R: StoredRow>(&self, table: &Table, id: u64) -> Result<Option<R>, RtError> {
        get_row(&self.txn, table, id)
    }

    pub fn put_row<R: Serialize>(
        &mut self,
        table: &Table,
        id: u64,
        row: &R,
    ) -> Result<(), RtError> {
        self.txn.put(table.db, &u64_bytes(id), &encode_row(row))?;
        Ok(())
    }

    /// Removes a row; true if it was there.
    pub fn delete_row(&mut self, table: &Table, id: u64) -> Result<bool, RtError> {
        Ok(self.txn.del(table.db, &u64_bytes(id))?)
    }

    /// Adds or overwrites the entry of row `id` with these index values;
    /// `value` is the entry value of `include`, empty without
    /// (`spec/storage.md`, section 4.1).
    pub fn index_put(
        &mut self,
        index: &Index,
        fields: &KeyBuf,
        id: u64,
        value: &[u8],
    ) -> Result<(), RtError> {
        self.txn.put(index.db, &index_key(fields, id), value)?;
        Ok(())
    }

    /// Whether the entry of row `id` with these index values exists.
    pub fn index_has(&self, index: &Index, fields: &KeyBuf, id: u64) -> Result<bool, RtError> {
        Ok(self.txn.get(index.db, &index_key(fields, id))?.is_some())
    }

    /// The number of entries of an index: for the migration.
    pub fn index_len<I: ScanIndex>(&self, index: &I) -> Result<usize, RtError> {
        let mut n = 0;
        for entry in self.txn.iter(index.db(), b"")? {
            entry?;
            n += 1;
        }
        Ok(n)
    }

    /// Removes the entry of row `id` with these index values.
    pub fn index_remove(&mut self, index: &Index, fields: &KeyBuf, id: u64) -> Result<(), RtError> {
        if self.txn.del(index.db, &index_key(fields, id))? {
            Ok(())
        } else {
            Err(RtError::Corrupt("ein Indexeintrag fehlt".into()))
        }
    }

    /// The row that holds these values in a unique index, if any.
    pub fn unique_get(&self, index: &UniqueIndex, fields: &KeyBuf) -> Result<Option<u64>, RtError> {
        match self.txn.get(index.db, fields.as_bytes())? {
            None => Ok(None),
            Some(bytes) => Ok(Some(UniqueIndex::row_key(b"", bytes, 0)?)),
        }
    }

    /// Adds or overwrites the entry with these index values: the row key,
    /// then `value`, the entry value of `include` (empty without).
    pub fn unique_put(
        &mut self,
        index: &UniqueIndex,
        fields: &KeyBuf,
        id: u64,
        value: &[u8],
    ) -> Result<(), RtError> {
        if value.is_empty() {
            self.txn.put(index.db, fields.as_bytes(), &u64_bytes(id))?;
        } else {
            let mut v = Vec::with_capacity(8 + value.len());
            v.extend_from_slice(&u64_bytes(id));
            v.extend_from_slice(value);
            self.txn.put(index.db, fields.as_bytes(), &v)?;
        }
        Ok(())
    }

    pub fn unique_remove(&mut self, index: &UniqueIndex, fields: &KeyBuf) -> Result<(), RtError> {
        if self.txn.del(index.db, fields.as_bytes())? {
            Ok(())
        } else {
            Err(RtError::Corrupt(
                "ein Eintrag eines eindeutigen Index fehlt".into(),
            ))
        }
    }

    /// The transaction for reading, as the read building blocks take it.
    pub fn reader(&self) -> &RwTxn<'_> {
        &self.txn
    }
}

fn index_key(fields: &KeyBuf, id: u64) -> Vec<u8> {
    let mut key = fields.as_bytes().to_vec();
    key.extend_from_slice(&u64_bytes(id));
    key
}

/// Reads one row.
pub fn get_row<R: StoredRow>(
    txn: &(impl Read + ?Sized),
    table: &Table,
    id: u64,
) -> Result<Option<R>, RtError> {
    match txn.get(table.db, &u64_bytes(id))? {
        None => Ok(None),
        Some(bytes) => Ok(Some(decode_stored(bytes)?)),
    }
}

/// The stored bytes of one row, format byte included, not decoded: for
/// the byte copy of a projection (ADR 0018).
pub fn get_row_bytes<'t, T: Read + ?Sized>(
    txn: &'t T,
    table: &Table,
    id: u64,
) -> Result<Option<&'t [u8]>, RtError> {
    Ok(txn.get(table.db, &u64_bytes(id))?)
}

/// An index that a prefix scan can walk: `i/` or `iu/`. Sealed; the two
/// kinds differ only in where an entry keeps its row key.
pub trait ScanIndex: sealed::Sealed {
    #[doc(hidden)]
    fn db(&self) -> Db;
    /// The row key of an entry whose key starts with a prefix of
    /// `prefix_len` bytes.
    #[doc(hidden)]
    fn row_key(key: &[u8], value: &[u8], prefix_len: usize) -> Result<u64, RtError>;
    /// The entry value of `include` (`spec/storage.md`, section 4.1),
    /// empty without.
    #[doc(hidden)]
    fn include(value: &[u8]) -> &[u8];
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Index {}
    impl Sealed for super::UniqueIndex {}
}

impl ScanIndex for Index {
    fn db(&self) -> Db {
        self.db
    }

    /// `i/`: the row key is appended to the index fields.
    fn row_key(key: &[u8], _value: &[u8], prefix_len: usize) -> Result<u64, RtError> {
        key.len()
            .checked_sub(8)
            .filter(|&start| start >= prefix_len)
            .map(|start| u64::from_be_bytes(key[start..].try_into().expect("8 bytes")))
            .ok_or_else(|| RtError::Corrupt("Indexeintrag ohne Zeilenschlüssel".into()))
    }

    /// `i/`: the whole value.
    fn include(value: &[u8]) -> &[u8] {
        value
    }
}

impl ScanIndex for UniqueIndex {
    fn db(&self) -> Db {
        self.db
    }

    /// `iu/`: the value starts with the row key.
    fn row_key(_key: &[u8], value: &[u8], _prefix_len: usize) -> Result<u64, RtError> {
        value
            .get(..8)
            .map(|k| u64::from_be_bytes(k.try_into().expect("8 bytes")))
            .ok_or_else(|| {
                RtError::Corrupt("Wert eines eindeutigen Index hat weniger als 8 Bytes".into())
            })
    }

    /// `iu/`: what follows the row key.
    fn include(value: &[u8]) -> &[u8] {
        value.get(8..).unwrap_or_default()
    }
}

/// The entries of an index whose keys start with `prefix`, in key order.
/// LMDB rejects an empty key for positioning, so the empty prefix (an
/// index access without arguments, like `lists.by_title()`) walks the
/// whole index.
fn entries<'t, T: Read + ?Sized>(
    txn: &'t T,
    db: Db,
    prefix: &KeyBuf,
) -> Result<mesa_lmdb::Iter<'t>, RtError> {
    Ok(txn.prefix(db, prefix.as_bytes())?)
}

/// All rows whose index entries start with `prefix`, in index order: the
/// building block of an index access. Rows for which `filter` is false
/// are skipped before they count; at most `limit` rows are mapped, and if
/// another row passes the filter the result is marked `truncated`
/// (`spec/semantics.md`, section 3.4). `filter` and `map` receive the row
/// key and the row.
pub fn prefix_scan<I: ScanIndex, R: StoredRow, T>(
    txn: &(impl Read + ?Sized),
    index: &I,
    table: &Table,
    prefix: &KeyBuf,
    limit: usize,
    mut filter: impl FnMut(u64, &R) -> bool,
    mut map: impl FnMut(u64, R) -> T,
) -> Result<Rows<T>, RtError> {
    let mut rows = Vec::new();
    let mut truncated = false;
    let prefix_len = prefix.as_bytes().len();
    for entry in entries(txn, index.db(), prefix)? {
        let (key, value) = entry?;
        let id = I::row_key(key, value, prefix_len)?;
        let row: R = get_row(txn, table, id)?.ok_or_else(|| {
            RtError::Corrupt(format!(
                "Indexeintrag zeigt auf fehlende Zeile {}",
                table.name
            ))
        })?;
        if !filter(id, &row) {
            continue;
        }
        if rows.len() == limit {
            truncated = true;
            break;
        }
        rows.push(map(id, row));
    }
    Ok(Rows { rows, truncated })
}

/// [`prefix_scan`] without a filter that writes each row as bytes: the
/// payload of a `Seq` result (its length, then the records) is appended
/// to `out`. `each` gets the row key and the stored bytes of a row and
/// appends its record to the buffer it is given; for the row after the
/// limit it gets `None` and only checks the row, as `prefix_scan` decodes
/// it. Returns whether the result is `truncated` (ADR 0018).
pub fn prefix_scan_into<I: ScanIndex>(
    txn: &(impl Read + ?Sized),
    index: &I,
    table: &Table,
    prefix: &KeyBuf,
    limit: usize,
    out: &mut Vec<u8>,
    mut each: impl FnMut(u64, &[u8], Option<&mut Vec<u8>>) -> Result<(), RtError>,
) -> Result<bool, RtError> {
    // Room for the length as varint; at most `limit` rows follow.
    let start = out.len();
    let room = wire::varint_len(limit as u64);
    out.resize(start + room, 0);
    let mut count = 0usize;
    let mut truncated = false;
    let prefix_len = prefix.as_bytes().len();
    for entry in entries(txn, index.db(), prefix)? {
        let (key, value) = entry?;
        let id = I::row_key(key, value, prefix_len)?;
        let bytes = txn.get(table.db, &u64_bytes(id))?.ok_or_else(|| {
            RtError::Corrupt(format!(
                "Indexeintrag zeigt auf fehlende Zeile {}",
                table.name
            ))
        })?;
        if count == limit {
            each(id, bytes, None)?;
            truncated = true;
            break;
        }
        each(id, bytes, Some(out))?;
        count += 1;
    }
    let mut len = [0u8; 10];
    let n = wire::varint_into(&mut len, count as u64);
    out[start..start + n].copy_from_slice(&len[..n]);
    if n < room {
        out.copy_within(start + room.., start + n);
        out.truncate(out.len() - (room - n));
    }
    Ok(truncated)
}

/// The entries of an index whose keys start with `prefix`, in index
/// order, without reading the table: the building block of `IndexOnly`
/// (ADR 0020). `map` gets the row key, the key of the entry and its
/// `include` value; at most `limit` records are made, and if another entry
/// follows, the result is `truncated` (`spec/semantics.md`, section 3.4).
pub fn prefix_scan_entries<I: ScanIndex, T>(
    txn: &(impl Read + ?Sized),
    index: &I,
    prefix: &KeyBuf,
    limit: usize,
    mut map: impl FnMut(u64, &[u8], &[u8]) -> Result<T, RtError>,
) -> Result<Rows<T>, RtError> {
    let mut rows = Vec::new();
    let mut truncated = false;
    let prefix_len = prefix.as_bytes().len();
    for entry in entries(txn, index.db(), prefix)? {
        let (key, value) = entry?;
        let id = I::row_key(key, value, prefix_len)?;
        let record = map(id, key, I::include(value))?;
        if rows.len() == limit {
            truncated = true;
            break;
        }
        rows.push(record);
    }
    Ok(Rows { rows, truncated })
}

/// [`prefix_scan_entries`] as bytes: the payload of a `Seq` result is
/// appended to `out`, as in [`prefix_scan_into`]. `each` gets the row key,
/// the key of the entry and its `include` value, and appends the record to
/// the buffer it is given; for the entry after the limit it gets `None`
/// and only checks the entry. Returns whether the result is `truncated`.
pub fn prefix_scan_entries_into<I: ScanIndex>(
    txn: &(impl Read + ?Sized),
    index: &I,
    prefix: &KeyBuf,
    limit: usize,
    out: &mut Vec<u8>,
    mut each: impl FnMut(u64, &[u8], &[u8], Option<&mut Vec<u8>>) -> Result<(), RtError>,
) -> Result<bool, RtError> {
    let start = out.len();
    let room = wire::varint_len(limit as u64);
    out.resize(start + room, 0);
    let mut count = 0usize;
    let mut truncated = false;
    let prefix_len = prefix.as_bytes().len();
    for entry in entries(txn, index.db(), prefix)? {
        let (key, value) = entry?;
        let id = I::row_key(key, value, prefix_len)?;
        if count == limit {
            each(id, key, I::include(value), None)?;
            truncated = true;
            break;
        }
        each(id, key, I::include(value), Some(out))?;
        count += 1;
    }
    let mut len = [0u8; 10];
    let n = wire::varint_into(&mut len, count as u64);
    out[start..start + n].copy_from_slice(&len[..n]);
    if n < room {
        out.copy_within(start + room.., start + n);
        out.truncate(out.len() - (room - n));
    }
    Ok(truncated)
}

/// Whether any index entry starts with `prefix`: `exists` over an index
/// access. Neither the row nor its key is decoded.
pub fn prefix_exists<I: ScanIndex>(
    txn: &(impl Read + ?Sized),
    index: &I,
    prefix: &KeyBuf,
) -> Result<bool, RtError> {
    match entries(txn, index.db(), prefix)?.next() {
        None => Ok(false),
        Some(entry) => entry.map(|_| true).map_err(RtError::from),
    }
}

/// Whether the table has a row with this key: `exists` over `get` and the
/// check of a `ref`. The row is not decoded.
pub fn key_exists(txn: &(impl Read + ?Sized), table: &Table, id: u64) -> Result<bool, RtError> {
    Ok(txn.get(table.db, &u64_bytes(id))?.is_some())
}

/// An entry of `i/`: key bytes, entry value (empty without `include`).
pub type IndexEntry = (Vec<u8>, Vec<u8>);

/// An entry of `iu/`: key bytes, row key, entry value (empty without
/// `include`).
pub type UniqueEntry = (Vec<u8>, u64, Vec<u8>);

/// Every entry of an index as (key bytes, value bytes): for invariant
/// checks in tests. The value is the entry value of `include`, empty
/// without.
pub fn index_entries(
    txn: &(impl Read + ?Sized),
    index: &Index,
) -> Result<Vec<IndexEntry>, RtError> {
    let mut out = Vec::new();
    for entry in txn.iter(index.db, b"")? {
        let (key, value) = entry?;
        out.push((key.to_vec(), value.to_vec()));
    }
    Ok(out)
}

/// Every entry of a unique index as (key bytes, row key, entry value of
/// `include`, empty without).
pub fn unique_entries(
    txn: &(impl Read + ?Sized),
    index: &UniqueIndex,
) -> Result<Vec<UniqueEntry>, RtError> {
    let mut out = Vec::new();
    for entry in txn.iter(index.db, b"")? {
        let (key, value) = entry?;
        let id = UniqueIndex::row_key(key, value, 0)?;
        out.push((key.to_vec(), id, UniqueIndex::include(value).to_vec()));
    }
    Ok(out)
}

/// Every row of a table with its key.
pub fn table_rows<R: StoredRow>(
    txn: &(impl Read + ?Sized),
    table: &Table,
) -> Result<Vec<(u64, R)>, RtError> {
    let mut out = Vec::new();
    for entry in txn.iter(table.db, b"")? {
        let (key, value) = entry?;
        let mut r = mesa_codec::key::KeyReader::new(key);
        let id = r.id()?;
        r.finish()?;
        out.push((id, decode_stored(value)?));
    }
    Ok(out)
}
