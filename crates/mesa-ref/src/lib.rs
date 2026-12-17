//! Reference interpreter for Mesa.
//!
//! Executes L-IR v1 in memory, deliberately naive: no index structures,
//! every index access scans and sorts the whole table, every transaction
//! works on a copy of the state. It is the executable form of
//! `spec/semantics.md` and the reference for the differential test (S4).
//!
//! The interpreter expects L-IR of a checked program. Malformed L-IR (an
//! unknown table, a type mismatch, `update` of a missing row, which M2207
//! rules out) is a bug and panics.

mod clock;
mod eval;
mod value;

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use mesa_ir::lir::{Module, Op, Type, Value};

pub use clock::{Clock, ManualClock, SystemClock};

/// Maps the counter of a table to the key handed out by `auto`.
///
/// The stored permutation comes with `mesa-codec` in S3; the differential
/// test must use the same scheme as the server, because the key orders
/// rows with equal index values (ADR 0010).
pub trait IdScheme {
    fn id(&self, table: &str, counter: u64) -> u64;
}

/// A test scheme: multiplication by an odd constant, a bijection on 64 bit
/// that is deliberately not monotone. Not the stored permutation.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrambledIds;

impl IdScheme for ScrambledIds {
    fn id(&self, _table: &str, counter: u64) -> u64 {
        counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// A result row: the record name and its fields in record order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub fields: Vec<(String, Value)>,
}

impl Record {
    /// The value of a field; panics if the record has no such field.
    pub fn get(&self, field: &str) -> &Value {
        self.fields
            .iter()
            .find(|(n, _)| n == field)
            .map(|(_, v)| v)
            .unwrap_or_else(|| panic!("`{}` hat kein Feld `{field}`", self.name))
    }
}

/// The result of a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryResult {
    /// `Option<R>`.
    One(Option<Record>),
    /// `Seq<R>`; `truncated` if more rows than `limit` passed the filter.
    Many { rows: Vec<Record>, truncated: bool },
}

/// Why a transaction aborted. All its effects are discarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Abort {
    /// `abort Name` in the transaction.
    User(String),
    /// A unique index would hold the same values twice.
    Conflict,
    /// A `ref` field names a row that does not exist.
    ReferenceMissing,
    /// A deleted row is still referenced.
    ReferenceInUse,
}

impl Abort {
    pub fn name(&self) -> &str {
        match self {
            Abort::User(name) => name,
            Abort::Conflict => "Conflict",
            Abort::ReferenceMissing => "ReferenceMissing",
            Abort::ReferenceInUse => "ReferenceInUse",
        }
    }
}

/// The outcome of a transaction: its return value (`None` for `()`) or
/// the reason it aborted.
pub type TxnResult = Result<Option<Value>, Abort>;

/// A call that never reached the operation: arguments are checked first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    UnknownOp(String),
    /// `query` called on a transaction.
    NotAQuery(String),
    /// `txn` called on a query.
    NotATxn(String),
    Arity {
        expected: usize,
        found: usize,
    },
    /// The argument does not have the parameter's type.
    ArgType {
        param: String,
        expected: Type,
    },
    /// A string argument is longer than its bound (in bytes).
    TooLong {
        param: String,
        max: u64,
        len: usize,
    },
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::UnknownOp(op) => write!(f, "unbekannte Operation `{op}`"),
            CallError::NotAQuery(op) => write!(f, "`{op}` ist keine Abfrage"),
            CallError::NotATxn(op) => write!(f, "`{op}` ist keine Transaktion"),
            CallError::Arity { expected, found } => {
                write!(f, "{expected} Argumente erwartet, {found} erhalten")
            }
            CallError::ArgType { param, expected } => {
                write!(f, "`{param}` erwartet einen Wert vom Typ `{expected}`")
            }
            CallError::TooLong { param, max, len } => {
                write!(f, "`{param}` ist {len} Bytes lang, erlaubt sind {max}")
            }
        }
    }
}

impl std::error::Error for CallError {}

/// The database state: rows per table (key to row, fields in table
/// order), the `auto` counter per table and the last transaction time.
#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    pub(crate) tables: HashMap<String, BTreeMap<u64, Vec<Value>>>,
    pub(crate) counters: HashMap<String, u64>,
    pub(crate) last_time: Option<i64>,
}

/// The reference interpreter over one module.
pub struct Interpreter<C, I> {
    module: Module,
    state: State,
    clock: C,
    ids: I,
}

impl<C: Clock, I: IdScheme> Interpreter<C, I> {
    /// An empty database for the module.
    pub fn new(module: Module, clock: C, ids: I) -> Self {
        let mut state = State::default();
        for t in &module.schema.tables {
            state.tables.insert(t.name.clone(), BTreeMap::new());
            state.counters.insert(t.name.clone(), 0);
        }
        Interpreter {
            module,
            state,
            clock,
            ids,
        }
    }

    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Runs a query against the committed state.
    pub fn query(&self, op: &str, args: &[Value]) -> Result<QueryResult, CallError> {
        let q = match self.module.op(op) {
            Some(Op::Query(q)) => q,
            Some(Op::Txn(_)) => return Err(CallError::NotAQuery(op.into())),
            None => return Err(CallError::UnknownOp(op.into())),
        };
        let params = value::bind_args(&self.module.schema, &q.params, args)?;
        Ok(eval::query(&self.module.schema, &self.state, q, params))
    }

    /// Runs a transaction. It commits completely or, on abort, leaves the
    /// state (including counters and time) untouched.
    pub fn txn(&mut self, op: &str, args: &[Value]) -> Result<TxnResult, CallError> {
        let t = match self.module.op(op) {
            Some(Op::Txn(t)) => t,
            Some(Op::Query(_)) => return Err(CallError::NotATxn(op.into())),
            None => return Err(CallError::UnknownOp(op.into())),
        };
        let params = value::bind_args(&self.module.schema, &t.params, args)?;
        let clock = self.clock.now();
        let now = match self.state.last_time {
            Some(last) => clock.max(last.saturating_add(1)),
            None => clock,
        };
        let mut state = self.state.clone();
        let result = eval::txn(&self.module.schema, &mut state, t, params, now, &self.ids);
        if result.is_ok() {
            state.last_time = Some(now);
            self.state = state;
        }
        Ok(result)
    }

    /// The time of the last committed transaction.
    pub fn last_time(&self) -> Option<i64> {
        self.state.last_time
    }

    /// Number of rows in a table.
    pub fn len(&self, table: &str) -> usize {
        self.state.tables[table].len()
    }

    /// Checks the invariants of section 3 of `spec/semantics.md`: rows fit
    /// their types and keys, every reference exists, unique indexes hold.
    pub fn check_invariants(&self) -> Result<(), String> {
        value::check_invariants(&self.module.schema, &self.state)
    }
}

#[cfg(test)]
mod tests;
