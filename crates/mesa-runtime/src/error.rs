//! Errors of the runtime. Messages are German, like all diagnostics.

use std::fmt;
use std::path::PathBuf;

use mesa_codec::key::KeyError;
use mesa_codec::row::RowError;

/// Something went wrong below the language: storage, catalog, encoding.
/// An aborted transaction is not an error (see [`crate::TxnError`]).
#[derive(Debug)]
pub enum RtError {
    /// LMDB reported an error.
    Lmdb(mesa_lmdb::Error),
    /// The data directory could not be created.
    Io(std::io::Error),
    /// The operating system gave no random bytes for the `auto` keys.
    Random(String),
    /// The environment holds named databases but no `_catalog`.
    NotMesa(PathBuf),
    /// The stored format version is missing or not the one this runtime
    /// writes.
    Format { found: Option<u32>, expected: u32 },
    /// The database was created with another schema.
    SchemaMismatch {
        stored: [u8; 32],
        expected: [u8; 32],
    },
    /// A database or catalog entry is missing or malformed.
    Corrupt(String),
    /// A stored key does not decode.
    Key(KeyError),
    /// A stored row does not decode.
    Row(RowError),
    /// The `auto` counter of a table reached 2^64 - 1.
    CounterExhausted(String),
    /// Another transaction of the same group failed the group: nothing of
    /// it is written (ADR 0023). The message is that error.
    GroupFailed(String),
}

fn hex(d: &[u8; 32]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

impl fmt::Display for RtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RtError::Lmdb(e) => write!(f, "LMDB: {e}"),
            RtError::Io(e) => write!(f, "Datenverzeichnis: {e}"),
            RtError::Random(e) => write!(f, "keine Zufallsbytes vom Betriebssystem: {e}"),
            RtError::NotMesa(dir) => write!(
                f,
                "{} enthält eine LMDB-Umgebung, aber keine Mesa-Datenbank (kein `_catalog`)",
                dir.display()
            ),
            RtError::Format {
                found: Some(v),
                expected,
            } if *v < *expected => write!(
                f,
                "die Datenbank hat Formatversion {v}, diese Version von Mesa kennt nur {expected}; \
                 bei gestopptem Server stellt `<server> --migrate` sie um \
                 (spec/storage.md, Abschnitt 8)"
            ),
            RtError::Format {
                found: Some(v),
                expected,
            } => write!(
                f,
                "die Datenbank hat Formatversion {v}, diese Version von Mesa kennt nur {expected}"
            ),
            RtError::Format {
                found: None,
                expected,
            } => write!(
                f,
                "im Katalog fehlt die Formatversion (erwartet {expected}); die Datenbank ist beschädigt"
            ),
            RtError::SchemaMismatch { stored, expected } => write!(
                f,
                "die Datenbank wurde mit einem anderen Schema angelegt \
                 (gespeichert {}, erwartet {}); Migrationen gibt es noch nicht",
                hex(stored),
                hex(expected)
            ),
            RtError::Corrupt(what) => write!(f, "die Datenbank ist beschädigt: {what}"),
            RtError::Key(e) => write!(f, "gespeicherter Schlüssel: {e}"),
            RtError::Row(e) => write!(f, "gespeicherte Zeile: {e}"),
            RtError::CounterExhausted(table) => {
                write!(f, "der Zähler für `auto` in `{table}` ist erschöpft")
            }
            RtError::GroupFailed(e) => write!(
                f,
                "die gemeinsame Schreibtransaktion ist gescheitert ({e}); \
                 nichts von ihr wurde geschrieben"
            ),
        }
    }
}

impl std::error::Error for RtError {}

impl From<mesa_lmdb::Error> for RtError {
    fn from(e: mesa_lmdb::Error) -> Self {
        RtError::Lmdb(e)
    }
}

impl From<KeyError> for RtError {
    fn from(e: KeyError) -> Self {
        RtError::Key(e)
    }
}

impl From<RowError> for RtError {
    fn from(e: RowError) -> Self {
        RtError::Row(e)
    }
}

/// How a transaction body ends when it does not commit: with an abort of
/// the language (`abort Name` or a built-in error), or with a runtime
/// error. Either way nothing is written.
#[derive(Debug)]
pub enum TxnError<E> {
    Abort(E),
    Rt(RtError),
}

impl<E> From<RtError> for TxnError<E> {
    fn from(e: RtError) -> Self {
        TxnError::Rt(e)
    }
}

impl<E> From<mesa_lmdb::Error> for TxnError<E> {
    fn from(e: mesa_lmdb::Error) -> Self {
        TxnError::Rt(RtError::Lmdb(e))
    }
}
