//! P-IR version 2: the physical intermediate representation.
//!
//! The L-IR says *what* an operation computes, the P-IR says *how*: which
//! key or index prefix is read, which built-in checks run in which order,
//! which indexes are maintained. In the MVP there is exactly one plan per
//! operation, so lowering is one to one ([`lower`]); later an optimizer
//! fits in between (MVP concept, sections 5 and 10).
//!
//! The P-IR decides all of the semantics the code generator needs. The
//! generator only writes the steps out in order and does not reason about
//! the language. Expressions are those of the L-IR.

mod text;

use std::fmt;

use crate::lir::{
    self, CmpOp, Expr, FieldExpr, Origin, Param, QueryReturns, RetKind, Schema, Type,
};

/// The P-IR format version.
pub const VERSION: u32 = 2;

/// All operations of a module as plans, in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub ops: Vec<Plan>,
}

impl Module {
    pub fn plan(&self, name: &str) -> Option<&Plan> {
        self.ops.iter().find(|p| p.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Query(QueryPlan),
    Txn(TxnPlan),
}

impl Plan {
    pub fn name(&self) -> &str {
        match self {
            Plan::Query(q) => &q.name,
            Plan::Txn(t) => &t.name,
        }
    }
}

/// A query: one read pipeline over the committed state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryPlan {
    pub name: String,
    pub origin: Origin,
    pub params: Vec<Param>,
    pub returns: QueryReturns,
    pub source: Source,
    /// Rows that do not satisfy the filter are skipped before `take`
    /// counts them (`spec/semantics.md`, section 3.4).
    pub filter: Option<Cond>,
    /// The record built from each row.
    pub record: String,
    pub fields: Vec<FieldExpr>,
    pub take: Take,
}

/// Where rows come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The row with this key in `t/<table>`, if any.
    Fetch { table: String, key: Expr },
    /// All entries of an index whose key starts with `key`, in key order;
    /// each entry names a row that is then fetched from `t/<table>`.
    PrefixScan {
        table: String,
        index: String,
        /// `iu/` (value = row key) rather than `i/` (row key appended).
        unique: bool,
        key: Vec<KeyPart>,
    },
    /// Like `PrefixScan`, but each record comes from the index entry alone,
    /// without `FetchRow` (P-IR v2, ADR 0020). Chosen for a query without
    /// filter whose every column lies in the entry: the row key, a field of
    /// the index key with fixed width, or an `include` field.
    IndexOnlyScan {
        table: String,
        index: String,
        unique: bool,
        key: Vec<KeyPart>,
        /// Where each column of the projection lies, in record order.
        columns: Vec<EntryColumn>,
    },
}

/// A column of the projection in an index entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryColumn {
    pub field: String,
    pub at: EntryAt,
}

/// Where a column lies in an index entry (`spec/storage.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryAt {
    /// The row key: appended to the key of `i/`, first in the value of
    /// `iu/`.
    RowKey,
    /// Field `n` (from 0) of the index key, of fixed width; `enc` is never
    /// `Str`.
    Key { n: usize, enc: KeyEnc },
    /// Field `n` (from 0) of the `include` fields in the entry value.
    Include { n: usize },
}

/// One field of an index key with its encoding (`spec/keys.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPart {
    pub field: String,
    pub enc: KeyEnc,
    pub value: Expr,
}

/// How a value is written in a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEnc {
    Bool,
    I64,
    U64,
    Timestamp,
    Str,
    /// The variant number of this enum, one byte.
    Enum(String),
    /// A row key of this table, 8 bytes.
    Id(String),
}

/// How many rows a query returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// `Option<R>`: the first row, if any.
    One,
    /// `Seq<R>`: at most `n` rows; more mark the result as truncated.
    Limit(u64),
}

/// A condition. Like an L-IR predicate, but `exists` names its access path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Cmp {
        op: CmpOp,
        lhs: Expr,
        rhs: Expr,
    },
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Not(Box<Cond>),
    /// True if the source yields a row. Neither filter nor row decoding:
    /// a key or an index entry suffices.
    Exists(Source),
}

