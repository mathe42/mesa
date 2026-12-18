//! Text form of the P-IR, as shown by `mesa explain`.
//!
//! ```text
//! Plan open_todos(list: Id<lists>) -> Seq<TodoRow>  // P-IR v2, todo.mesa:43:1
//!   PrefixScan  index=todos.by_list  key=[id($list), bool(false)]
//!   FetchRow    table=todos
//!   Project     TodoRow [id, title, done, priority, due, created]
//!   Take        500
//! ```
//!
//! With `include(title, priority, due)` the scan reads the entry alone:
//!
//! ```text
//!   IndexOnly   index=todos.by_list  key=[id($list), bool(false)]
//!   Entry       [id = rowkey, title = include(0), done = key(1, bool), …]
//! ```

use std::fmt;

use super::*;

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for plan in &self.ops {
            plan.fmt(f)?;
        }
        Ok(())
    }
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Plan::Query(q) => q.fmt(f),
            Plan::Txn(t) => t.fmt(f),
        }
    }
}

fn params(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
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

impl fmt::Display for QueryPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.returns.kind {
            RetKind::Option => "Option",
            RetKind::Seq => "Seq",
        };
        writeln!(
            f,
            "Plan {}({}) -> {kind}<{}>  // P-IR v{VERSION}, {}",
            self.name,
            params(&self.params),
            self.returns.record,
            self.origin
        )?;
        match &self.source {
            Source::Fetch { table, key } => {
                writeln!(f, "  {:<11} table={table}  key={key}", "Fetch")?;
            }
            Source::PrefixScan { table, .. } => {
                writeln!(f, "  {}", self.source)?;
                writeln!(f, "  {:<11} table={table}", "FetchRow")?;
            }
            Source::IndexOnlyScan { columns, .. } => {
                writeln!(f, "  {}", self.source)?;
                let columns: Vec<String> = columns.iter().map(ToString::to_string).collect();
                writeln!(f, "  {:<11} [{}]", "Entry", columns.join(", "))?;
            }
        }
        if let Some(cond) = &self.filter {
            writeln!(f, "  {:<11} {cond}", "Filter")?;
        }
        let fields: Vec<String> = self
            .fields
            .iter()
            .map(|fe| match &fe.value {
                Expr::Col(c) if *c == fe.field => fe.field.clone(),
                v => format!("{} = {v}", fe.field),
            })
            .collect();
        writeln!(
            f,
            "  {:<11} {} [{}]",
            "Project",
            self.record,
            fields.join(", ")
        )?;
        match self.take {
            Take::One => writeln!(f, "  {:<11} 1", "One"),
            Take::Limit(n) => writeln!(f, "  {:<11} {n}", "Take"),
        }
    }
}

/// Single-line form of a source, used for scans and in `exists`.
impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Fetch { table, key } => write!(f, "Fetch table={table} key={key}"),
            Source::PrefixScan {
                table,
                index,
                unique,
                key,
            }
            | Source::IndexOnlyScan {
                table,
                index,
                unique,
                key,
                ..
            } => {
                let parts: Vec<String> = key.iter().map(ToString::to_string).collect();
                let unique = if *unique { "  unique" } else { "" };
                let name = match self {
                    Source::IndexOnlyScan { .. } => "IndexOnly",
                    _ => "PrefixScan",
                };
                write!(
                    f,
                    "{name:<11} index={table}.{index}{unique}  key=[{}]",
                    parts.join(", ")
                )
            }
        }
    }
}

impl fmt::Display for EntryColumn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.at {
            EntryAt::RowKey => write!(f, "{} = rowkey", self.field),
            EntryAt::Key { n, enc } => write!(f, "{} = key({n}, {})", self.field, enc_name(enc)),
            EntryAt::Include { n } => write!(f, "{} = include({n})", self.field),
        }
    }
}

fn enc_name(enc: &KeyEnc) -> &'static str {
    match enc {
        KeyEnc::Bool => "bool",
        KeyEnc::I64 => "i64",
        KeyEnc::U64 => "u64",
        KeyEnc::Timestamp => "timestamp",
        KeyEnc::Str => "str",
        KeyEnc::Enum(_) => "enum",
        KeyEnc::Id(_) => "id",
    }
}

