//! Lowering of a checked program to L-IR v2.
//!
//! The program has passed all checks, so every name resolves and every
//! form is allowed. A violation here is a bug in the checker and panics.
//!
//! The lowering is canonical: literals carry the type of their counterpart,
//! a non-optional value stored into an optional slot is wrapped in
//! `Some`, `insert` and `update` list fields in table order and `Project`
//! lists them in record order.

use std::collections::HashMap;

use mesa_ir::lir;
use mesa_syntax::Span;
use mesa_syntax::ast::{
    self, Call, CallKind, Cond, Expr, ExprKind, Item, QueryDecl, StmtKind, TxnDecl, TypeExpr,
    TypeKind,
};

use crate::Program;
use crate::types::*;

/// A source file: its name as listed in `mesa.toml` and its text.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// Lowers a checked program. `sources` are indexed by the file ids of the
/// spans, i.e. in the order the files were parsed.
pub fn lower(program: &Program, project: &str, sources: &[Source<'_>]) -> lir::Module {
    let l = Lowerer {
        schema: &program.schema,
        sources,
    };
    let ops = program
        .items()
        .filter_map(|item| match item {
            Item::Query(q) => Some(lir::Op::Query(l.query(q))),
            Item::Txn(t) => Some(lir::Op::Txn(l.txn(t))),
            _ => None,
        })
        .collect();
    lir::Module {
        lir_version: lir::VERSION,
        project: project.to_string(),
        sources: sources.iter().map(|s| s.name.to_string()).collect(),
        schema: l.lower_schema(),
        ops,
    }
}

/// Lowers a checked program without its source texts, for the protocol
/// rules: they need signatures, not origins. Every origin is empty.
pub(crate) fn lower_without_sources(program: &Program) -> lir::Module {
    lower(program, "", &[])
}

/// What a name in an operation stands for.
enum Var {
    Param(Ty),
    /// A row of the table, bound by `let x = T.get(..)`.
    Row(String),
    /// The new key, bound by `let x = T.insert {..}`.
    NewId(String),
}

type Env = HashMap<String, Var>;

struct Lowerer<'a> {
    schema: &'a Schema,
    sources: &'a [Source<'a>],
}

