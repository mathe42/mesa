//! Shared helpers for the scenarios: compile a source through the
//! frontend, pass the L-IR through its JSON form (the boundary), and run it
//! with a manual clock. Every transaction is followed by an invariant check.

#![allow(dead_code)]

use mesa_clock::ManualClock;
use mesa_ir::lir::{Module, Value};
use mesa_ref::{Abort, Interpreter, QueryResult, Record, ScrambledIds, TxnResult};

pub fn compile(name: &str, src: &str) -> Module {
    let file = mesa_syntax::parse(0, src).expect("parses");
    let program = mesa_check::check(vec![file]).unwrap_or_else(|d| panic!("{d:#?}"));
    let module = mesa_check::lower(&program, "test", &[mesa_check::Source { name, text: src }]);
    Module::from_json(&module.to_json()).expect("the L-IR survives its JSON form")
}

pub struct Db {
    pub db: Interpreter<ManualClock, ScrambledIds>,
    pub clock: ManualClock,
}

impl Db {
    pub fn new(module: Module, start: i64) -> Db {
        let clock = ManualClock::new(start);
        Db {
            db: Interpreter::new(module, clock.clone(), ScrambledIds),
            clock,
        }
    }

    pub fn txn(&mut self, op: &str, args: &[Value]) -> TxnResult {
        let r = self
            .db
            .txn(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"));
        self.db
            .check_invariants()
            .unwrap_or_else(|e| panic!("{op}: Invariante verletzt: {e}"));
        r
    }

    /// A transaction that must commit; returns its value.
    pub fn ok(&mut self, op: &str, args: &[Value]) -> Option<Value> {
        self.txn(op, args)
            .unwrap_or_else(|a| panic!("{op}: Abbruch {}", a.name()))
    }

    /// A transaction that must abort; returns the reason.
    pub fn abort(&mut self, op: &str, args: &[Value]) -> Abort {
        match self.txn(op, args) {
            Ok(v) => panic!("{op}: erwartet Abbruch, erhalten {v:?}"),
            Err(a) => a,
        }
    }

    pub fn many(&self, op: &str, args: &[Value]) -> (Vec<Record>, bool) {
        match self
            .db
            .query(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
        {
            QueryResult::Many { rows, truncated } => (rows, truncated),
            other => panic!("{op}: {other:?}"),
        }
    }

    pub fn one(&self, op: &str, args: &[Value]) -> Option<Record> {
        match self
            .db
            .query(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
        {
            QueryResult::One(row) => row,
            other => panic!("{op}: {other:?}"),
        }
    }
}

pub fn s(text: &str) -> Value {
    Value::Str(text.into())
}

pub fn ts(micros: i64) -> Value {
    Value::Timestamp(micros)
}

pub fn some(v: Value) -> Value {
    Value::Some(Box::new(v))
}

pub fn variant(enum_name: &str, v: &str) -> Value {
    Value::Enum {
        name: enum_name.into(),
        variant: v.into(),
    }
}

pub fn user(name: &str) -> Abort {
    Abort::User(name.into())
}

/// The titles (or another string field) of result rows.
pub fn strings(rows: &[Record], field: &str) -> Vec<String> {
    rows.iter()
        .map(|r| match r.get(field) {
            Value::Str(s) => s.clone(),
            v => panic!("{v:?}"),
        })
        .collect()
}
