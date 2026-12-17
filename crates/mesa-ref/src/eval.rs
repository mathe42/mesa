//! Evaluation of L-IR nodes, one function per node kind, as literal as
//! `spec/semantics.md` puts it.

use std::cmp::Ordering;
use std::collections::HashMap;

use mesa_ir::lir::{
    CmpOp, Expr, FieldExpr, Pred, Query, Rel, RetKind, Schema, Stmt, Table, Txn, Value,
};

use crate::value::{compare, referenced};
use crate::{Abort, IdScheme, QueryResult, Record, State, TxnResult};

/// What a transaction variable holds.
enum Bound {
    /// A row read by `Read`, as it was when it was read.
    Row { table: String, row: Vec<Value> },
    /// A key handed out by `Insert`.
    Id(u64),
}

/// Names visible to expressions.
struct Env {
    params: HashMap<String, Value>,
    vars: HashMap<String, Bound>,
    /// The transaction time; `None` in queries.
    now: Option<i64>,
}

/// The current row of `Filter`, `Project` and `Guard`.
type Row<'a> = Option<(&'a Table, &'a [Value])>;

/// Rows of one table, or records after `Project`.
enum Items {
    Rows(Vec<Vec<Value>>),
    Records(Vec<Record>),
}

impl Items {
    fn len(&self) -> usize {
        match self {
            Items::Rows(r) => r.len(),
            Items::Records(r) => r.len(),
        }
    }

    fn truncate(&mut self, n: usize) {
        match self {
            Items::Rows(r) => r.truncate(n),
            Items::Records(r) => r.truncate(n),
        }
    }
}

struct Out<'s> {
    table: &'s Table,
    items: Items,
    truncated: bool,
}

struct Eval<'s> {
    schema: &'s Schema,
    state: &'s State,
    env: &'s Env,
}

pub(crate) fn query(
    schema: &Schema,
    state: &State,
    q: &Query,
    params: HashMap<String, Value>,
) -> QueryResult {
    let env = Env {
        params,
        vars: HashMap::new(),
        now: None,
    };
    let ev = Eval {
        schema,
        state,
        env: &env,
    };
    let out = ev.rel(&q.body);
    let Items::Records(records) = out.items else {
        panic!("die Abfrage `{}` endet nicht mit `Project`", q.name)
    };
    match q.returns.kind {
        RetKind::Option => {
            assert!(records.len() <= 1, "`get` liefert höchstens eine Zeile");
            QueryResult::One(records.into_iter().next())
        }
        RetKind::Seq => QueryResult::Many {
            rows: records,
            truncated: out.truncated,
        },
    }
}