impl Lowerer<'_> {
    // ----- schema --------------------------------------------------------

    fn lower_schema(&self) -> lir::Schema {
        lir::Schema {
            enums: self
                .schema
                .enums
                .iter()
                .map(|e| lir::Enum {
                    name: e.name.clone(),
                    variants: e.variants.clone(),
                })
                .collect(),
            tables: self
                .schema
                .tables
                .iter()
                .map(|t| lir::Table {
                    name: t.name.clone(),
                    key: t.fields[t.key].name.clone(),
                    fields: t
                        .fields
                        .iter()
                        .map(|f| lir::Field {
                            name: f.name.clone(),
                            ty: ty(&f.ty),
                            reference: f.reference.clone(),
                        })
                        .collect(),
                    indexes: t
                        .indexes
                        .iter()
                        .map(|i| lir::Index {
                            name: i.name.clone(),
                            fields: i.fields.iter().map(|&f| t.fields[f].name.clone()).collect(),
                            include: i
                                .include
                                .iter()
                                .map(|&f| t.fields[f].name.clone())
                                .collect(),
                            unique: i.unique,
                        })
                        .collect(),
                })
                .collect(),
            records: self
                .schema
                .records
                .iter()
                .map(|r| lir::Record {
                    name: r.name.clone(),
                    fields: r
                        .fields
                        .iter()
                        .map(|(name, t)| lir::RecordField {
                            name: name.clone(),
                            ty: ty(t),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn origin(&self, span: Span) -> lir::Origin {
        let Some(src) = self.sources.get(span.file) else {
            // `lower_without_sources`: no texts, no origins.
            return lir::Origin {
                file: String::new(),
                line: 0,
                column: 0,
            };
        };
        let before = &src.text[..span.start as usize];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let count = |n: usize| u32::try_from(n).expect("source files are limited to 4 GiB");
        lir::Origin {
            file: src.name.to_string(),
            line: count(before.matches('\n').count() + 1),
            column: count(before[line_start..].chars().count() + 1),
        }
    }

    fn table(&self, name: &str) -> &TableDef {
        self.schema.table(name).expect("checked: table exists")
    }

    /// Resolves a value type of a checked program.
    fn type_expr(&self, te: &TypeExpr) -> Ty {
        match &te.kind {
            TypeKind::Str { max } => Ty::Str(*max),
            TypeKind::Optional(inner) => Ty::Opt(Box::new(self.type_expr(inner))),
            TypeKind::Named(name) => match name.name.as_str() {
                "bool" => Ty::Bool,
                "i64" => Ty::I64,
                "u64" => Ty::U64,
                "timestamp" => Ty::Timestamp,
                other => Ty::Enum(other.to_string()),
            },
            TypeKind::Generic { name, arg } => {
                assert_eq!(name.name, "Id", "checked: only `Id<T>` is a value type");
                match &arg.kind {
                    TypeKind::Named(table) => Ty::Id(table.name.clone()),
                    _ => unreachable!("checked: `Id<T>` names a table"),
                }
            }
        }
    }

    fn params(&self, params: &[ast::Param]) -> (Vec<lir::Param>, Env) {
        let mut env = Env::new();
        let lowered = params
            .iter()
            .map(|p| {
                let t = self.type_expr(&p.ty);
                env.insert(p.name.name.clone(), Var::Param(t.clone()));
                lir::Param {
                    name: p.name.name.clone(),
                    ty: ty(&t),
                }
            })
            .collect();
        (lowered, env)
    }

    // ----- queries -------------------------------------------------------

    fn query(&self, q: &QueryDecl) -> lir::Query {
        let (params, env) = self.params(&q.params);
        let table = self.table(&q.access.table.name);
        let (mut rel, kind) = match &q.access.kind {
            CallKind::Get => (self.get(&q.access, table, &env), lir::RetKind::Option),
            CallKind::Index(index) => (
                self.index_scan(&q.access, &index.name, table, &env),
                lir::RetKind::Seq,
            ),
            _ => unreachable!("checked: queries only read"),
        };
        if let Some(cond) = &q.filter {
            rel = lir::Rel::Filter {
                input: Box::new(rel),
                cond: self.filter(cond, table, &env),
            };
        }
        let record_name = match &q.ret.kind {
            TypeKind::Generic { arg, .. } => match &arg.kind {
                TypeKind::Named(r) => r.name.clone(),
                _ => unreachable!("checked: the result is a record"),
            },
            _ => unreachable!("checked: queries return `Option<R>` or `Seq<R>`"),
        };
        let record = self.schema.record(&record_name).expect("checked: record");
        let fields = record
            .fields
            .iter()
            .map(|(name, rty)| {
                let (_, field) = table
                    .field(name)
                    .expect("checked: `map` matches the record");
                lir::FieldExpr {
                    field: name.clone(),
                    value: coerce(lir::Expr::Col(name.clone()), &field.ty, rty),
                }
            })
            .collect();
        rel = lir::Rel::Project {
            input: Box::new(rel),
            record: record_name.clone(),
            fields,
        };
        if let Some(limit) = &q.limit {
            rel = lir::Rel::Limit {
                input: Box::new(rel),
                n: limit.value,
            };
        }
        lir::Query {
            name: q.name.name.clone(),
            origin: self.origin(q.span),
            params,
            returns: lir::QueryReturns {
                kind,
                record: record_name,
            },
            body: rel,
        }
    }

    fn get(&self, call: &Call, table: &TableDef, env: &Env) -> lir::Rel {
        lir::Rel::Get {
            table: table.name.clone(),
            key: self.key(call, table, env),
        }
    }

    fn key(&self, call: &Call, table: &TableDef, env: &Env) -> lir::Expr {
        let [arg] = call.args.as_slice() else {
            unreachable!("checked: exactly one key")
        };
        self.value(&arg.value, &Ty::Id(table.name.clone()), env)
    }

    fn index_scan(&self, call: &Call, index: &str, table: &TableDef, env: &Env) -> lir::Rel {
        let def = table.index(index).expect("checked: index exists");
        let prefix = call
            .args
            .iter()
            .zip(&def.fields)
            .map(|(arg, &pos)| {
                let field = &table.fields[pos];
                lir::FieldExpr {
                    field: field.name.clone(),
                    value: self.value(&arg.value, &field.ty, env),
                }
            })
            .collect();
        lir::Rel::IndexScan {
            table: table.name.clone(),
            index: def.name.clone(),
            prefix,
        }
    }

    /// A `filter` condition: names are row fields or parameters.
    fn filter(&self, cond: &Cond, table: &TableDef, env: &Env) -> lir::Pred {
        match cond {
            Cond::And(a, b) => lir::Pred::And(
                Box::new(self.filter(a, table, env)),
                Box::new(self.filter(b, table, env)),
            ),
            Cond::Or(a, b) => lir::Pred::Or(
                Box::new(self.filter(a, table, env)),
                Box::new(self.filter(b, table, env)),
            ),
            Cond::Not(inner, _) => lir::Pred::Not(Box::new(self.filter(inner, table, env))),
            Cond::Cmp { lhs, op, rhs, .. } => self.cmp(lhs, *op, rhs, |e| match &e.kind {
                ExprKind::Name(name) => Some(match table.field(name) {
                    Some((_, def)) => (lir::Expr::Col(name.clone()), def.ty.clone()),
                    None => self.typed(e, env),
                }),
                _ => None,
            }),
            Cond::Exists { .. } => unreachable!("checked: no `exists` in `filter`"),
        }
    }

    // ----- transactions --------------------------------------------------

    fn txn(&self, t: &TxnDecl) -> lir::Txn {
        let (params, mut env) = self.params(&t.params);
        let returns = t.ret.as_ref().map(|te| self.type_expr(te));
        let mut aborts: Vec<String> = Vec::new();
        let mut note_abort = |name: &str| {
            if !aborts.iter().any(|a| a == name) {
                aborts.push(name.to_string());
            }
            name.to_string()
        };
        let mut body = Vec::new();
        let mut ret = None;

        for stmt in &t.body {
            match &stmt.kind {
                StmtKind::Let {
                    name,
                    call,
                    else_abort,
                } => {
                    let bind = (name.name != "_").then(|| name.name.clone());
                    let table = self.table(&call.table.name);
                    match &call.kind {
                        CallKind::Get => {
                            let abort = else_abort
                                .as_ref()
                                .and_then(|a| a.name.as_ref())
                                .expect("checked: `get` in `let` has `else abort Name`");
                            body.push(lir::Stmt::Read {
                                bind: bind.clone(),
                                access: self.get(call, table, &env),
                                else_abort: note_abort(&abort.name),
                            });
                            if let Some(b) = bind {
                                env.insert(b, Var::Row(table.name.clone()));
                            }
                        }
                        CallKind::Insert(assigns) => {
                            let values = self.assigns(assigns, table, &env, true);
                            body.push(lir::Stmt::Insert {
                                bind: bind.clone(),
                                table: table.name.clone(),
                                values,
                            });
                            if let Some(b) = bind {
                                env.insert(b, Var::NewId(table.name.clone()));
                            }
                        }
                        _ => unreachable!("checked: `let` binds `get` or `insert`"),
                    }
                }
                StmtKind::If { cond, abort } => {
                    let name = abort.name.as_ref().expect("checked: `abort` has a name");
                    body.push(lir::Stmt::AbortIf {
                        cond: self.txn_cond(cond, &env),
                        abort: note_abort(&name.name),
                    });
                }
                StmtKind::Exec(call) => {
                    let table = self.table(&call.table.name);
                    let key = self.key(call, table, &env);
                    body.push(match &call.kind {
                        CallKind::Update(assigns) => lir::Stmt::Update {
                            table: table.name.clone(),
                            key,
                            set: self.assigns(assigns, table, &env, false),
                        },
                        CallKind::Delete => lir::Stmt::Delete {
                            table: table.name.clone(),
                            key,
                        },
                        _ => unreachable!("checked: only `update` and `delete` stand alone"),
                    });
                }
                StmtKind::Return(e) => {
                    let rty = returns.as_ref().expect("checked: `return` has a type");
                    ret = Some(self.value(e, rty, &env));
                }
            }
        }

        lir::Txn {
            name: t.name.name.clone(),
            origin: self.origin(t.span),
            params,
            returns: returns.as_ref().map(ty),
            aborts,
            body,
            ret,
        }
    }

    /// Field assignments in table order. For `insert` (`all`) every field
    /// except the key is set; the key is `auto`.
    fn assigns(
        &self,
        assigns: &ast::Assigns,
        table: &TableDef,
        env: &Env,
        all: bool,
    ) -> Vec<lir::FieldExpr> {
        table
            .fields
            .iter()
            .enumerate()
            .filter(|(pos, _)| !table.is_key(*pos))
            .filter_map(|(_, field)| {
                let item = assigns.items.iter().find(|a| a.field.name == field.name);
                assert!(!all || item.is_some(), "checked: `insert` sets all fields");
                item.map(|a| lir::FieldExpr {
                    field: field.name.clone(),
                    value: self.value(&a.value, &field.ty, env),
                })
            })
            .collect()
    }

    fn txn_cond(&self, cond: &Cond, env: &Env) -> lir::Pred {
        match cond {
            Cond::And(a, b) => lir::Pred::And(
                Box::new(self.txn_cond(a, env)),
                Box::new(self.txn_cond(b, env)),
            ),
            Cond::Or(a, b) => lir::Pred::Or(
                Box::new(self.txn_cond(a, env)),
                Box::new(self.txn_cond(b, env)),
            ),
            Cond::Not(inner, _) => lir::Pred::Not(Box::new(self.txn_cond(inner, env))),
            Cond::Cmp { lhs, op, rhs, .. } => self.cmp(lhs, *op, rhs, |e| {
                (!is_literal(e)).then(|| self.typed(e, env))
            }),
            Cond::Exists { call, .. } => {
                let table = self.table(&call.table.name);
                let rel = match &call.kind {
                    CallKind::Get => self.get(call, table, env),
                    CallKind::Index(index) => self.index_scan(call, &index.name, table, env),
                    _ => unreachable!("checked: `exists` only reads"),
                };
                lir::Pred::Exists(Box::new(rel))
            }
        }
    }

    // ----- expressions ---------------------------------------------------

    /// A comparison. `resolve` lowers a side that is not a literal; a
    /// literal takes the type of the other side.
    fn cmp(
        &self,
        lhs: &Expr,
        op: ast::CmpOp,
        rhs: &Expr,
        resolve: impl Fn(&Expr) -> Option<(lir::Expr, Ty)>,
    ) -> lir::Pred {
        let (lhs, rhs) = match (resolve(lhs), resolve(rhs)) {
            (Some((l, _)), Some((r, _))) => (l, r),
            (Some((l, t)), None) => (l, lir::Expr::Const(literal(rhs, &t))),
            (None, Some((r, t))) => (lir::Expr::Const(literal(lhs, &t)), r),
            (None, None) => unreachable!("checked: no comparison of two literals"),
        };
        let op = match op {
            ast::CmpOp::Eq => lir::CmpOp::Eq,
            ast::CmpOp::Ne => lir::CmpOp::Ne,
            ast::CmpOp::Lt => lir::CmpOp::Lt,
            ast::CmpOp::Le => lir::CmpOp::Le,
            ast::CmpOp::Gt => lir::CmpOp::Gt,
            ast::CmpOp::Ge => lir::CmpOp::Ge,
        };
        lir::Pred::Cmp { op, lhs, rhs }
    }

    /// A value stored where `expected` is wanted.
    fn value(&self, e: &Expr, expected: &Ty, env: &Env) -> lir::Expr {
        if is_literal(e) {
            let base = match expected {
                Ty::Opt(inner) => inner.as_ref(),
                t => t,
            };
            coerce(lir::Expr::Const(literal(e, base)), base, expected)
        } else {
            let (x, t) = self.typed(e, env);
            coerce(x, &t, expected)
        }
    }

    /// A name, row field or `now()` with its type.
    fn typed(&self, e: &Expr, env: &Env) -> (lir::Expr, Ty) {
        match &e.kind {
            ExprKind::Name(name) => match env.get(name).expect("checked: name is defined") {
                Var::Param(t) => (lir::Expr::Param(name.clone()), t.clone()),
                Var::NewId(table) => (lir::Expr::Var(name.clone()), Ty::Id(table.clone())),
                Var::Row(_) => unreachable!("checked: a whole row is no value"),
            },
            ExprKind::Field { base, field } => {
                let Some(Var::Row(table)) = env.get(&base.name) else {
                    unreachable!("checked: only rows have fields")
                };
                let (_, def) = self
                    .table(table)
                    .field(&field.name)
                    .expect("checked: field exists");
                (
                    lir::Expr::VarField {
                        var: base.name.clone(),
                        field: field.name.clone(),
                    },
                    def.ty.clone(),
                )
            }
            ExprKind::Now => (lir::Expr::Now, Ty::Timestamp),
            ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Auto => {
                unreachable!("literals and `auto` are typed by their context")
            }
        }
    }
}

fn is_literal(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_)
    )
}

/// A literal as a value of the (non-optional) type `t`.
fn literal(e: &Expr, t: &Ty) -> lir::Value {
    match (&e.kind, t) {
        (ExprKind::Bool(b), Ty::Bool) => lir::Value::Bool(*b),
        (ExprKind::Int(v), Ty::U64) => lir::Value::U64(u64::try_from(*v).expect("checked range")),
        (ExprKind::Int(v), Ty::I64) => lir::Value::I64(i64::try_from(*v).expect("checked range")),
        (ExprKind::Int(v), Ty::Timestamp) => {
            lir::Value::Timestamp(i64::try_from(*v).expect("checked range"))
        }
        (ExprKind::Str(s), Ty::Str(_)) => lir::Value::Str(s.clone()),
        (ExprKind::Str(s), Ty::Enum(name)) => lir::Value::Enum {
            name: name.clone(),
            variant: s.clone(),
        },
        _ => unreachable!("checked: literal {:?} fits `{t}`", e.kind),
    }
}

/// Wraps a non-optional value stored into an optional slot.
fn coerce(e: lir::Expr, src: &Ty, dst: &Ty) -> lir::Expr {
    if dst.is_optional() && !src.is_optional() {
        lir::Expr::Some(Box::new(e))
    } else {
        e
    }
}

fn ty(t: &Ty) -> lir::Type {
    match t {
        Ty::Bool => lir::Type::Bool,
        Ty::I64 => lir::Type::I64,
        Ty::U64 => lir::Type::U64,
        Ty::Timestamp => lir::Type::Timestamp,
        Ty::Str(n) => lir::Type::Str(*n),
        Ty::Enum(name) => lir::Type::Enum(name.clone()),
        Ty::Id(table) => lir::Type::Id(table.clone()),
        Ty::Opt(inner) => lir::Type::Opt(Box::new(ty(inner))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesa_ir::lir::{Expr as E, Pred, Rel, Stmt, Value};

    const TODO: &str = include_str!("../../../examples/todo/todo.mesa");

    fn module(src: &str) -> lir::Module {
        let file = mesa_syntax::parse(0, src).expect("parses");
        let program = crate::check(vec![file]).unwrap_or_else(|d| panic!("{d:#?}"));
        lower(
            &program,
            "t",
            &[Source {
                name: "t.mesa",
                text: src,
            }],
        )
    }

    fn golden_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/lir/todo.lir.json")
    }

    /// The L-IR of the TODO app is the boundary; every change shows up in
    /// this file. Set `MESA_BLESS=1` to rewrite it.
    #[test]
    fn todo_golden() {
        let file = mesa_syntax::parse(0, TODO).expect("parses");
        let program = crate::check(vec![file]).expect("checks");
        let m = lower(
            &program,
            "todo",
            &[Source {
                name: "todo.mesa",
                text: TODO,
            }],
        );
        let json = m.to_json();
        assert_eq!(lir::Module::from_json(&json).expect("loads"), m);
        if std::env::var_os("MESA_BLESS").is_some() {
            std::fs::write(golden_path(), &json).unwrap();
            return;
        }
        let expected = std::fs::read_to_string(golden_path())
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            expected == json,
            "tests/lir/todo.lir.json weicht ab (MESA_BLESS=1 schreibt sie neu)"
        );
        assert_eq!(m.ops.len(), 11);
        assert_eq!(m.op("open_todos").unwrap().origin().line, 43);
    }

    const BASE: &str = "
        enum P { low, high }
        table a { id: u64 key  name: str[..10]  n: i64  t: timestamp  index by_name(name) unique }
        table b { id: u64 key  a_id: Id<a> ref a.id  p: P  d: timestamp?  index by_a(a_id, p) }
        record R { id: Id<b>  d: timestamp? }
        record S { id: Id<a>  name: str[..20]  n: i64?  t: timestamp }
    ";

    #[test]
    fn literals_take_the_type_of_their_counterpart() {
        let m = module(&format!(
            "{BASE} query q(x: Id<a>) -> Seq<R> {{ b.by_a(a_id = x, p = \"high\") |> map {{ id, d }} |> limit 5 }}"
        ));
        let lir::Op::Query(q) = m.op("q").unwrap() else {
            panic!()
        };
        let Rel::Limit { input, .. } = &q.body else {
            panic!()
        };
        let Rel::Project { input, .. } = input.as_ref() else {
            panic!()
        };
        let Rel::IndexScan { prefix, .. } = input.as_ref() else {
            panic!()
        };
        assert_eq!(prefix[0].value, E::Param("x".into()));
        assert_eq!(
            prefix[1].value,
            E::Const(Value::Enum {
                name: "P".into(),
                variant: "high".into()
            })
        );

        let m = module(&format!(
            "{BASE} query q(s: str[..3]) -> Seq<S> {{ a.by_name() |> filter 7 > n and t >= 5 or name == s |> map {{ n, t, id, name }} |> limit 5 }}"
        ));
        let lir::Op::Query(q) = m.op("q").unwrap() else {
            panic!()
        };
        assert_eq!(
            q.to_string(),
            "\
Query q(s: str[..3]) -> Seq<S>  // L-IR v2, t.mesa:7:6
  Limit 5
    Project S {id, name, n = some(n), t}
      Filter (7 > n and t >= 5) or name == $s
        IndexScan a.by_name prefix()
"
        );
        let Rel::Limit { input, .. } = &q.body else {
            panic!()
        };
        let Rel::Project { input, .. } = input.as_ref() else {
            panic!()
        };
        let Rel::Filter { cond, .. } = input.as_ref() else {
            panic!()
        };
        let Pred::Or(left, _) = cond else { panic!() };
        let Pred::And(a, b) = left.as_ref() else {
            panic!()
        };
        assert!(matches!(
            a.as_ref(),
            Pred::Cmp {
                lhs: E::Const(Value::I64(7)),
                ..
            }
        ));
        assert!(matches!(
            b.as_ref(),
            Pred::Cmp {
                rhs: E::Const(Value::Timestamp(5)),
                ..
            }
        ));
    }

    #[test]
    fn txn_statements() {
        let m = module(&format!(
            "{BASE} txn t(x: Id<a>, w: timestamp) -> timestamp {{
                 let r = a.get(x) else abort Missing
                 if r.n < 0 or exists(b.by_a(a_id = x)) {{ abort Busy }}
                 if r.name == \"\" {{ abort Missing }}
                 let y = b.insert {{ d: w, p: \"low\", a_id: r.id, id: auto }}
                 b.update(y) {{ d: 5, p: \"high\" }}
                 return r.t
             }}"
        ));
        let lir::Op::Txn(t) = m.op("t").unwrap() else {
            panic!()
        };
        assert_eq!(t.aborts, ["Missing", "Busy"]);
        assert_eq!(
            t.to_string(),
            "\
Txn t(x: Id<a>, w: timestamp) -> timestamp  // L-IR v2, t.mesa:7:6
  let r = Get a $x else Abort(Missing)
  If r.n < 0 or exists(IndexScan b.by_a prefix(a_id = $x)) Abort(Busy)
  If r.name == \"\" Abort(Missing)
  let y = Insert b {a_id = r.id, p = P.low, d = some($w)}
  Update b y {p = P.high, d = some(5)}
  Return r.t
"
        );
        assert!(matches!(
            &t.body[4],
            Stmt::Update { set, .. } if set[1].value == E::Some(Box::new(E::Const(Value::Timestamp(5))))
        ));
    }

    #[test]
    fn unbound_let_and_now() {
        let m = module(&format!(
            "{BASE} txn t(x: Id<a>) {{ let _ = a.get(x) else abort Missing  a.update(x) {{ t: now() }} }}"
        ));
        let lir::Op::Txn(t) = m.op("t").unwrap() else {
            panic!()
        };
        assert!(matches!(&t.body[0], Stmt::Read { bind: None, .. }));
        assert_eq!(t.ret, None);
        assert_eq!(
            t.to_string().lines().nth(2),
            Some("  Update a $x {t = now()}")
        );
    }
}
