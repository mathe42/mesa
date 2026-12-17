//! Text form of the L-IR, as shown by `mesa explain`.
//!
//! ```text
//! Query open_todos(list: Id<lists>) -> Seq<TodoRow>  // L-IR v1
//!   Limit 500
//!     Project TodoRow {id, title, done, priority, due, created}
//!       IndexScan todos.by_list prefix(list_id = $list, done = false)
//! ```

use std::fmt::{self, Write};

use super::*;

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Op::Query(q) => q.fmt(f),
            Op::Txn(t) => t.fmt(f),
        }
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.returns.kind {
            RetKind::Option => "Option",
            RetKind::Seq => "Seq",
        };
        writeln!(
            f,
            "Query {}({}) -> {kind}<{}>  // L-IR v{VERSION}, {}",
            self.name,
            params(&self.params),
            self.returns.record,
            self.origin
        )?;
        rel_tree(f, &self.body, 1)
    }
}

impl fmt::Display for Txn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ret = match &self.returns {
            Some(ty) => format!(" -> {ty}"),
            None => String::new(),
        };
        writeln!(
            f,
            "Txn {}({}){ret}  // L-IR v{VERSION}, {}",
            self.name,
            params(&self.params),
            self.origin
        )?;
        for stmt in &self.body {
            writeln!(f, "  {stmt}")?;
        }
        if let Some(e) = &self.ret {
            writeln!(f, "  Return {e}")?;
        }
        Ok(())
    }
}

fn params(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rel_tree(f: &mut fmt::Formatter<'_>, rel: &Rel, depth: usize) -> fmt::Result {
    let pad = "  ".repeat(depth);
    match rel {
        Rel::Get { .. } | Rel::IndexScan { .. } => writeln!(f, "{pad}{rel}"),
        Rel::Filter { input, cond } => {
            writeln!(f, "{pad}Filter {cond}")?;
            rel_tree(f, input, depth + 1)
        }
        Rel::Project {
            input,
            record,
            fields,
        } => {
            writeln!(f, "{pad}Project {record} {{{}}}", projection(fields))?;
            rel_tree(f, input, depth + 1)
        }
        Rel::Limit { input, n } => {
            writeln!(f, "{pad}Limit {n}")?;
            rel_tree(f, input, depth + 1)
        }
        Rel::Guard {
            input,
            policy,
            cond,
        } => {
            writeln!(f, "{pad}Guard {policy} {cond}")?;
            rel_tree(f, input, depth + 1)
        }
    }
}

/// `{id, due = some(due)}`: a field that just copies its column is shown by
/// name only.
fn projection(fields: &[FieldExpr]) -> String {
    fields
        .iter()
        .map(|fe| match &fe.value {
            Expr::Col(c) if *c == fe.field => fe.field.clone(),
            v => format!("{} = {v}", fe.field),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn assigns(fields: &[FieldExpr]) -> String {
    fields
        .iter()
        .map(|fe| format!("{} = {}", fe.field, fe.value))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Single-line form of a row source, used inside statements and `exists`.
impl fmt::Display for Rel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rel::Get { table, key } => write!(f, "Get {table} {key}"),
            Rel::IndexScan {
                table,
                index,
                prefix,
            } => write!(f, "IndexScan {table}.{index} prefix({})", assigns(prefix)),
            Rel::Filter { input, cond } => write!(f, "Filter {cond} ({input})"),
            Rel::Project {
                input,
                record,
                fields,
            } => write!(f, "Project {record} {{{}}} ({input})", projection(fields)),
            Rel::Limit { input, n } => write!(f, "Limit {n} ({input})"),
            Rel::Guard {
                input,
                policy,
                cond,
            } => write!(f, "Guard {policy} {cond} ({input})"),
        }
    }
}

impl fmt::Display for Stmt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bind = |b: &Option<String>| match b {
            Some(name) => format!("let {name} = "),
            None => String::new(),
        };
        match self {
            Stmt::Read {
                bind: b,
                access,
                else_abort,
            } => write!(f, "{}{access} else Abort({else_abort})", bind(b)),
            Stmt::AbortIf { cond, abort } => write!(f, "If {cond} Abort({abort})"),
            Stmt::Insert {
                bind: b,
                table,
                values,
            } => write!(f, "{}Insert {table} {{{}}}", bind(b), assigns(values)),
            Stmt::Update { table, key, set } => {
                write!(f, "Update {table} {key} {{{}}}", assigns(set))
            }
            Stmt::Delete { table, key } => write!(f, "Delete {table} {key}"),
        }
    }
}

impl fmt::Display for Pred {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Pred::Cmp { op, lhs, rhs } => write!(f, "{lhs} {} {rhs}", op.symbol()),
            Pred::And(a, b) => write!(f, "{} and {}", operand(a, "and"), operand(b, "and")),
            Pred::Or(a, b) => write!(f, "{} or {}", operand(a, "or"), operand(b, "or")),
            Pred::Not(inner) => write!(f, "not {}", operand(inner, "not")),
            Pred::Exists(rel) => write!(f, "exists({rel})"),
        }
    }
}

/// Parenthesizes a compound operand unless it is the same `and`/`or`.
fn operand(p: &Pred, parent: &str) -> String {
    match p {
        Pred::And(..) if parent != "and" => format!("({p})"),
        Pred::Or(..) if parent != "or" => format!("({p})"),
        Pred::Not(..) if parent == "not" => format!("({p})"),
        _ => p.to_string(),
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Param(p) => write!(f, "${p}"),
            Expr::Var(v) => write!(f, "{v}"),
            Expr::VarField { var, field } => write!(f, "{var}.{field}"),
            Expr::Col(c) => write!(f, "{c}"),
            Expr::Const(v) => write!(f, "{v}"),
            Expr::Now => write!(f, "now()"),
            Expr::Some(inner) => write!(f, "some({inner})"),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::I64(v) | Value::Timestamp(v) => write!(f, "{v}"),
            Value::U64(v) => write!(f, "{v}"),
            Value::Str(s) => {
                f.write_char('"')?;
                f.write_str(s)?;
                f.write_char('"')
            }
            Value::Enum { name, variant } => write!(f, "{name}.{variant}"),
            Value::Id(id) => write!(f, "#{id}"),
            Value::None => write!(f, "none"),
            Value::Some(inner) => write!(f, "some({inner})"),
        }
    }
}