pub(crate) fn txn(
    schema: &Schema,
    state: &mut State,
    t: &Txn,
    params: HashMap<String, Value>,
    now: i64,
    ids: &dyn IdScheme,
) -> TxnResult {
    let mut env = Env {
        params,
        vars: HashMap::new(),
        now: Some(now),
    };
    for stmt in &t.body {
        match stmt {
            Stmt::Read {
                bind,
                access,
                else_abort,
            } => {
                let ev = Eval {
                    schema,
                    state,
                    env: &env,
                };
                let out = ev.rel(access);
                let table = out.table.name.clone();
                let Items::Rows(mut rows) = out.items else {
                    panic!("`Read` liest Zeilen, keine Records")
                };
                if rows.is_empty() {
                    return Err(Abort::User(else_abort.clone()));
                }
                if let Some(b) = bind {
                    let row = rows.swap_remove(0);
                    env.vars.insert(b.clone(), Bound::Row { table, row });
                }
            }
            Stmt::AbortIf { cond, abort } => {
                let ev = Eval {
                    schema,
                    state,
                    env: &env,
                };
                if ev.pred(cond, None) {
                    return Err(Abort::User(abort.clone()));
                }
            }
            Stmt::Insert {
                bind,
                table,
                values,
            } => {
                let def = table_def(schema, table);
                let counter = state.counters[table] + 1;
                let id = ids.id(table, counter);
                let mut row: Vec<Option<Value>> = vec![None; def.fields.len()];
                row[def.key_pos()] = Some(Value::Id(id));
                let ev = Eval {
                    schema,
                    state,
                    env: &env,
                };
                for fe in values {
                    row[field_pos(def, &fe.field)] = Some(ev.expr(&fe.value, None));
                }
                let row: Vec<Value> = row
                    .into_iter()
                    .zip(&def.fields)
                    .map(|(v, f)| v.unwrap_or_else(|| panic!("`Insert` setzt `{}` nicht", f.name)))
                    .collect();
                check_refs(state, def, &row, def.fields.iter().map(|f| &f.name))?;
                check_unique(schema, state, def, &row, None)?;
                let rows = state.tables.get_mut(table).expect("table");
                assert!(
                    !rows.contains_key(&id),
                    "`auto` hat die vergebene ID {table}#{id} erneut erzeugt"
                );
                rows.insert(id, row);
                state.counters.insert(table.clone(), counter);
                if let Some(b) = bind {
                    env.vars.insert(b.clone(), Bound::Id(id));
                }
            }
            Stmt::Update { table, key, set } => {
                let def = table_def(schema, table);
                let ev = Eval {
                    schema,
                    state,
                    env: &env,
                };
                let id = key_of(&ev.expr(key, None));
                let mut row = state.tables[table]
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| panic!("`Update` auf fehlende Zeile {table}#{id} (M2207)"));
                for fe in set {
                    assert!(fe.field != def.key, "`Update` ändert den Schlüssel");
                    row[field_pos(def, &fe.field)] = ev.expr(&fe.value, None);
                }
                check_refs(state, def, &row, set.iter().map(|fe| &fe.field))?;
                check_unique(schema, state, def, &row, Some(id))?;
                state.tables.get_mut(table).expect("table").insert(id, row);
            }
            Stmt::Delete { table, key } => {
                let ev = Eval {
                    schema,
                    state,
                    env: &env,
                };
                let id = key_of(&ev.expr(key, None));
                assert!(
                    state.tables[table].contains_key(&id),
                    "`Delete` auf fehlende Zeile {table}#{id} (M2207)"
                );
                for other in &schema.tables {
                    for (pos, f) in other.fields.iter().enumerate() {
                        if f.reference.as_deref() != Some(table.as_str()) {
                            continue;
                        }
                        let in_use = state.tables[&other.name].iter().any(|(rid, row)| {
                            !(other.name == *table && *rid == id)
                                && referenced(&row[pos]) == Some(id)
                        });
                        if in_use {
                            return Err(Abort::ReferenceInUse);
                        }
                    }
                }
                state.tables.get_mut(table).expect("table").remove(&id);
            }
        }
    }
    let ev = Eval {
        schema,
        state,
        env: &env,
    };
    Ok(t.ret.as_ref().map(|e| ev.expr(e, None)))
}

/// `ReferenceMissing` if one of the named `ref` fields points nowhere.
/// Fields are checked in table order.
fn check_refs<'a>(
    state: &State,
    def: &Table,
    row: &[Value],
    fields: impl Iterator<Item = &'a String>,
) -> Result<(), Abort> {
    let names: Vec<&String> = fields.collect();
    for (pos, f) in def.fields.iter().enumerate() {
        if !names.contains(&&f.name) {
            continue;
        }
        if let (Some(target), Some(id)) = (&f.reference, referenced(&row[pos]))
            && !state.tables[target].contains_key(&id)
        {
            return Err(Abort::ReferenceMissing);
        }
    }
    Ok(())
}

/// `Conflict` if another row holds the same values in a unique index.
fn check_unique(
    schema: &Schema,
    state: &State,
    def: &Table,
    row: &[Value],
    own: Option<u64>,
) -> Result<(), Abort> {
    for index in def.indexes.iter().filter(|i| i.unique) {
        let pos: Vec<usize> = index.fields.iter().map(|f| field_pos(def, f)).collect();
        let clash = state.tables[&def.name].iter().any(|(id, other)| {
            Some(*id) != own
                && pos
                    .iter()
                    .all(|&p| compare(schema, &other[p], &row[p]) == Ordering::Equal)
        });
        if clash {
            return Err(Abort::Conflict);
        }
    }
    Ok(())
}