/// A transaction: steps in order, in one write transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxnPlan {
    pub name: String,
    pub origin: Origin,
    pub params: Vec<Param>,
    pub returns: Option<Type>,
    /// Abort names in order of first appearance (as in the L-IR).
    pub aborts: Vec<String>,
    pub steps: Vec<Step>,
    pub ret: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Reads the row with `key`; aborts with `else_abort` if there is none.
    Read {
        bind: Option<String>,
        table: String,
        key: Expr,
        else_abort: String,
    },
    AbortIf {
        cond: Cond,
        abort: String,
    },
    /// Takes the next `auto` key, builds the row from `values`, runs the
    /// checks in order and writes the row and all its index entries.
    Insert {
        bind: Option<String>,
        table: String,
        values: Vec<FieldExpr>,
        checks: Vec<Check>,
    },
    /// Reads the row with `key` (it exists, M2207), sets the fields, runs
    /// the checks in order, moves the entries of `reindex` and writes the
    /// row.
    Update {
        table: String,
        key: Expr,
        set: Vec<FieldExpr>,
        checks: Vec<Check>,
        /// Indexes with a field of their key in `set`; only their entries
        /// can move. Their entries are written anew, values included.
        reindex: Vec<String>,
        /// Indexes not in `reindex` with an `include` field in `set`: their
        /// entry stays, its value is written anew (P-IR v2, ADR 0020).
        rewrite: Vec<String>,
    },
    /// Reads the row with `key` (it exists, M2207), runs the checks and
    /// removes the row and all its index entries.
    Delete {
        table: String,
        key: Expr,
        checks: Vec<Check>,
    },
}

/// A built-in check of a write; each fails with its built-in error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The `ref` field of the new row names an existing row of `target`;
    /// else `ReferenceMissing`.
    RefExists { field: String, target: String },
    /// No other row holds the new row's values in this unique index; else
    /// `Conflict`.
    UniqueFree { index: String },
    /// No row of `table` refers to the deleted row through `field`, looked
    /// up in `index`, which starts with `field` (M2304); else
    /// `ReferenceInUse`.
    NoRefs {
        table: String,
        field: String,
        index: String,
    },
}