impl fmt::Display for KeyPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", enc_name(&self.enc), self.value)
    }
}

impl fmt::Display for Cond {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cond::Cmp { op, lhs, rhs } => write!(f, "{lhs} {} {rhs}", op.symbol()),
            Cond::And(a, b) => write!(f, "{} and {}", operand(a, "and"), operand(b, "and")),
            Cond::Or(a, b) => write!(f, "{} or {}", operand(a, "or"), operand(b, "or")),
            Cond::Not(inner) => write!(f, "not {}", operand(inner, "not")),
            Cond::Exists(source) => {
                let text = source.to_string();
                write!(
                    f,
                    "exists({})",
                    text.split_whitespace().collect::<Vec<_>>().join(" ")
                )
            }
        }
    }
}

fn operand(c: &Cond, parent: &str) -> String {
    match c {
        Cond::And(..) if parent != "and" => format!("({c})"),
        Cond::Or(..) if parent != "or" => format!("({c})"),
        Cond::Not(..) if parent == "not" => format!("({c})"),
        _ => c.to_string(),
    }
}

impl fmt::Display for TxnPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ret = match &self.returns {
            Some(ty) => format!(" -> {ty}"),
            None => String::new(),
        };
        writeln!(
            f,
            "Plan {}({}){ret}  // P-IR v{VERSION}, {}",
            self.name,
            params(&self.params),
            self.origin
        )?;
        for step in &self.steps {
            step.fmt(f)?;
        }
        if let Some(e) = &self.ret {
            writeln!(f, "  {:<11} {e}", "Return")?;
        }
        Ok(())
    }
}

fn bind(b: &Option<String>) -> String {
    match b {
        Some(name) => format!("  as {name}"),
        None => String::new(),
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Read {
                bind: b,
                table,
                key,
                else_abort,
            } => writeln!(
                f,
                "  {:<11} table={table}  key={key}{}  else Abort({else_abort})",
                "Fetch",
                bind(b)
            ),
            Step::AbortIf { cond, abort } => {
                writeln!(f, "  {:<11} {cond}  Abort({abort})", "If")
            }
            Step::Insert {
                bind: b,
                table,
                values,
                checks,
            } => {
                writeln!(f, "  {:<11} table={table}{}", "Insert", bind(b))?;
                writeln!(f, "    {:<11} table={table}", "NextId")?;
                writeln!(f, "    {:<11} {{{}}}", "Row", assigns(values))?;
                checks.iter().try_for_each(|c| c.fmt(f))?;
                writeln!(f, "    {:<11} table={table}  all indexes", "PutRow")
            }
            Step::Update {
                table,
                key,
                set,
                checks,
                reindex,
                rewrite,
            } => {
                writeln!(f, "  {:<11} table={table}  key={key}", "Update")?;
                writeln!(f, "    {:<11} {{{}}}", "Set", assigns(set))?;
                checks.iter().try_for_each(|c| c.fmt(f))?;
                let rewrite = if rewrite.is_empty() {
                    String::new()
                } else {
                    format!("  rewrite=[{}]", rewrite.join(", "))
                };
                writeln!(
                    f,
                    "    {:<11} table={table}  reindex=[{}]{rewrite}",
                    "PutRow",
                    reindex.join(", ")
                )
            }
            Step::Delete { table, key, checks } => {
                writeln!(f, "  {:<11} table={table}  key={key}", "Delete")?;
                checks.iter().try_for_each(|c| c.fmt(f))?;
                writeln!(f, "    {:<11} table={table}  all indexes", "DeleteRow")
            }
        }
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Check::RefExists { field, target } => writeln!(
                f,
                "    {:<11} {field} -> {target}  else Abort(ReferenceMissing)",
                "CheckRef"
            ),
            Check::UniqueFree { index } => writeln!(
                f,
                "    {:<11} index={index}  else Abort(Conflict)",
                "CheckUnique"
            ),
            Check::NoRefs {
                table,
                field,
                index,
            } => writeln!(
                f,
                "    {:<11} {table}.{field} via index={table}.{index}  else Abort(ReferenceInUse)",
                "CheckNoRefs"
            ),
        }
    }
}