impl<'s> Eval<'s> {
    fn rel(&self, rel: &Rel) -> Out<'s> {
        match rel {
            Rel::Get { table, key } => {
                let def = table_def(self.schema, table);
                let id = key_of(&self.expr(key, None));
                let rows = self.state.tables[table]
                    .get(&id)
                    .cloned()
                    .into_iter()
                    .collect();
                Out {
                    table: def,
                    items: Items::Rows(rows),
                    truncated: false,
                }
            }
            Rel::IndexScan {
                table,
                index,
                prefix,
            } => self.index_scan(table, index, prefix),
            Rel::Filter { input, cond } | Rel::Guard { input, cond, .. } => {
                let mut out = self.rel(input);
                let Items::Rows(rows) = out.items else {
                    panic!("`Filter` und `Guard` stehen vor `Project`")
                };
                let table = out.table;
                out.items = Items::Rows(
                    rows.into_iter()
                        .filter(|row| self.pred(cond, Some((table, row))))
                        .collect(),
                );
                out
            }
            Rel::Project {
                input,
                record,
                fields,
            } => {
                let mut out = self.rel(input);
                let Items::Rows(rows) = out.items else {
                    panic!("`Project` steht nur einmal")
                };
                let table = out.table;
                out.items = Items::Records(
                    rows.iter()
                        .map(|row| Record {
                            name: record.clone(),
                            fields: fields
                                .iter()
                                .map(|fe| {
                                    (fe.field.clone(), self.expr(&fe.value, Some((table, row))))
                                })
                                .collect(),
                        })
                        .collect(),
                );
                out
            }
            Rel::Limit { input, n } => {
                let mut out = self.rel(input);
                let n = usize::try_from(*n).unwrap_or(usize::MAX);
                if out.items.len() > n {
                    out.items.truncate(n);
                    out.truncated = true;
                }
                out
            }
        }
    }

    /// All rows whose leading index fields equal the prefix, ordered by
    /// the index fields and then by the key.
    fn index_scan(&self, table: &str, index: &str, prefix: &[FieldExpr]) -> Out<'s> {
        let def = table_def(self.schema, table);
        let idx = def
            .index(index)
            .unwrap_or_else(|| panic!("`{table}` hat keinen Index `{index}`"));
        let mut wanted = Vec::new();
        for (i, fe) in prefix.iter().enumerate() {
            assert_eq!(
                idx.fields.get(i),
                Some(&fe.field),
                "kein Präfix von `{index}`"
            );
            wanted.push((field_pos(def, &fe.field), self.expr(&fe.value, None)));
        }
        let mut rows: Vec<Vec<Value>> = self.state.tables[table]
            .values()
            .filter(|row| {
                wanted
                    .iter()
                    .all(|(p, v)| compare(self.schema, &row[*p], v) == Ordering::Equal)
            })
            .cloned()
            .collect();
        let mut order: Vec<usize> = idx.fields.iter().map(|f| field_pos(def, f)).collect();
        order.push(def.key_pos());
        rows.sort_by(|a, b| {
            order
                .iter()
                .map(|&p| compare(self.schema, &a[p], &b[p]))
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        });
        Out {
            table: def,
            items: Items::Rows(rows),
            truncated: false,
        }
    }

    fn pred(&self, p: &Pred, row: Row<'_>) -> bool {
        match p {
            Pred::Cmp { op, lhs, rhs } => {
                let o = compare(self.schema, &self.expr(lhs, row), &self.expr(rhs, row));
                match op {
                    CmpOp::Eq => o.is_eq(),
                    CmpOp::Ne => o.is_ne(),
                    CmpOp::Lt => o.is_lt(),
                    CmpOp::Le => o.is_le(),
                    CmpOp::Gt => o.is_gt(),
                    CmpOp::Ge => o.is_ge(),
                }
            }
            Pred::And(a, b) => self.pred(a, row) && self.pred(b, row),
            Pred::Or(a, b) => self.pred(a, row) || self.pred(b, row),
            Pred::Not(inner) => !self.pred(inner, row),
            Pred::Exists(rel) => self.rel(rel).items.len() > 0,
        }
    }

    fn expr(&self, e: &Expr, row: Row<'_>) -> Value {
        match e {
            Expr::Param(p) => self.env.params[p].clone(),
            Expr::Var(v) => match self.env.vars.get(v) {
                Some(Bound::Id(id)) => Value::Id(*id),
                _ => panic!("`{v}` ist keine neue ID"),
            },
            Expr::VarField { var, field } => match self.env.vars.get(var) {
                Some(Bound::Row { table, row }) => {
                    row[field_pos(table_def(self.schema, table), field)].clone()
                }
                _ => panic!("`{var}` ist keine gelesene Zeile"),
            },
            Expr::Col(c) => {
                let (table, values) = row.expect("`Col` nur mit aktueller Zeile");
                values[field_pos(table, c)].clone()
            }
            Expr::Const(v) => v.clone(),
            Expr::Now => Value::Timestamp(self.env.now.expect("`now()` nur in Transaktionen")),
            Expr::Some(inner) => Value::Some(Box::new(self.expr(inner, row))),
        }
    }
}

fn table_def<'s>(schema: &'s Schema, name: &str) -> &'s Table {
    schema
        .table(name)
        .unwrap_or_else(|| panic!("unbekannte Tabelle `{name}`"))
}

fn field_pos(table: &Table, field: &str) -> usize {
    table
        .field_pos(field)
        .unwrap_or_else(|| panic!("`{}` hat kein Feld `{field}`", table.name))
}

fn key_of(v: &Value) -> u64 {
    match v {
        Value::Id(id) => *id,
        _ => panic!("kein Schlüssel: {v:?}"),
    }
}