/// L-IR that has no plan in P-IR v2. The checker never produces it, so this
/// is a bug in the frontend or a newer L-IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerError {
    pub op: String,
    pub message: String,
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` lässt sich nicht in P-IR v{VERSION} absenken: {}",
            self.op, self.message
        )
    }
}

impl std::error::Error for LowerError {}

/// Lowers every operation of a module: one plan each, in source order.
pub fn lower(module: &lir::Module) -> Result<Module, LowerError> {
    let ops = module
        .ops
        .iter()
        .map(|op| {
            let cx = Cx {
                schema: &module.schema,
                op: op.name(),
            };
            match op {
                lir::Op::Query(q) => cx.query(q).map(Plan::Query),
                lir::Op::Txn(t) => cx.txn(t).map(Plan::Txn),
            }
        })
        .collect::<Result<_, _>>()?;
    Ok(Module { ops })
}

struct Cx<'a> {
    schema: &'a Schema,
    op: &'a str,
}

impl Cx<'_> {
    fn err<T>(&self, message: impl Into<String>) -> Result<T, LowerError> {
        Err(LowerError {
            op: self.op.to_string(),
            message: message.into(),
        })
    }

    fn table(&self, name: &str) -> Result<&lir::Table, LowerError> {
        match self.schema.table(name) {
            Some(t) => Ok(t),
            None => self.err(format!("unbekannte Tabelle `{name}`")),
        }
    }

    /// The fixed form `Limit? (Project (Filter? (Get | IndexScan)))`.
    fn query(&self, q: &lir::Query) -> Result<QueryPlan, LowerError> {
        let (take, rel) = match (&q.returns.kind, &q.body) {
            (RetKind::Seq, lir::Rel::Limit { input, n }) => (Take::Limit(*n), input.as_ref()),
            (RetKind::Option, rel) => (Take::One, rel),
            _ => return self.err("`Seq` ohne `Limit`"),
        };
        let lir::Rel::Project {
            input,
            record,
            fields,
        } = rel
        else {
            return self.err("erwartet `Project`");
        };
        let (filter, access) = match input.as_ref() {
            lir::Rel::Filter { input, cond } => (Some(self.cond(cond)?), input.as_ref()),
            other => (None, other),
        };
        let mut source = self.source(access)?;
        match (&take, &source) {
            (Take::One, Source::Fetch { .. }) | (Take::Limit(_), Source::PrefixScan { .. }) => {}
            _ => return self.err("Rückgabe passt nicht zum Zugriff"),
        }
        if filter.is_none()
            && let Some(covered) = self.index_only(&source, fields)?
        {
            source = covered;
        }
        Ok(QueryPlan {
            name: q.name.clone(),
            origin: q.origin.clone(),
            params: q.params.clone(),
            returns: q.returns.clone(),
            source,
            filter,
            record: record.clone(),
            fields: fields.clone(),
            take,
        })
    }

    fn source(&self, rel: &lir::Rel) -> Result<Source, LowerError> {
        match rel {
            lir::Rel::Get { table, key } => Ok(Source::Fetch {
                table: table.clone(),
                key: key.clone(),
            }),
            lir::Rel::IndexScan {
                table,
                index,
                prefix,
            } => {
                let t = self.table(table)?;
                let Some(ix) = t.index(index) else {
                    return self.err(format!("unbekannter Index `{table}.{index}`"));
                };
                if prefix.len() > ix.fields.len()
                    || prefix.iter().zip(&ix.fields).any(|(p, f)| p.field != *f)
                {
                    return self.err(format!("kein Präfix von `{table}.{index}`"));
                }
                let key = prefix
                    .iter()
                    .map(|p| {
                        Ok(KeyPart {
                            field: p.field.clone(),
                            enc: self.key_enc(t, &p.field)?,
                            value: p.value.clone(),
                        })
                    })
                    .collect::<Result<_, LowerError>>()?;
                Ok(Source::PrefixScan {
                    table: table.clone(),
                    index: index.clone(),
                    unique: ix.unique,
                    key,
                })
            }
            lir::Rel::Guard { .. } => self.err("`Guard` hat im MVP keinen Plan"),
            _ => self.err("erwartet `Get` oder `IndexScan`"),
        }
    }

    /// The scan as `IndexOnlyScan`, if every column of `fields` lies in
    /// the index entry (ADR 0020); `None` keeps `PrefixScan` with
    /// `FetchRow`.
    fn index_only(
        &self,
        source: &Source,
        fields: &[FieldExpr],
    ) -> Result<Option<Source>, LowerError> {
        let Source::PrefixScan {
            table,
            index,
            unique,
            key,
        } = source
        else {
            return Ok(None);
        };
        let t = self.table(table)?;
        let Some(ix) = t.index(index) else {
            return self.err(format!("unbekannter Index `{table}.{index}`"));
        };
        let mut columns = Vec::new();
        for fe in fields {
            let col = match &fe.value {
                Expr::Col(c) => c,
                Expr::Some(inner) => match inner.as_ref() {
                    Expr::Col(c) => c,
                    _ => return Ok(None),
                },
                _ => return Ok(None),
            };
            let at = if *col == t.key {
                EntryAt::RowKey
            } else if let Some(n) = ix.fields.iter().position(|f| f == col) {
                match self.key_enc(t, col)? {
                    KeyEnc::Str => return Ok(None),
                    enc => EntryAt::Key { n, enc },
                }
            } else if let Some(n) = ix.include.iter().position(|f| f == col) {
                EntryAt::Include { n }
            } else {
                return Ok(None);
            };
            if !columns.iter().any(|c: &EntryColumn| c.field == *col) {
                columns.push(EntryColumn {
                    field: col.clone(),
                    at,
                });
            }
        }
        Ok(Some(Source::IndexOnlyScan {
            table: table.clone(),
            index: index.clone(),
            unique: *unique,
            key: key.clone(),
            columns,
        }))
    }

    fn key_enc(&self, t: &lir::Table, field: &str) -> Result<KeyEnc, LowerError> {
        let Some(f) = t.fields.iter().find(|f| f.name == field) else {
            return self.err(format!("unbekanntes Feld `{}.{field}`", t.name));
        };
        Ok(match &f.ty {
            Type::Bool => KeyEnc::Bool,
            Type::I64 => KeyEnc::I64,
            Type::U64 => KeyEnc::U64,
            Type::Timestamp => KeyEnc::Timestamp,
            Type::Str(_) => KeyEnc::Str,
            Type::Enum(e) => KeyEnc::Enum(e.clone()),
            Type::Id(table) => KeyEnc::Id(table.clone()),
            Type::Opt(_) => return self.err(format!("optionales Feld `{field}` im Schlüssel")),
        })
    }

    fn cond(&self, p: &lir::Pred) -> Result<Cond, LowerError> {
        Ok(match p {
            lir::Pred::Cmp { op, lhs, rhs } => Cond::Cmp {
                op: *op,
                lhs: lhs.clone(),
                rhs: rhs.clone(),
            },
            lir::Pred::And(a, b) => Cond::And(Box::new(self.cond(a)?), Box::new(self.cond(b)?)),
            lir::Pred::Or(a, b) => Cond::Or(Box::new(self.cond(a)?), Box::new(self.cond(b)?)),
            lir::Pred::Not(a) => Cond::Not(Box::new(self.cond(a)?)),
            lir::Pred::Exists(rel) => Cond::Exists(self.source(rel)?),
        })
    }

    fn txn(&self, t: &lir::Txn) -> Result<TxnPlan, LowerError> {
        let steps = t
            .body
            .iter()
            .map(|s| self.step(s))
            .collect::<Result<_, _>>()?;
        Ok(TxnPlan {
            name: t.name.clone(),
            origin: t.origin.clone(),
            params: t.params.clone(),
            returns: t.returns.clone(),
            aborts: t.aborts.clone(),
            steps,
            ret: t.ret.clone(),
        })
    }

    fn step(&self, s: &lir::Stmt) -> Result<Step, LowerError> {
        Ok(match s {
            lir::Stmt::Read {
                bind,
                access,
                else_abort,
            } => {
                let lir::Rel::Get { table, key } = access else {
                    return self.err("`Read` ohne `Get`");
                };
                Step::Read {
                    bind: bind.clone(),
                    table: table.clone(),
                    key: key.clone(),
                    else_abort: else_abort.clone(),
                }
            }
            lir::Stmt::AbortIf { cond, abort } => Step::AbortIf {
                cond: self.cond(cond)?,
                abort: abort.clone(),
            },
            lir::Stmt::Insert {
                bind,
                table,
                values,
            } => {
                let t = self.table(table)?;
                let all: Vec<&str> = t.fields.iter().map(|f| f.name.as_str()).collect();
                Step::Insert {
                    bind: bind.clone(),
                    table: table.clone(),
                    values: values.clone(),
                    checks: self.write_checks(t, &all)?,
                }
            }
            lir::Stmt::Update { table, key, set } => {
                let t = self.table(table)?;
                let changed: Vec<&str> = set.iter().map(|fe| fe.field.as_str()).collect();
                let touches =
                    |fields: &[String]| fields.iter().any(|f| changed.contains(&f.as_str()));
                let reindex = t
                    .indexes
                    .iter()
                    .filter(|ix| touches(&ix.fields))
                    .map(|ix| ix.name.clone())
                    .collect();
                let rewrite = t
                    .indexes
                    .iter()
                    .filter(|ix| !touches(&ix.fields) && touches(&ix.include))
                    .map(|ix| ix.name.clone())
                    .collect();
                Step::Update {
                    table: table.clone(),
                    key: key.clone(),
                    set: set.clone(),
                    checks: self.write_checks(t, &changed)?,
                    reindex,
                    rewrite,
                }
            }
            lir::Stmt::Delete { table, key } => {
                self.table(table)?;
                let mut checks = Vec::new();
                for other in &self.schema.tables {
                    for f in &other.fields {
                        if f.reference.as_deref() != Some(table.as_str()) {
                            continue;
                        }
                        let Some(ix) = other
                            .indexes
                            .iter()
                            .find(|ix| ix.fields.first() == Some(&f.name))
                        else {
                            return self.err(format!(
                                "kein Index beginnt mit `{}.{}` (M2304)",
                                other.name, f.name
                            ));
                        };
                        checks.push(Check::NoRefs {
                            table: other.name.clone(),
                            field: f.name.clone(),
                            index: ix.name.clone(),
                        });
                    }
                }
                Step::Delete {
                    table: table.clone(),
                    key: key.clone(),
                    checks,
                }
            }
        })
    }

    /// The checks of an insert or update touching `fields`: first every
    /// `ref` among them (`ReferenceMissing`), then every unique index with
    /// one of them (`Conflict`), each in table order (ADR 0010, No. 5).
    fn write_checks(&self, t: &lir::Table, fields: &[&str]) -> Result<Vec<Check>, LowerError> {
        let mut checks = Vec::new();
        for f in &t.fields {
            if let Some(target) = &f.reference
                && fields.contains(&f.name.as_str())
            {
                if matches!(f.ty, Type::Opt(_)) {
                    return self.err(format!("optionales `ref`-Feld `{}`", f.name));
                }
                checks.push(Check::RefExists {
                    field: f.name.clone(),
                    target: target.clone(),
                });
            }
        }
        for ix in t.indexes.iter().filter(|ix| ix.unique) {
            if ix.fields.iter().any(|f| fields.contains(&f.as_str())) {
                checks.push(Check::UniqueFree {
                    index: ix.name.clone(),
                });
            }
        }
        Ok(checks)
    }
}

#[cfg(test)]
mod tests;
