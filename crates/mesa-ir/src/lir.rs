//! L-IR version 1: the logical intermediate representation.
//!
//! All references (tables, fields, indexes, enums, records, parameters,
//! variables) are by name. The node enums are deliberately not
//! `#[non_exhaustive]`: a new node must break every consumer at compile time
//! and comes with a new [`VERSION`] (ADR 0010).

mod json;
mod text;

use std::fmt;

use serde::{Deserialize, Serialize};

pub use json::LoadError;

/// The L-IR format version. Readers accept exactly this version.
pub const VERSION: u32 = 2;

/// A whole project lowered to L-IR.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub lir_version: u32,
    /// Project name from `mesa.toml`.
    pub project: String,
    /// Source files as listed in `mesa.toml`.
    pub sources: Vec<String>,
    pub schema: Schema,
    /// Queries and transactions in source order.
    pub ops: Vec<Op>,
}

impl Module {
    pub fn op(&self, name: &str) -> Option<&Op> {
        self.ops.iter().find(|o| o.name() == name)
    }
}

/// The canonical signature of an operation, the input of its method ID
/// (`spec/protocol.md`, section 3.1):
///
/// ```text
/// txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>
/// query get_todo(Id<todos>)->Option<TodoRow{id:Id<todos>,title:str[..200],…}>
/// ```
///
/// Parameter types in order without names; a record is written out with
/// its field names and types in order, because the wire encoding is by
/// position. An enum stands by its name only, so a variant appended at the
/// end does not change the ID; abort names are not part of it either
/// (ADR 0014). A transaction without return type returns `()`.
pub fn signature(schema: &Schema, op: &Op) -> String {
    let params = |ps: &[Param]| {
        ps.iter()
            .map(|p| p.ty.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    match op {
        Op::Query(q) => {
            let kind = match q.returns.kind {
                RetKind::Option => "Option",
                RetKind::Seq => "Seq",
            };
            let record = schema
                .record(&q.returns.record)
                .unwrap_or_else(|| panic!("unbekannter Record `{}`", q.returns.record));
            let fields = record
                .fields
                .iter()
                .map(|f| format!("{}:{}", f.name, f.ty))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "query {}({})->{kind}<{}{{{fields}}}>",
                q.name,
                params(&q.params),
                record.name
            )
        }
        Op::Txn(t) => {
            let ret = t
                .returns
                .as_ref()
                .map_or_else(|| "()".to_string(), ToString::to_string);
            format!("txn {}({})->{ret}", t.name, params(&t.params))
        }
    }
}

// ----- schema ----------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub enums: Vec<Enum>,
    pub tables: Vec<Table>,
    pub records: Vec<Record>,
}

impl Schema {
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.name == name)
    }

    pub fn enum_def(&self, name: &str) -> Option<&Enum> {
        self.enums.iter().find(|e| e.name == name)
    }

    pub fn record(&self, name: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enum {
    pub name: String,
    /// Variants in declaration order; the position is the variant number.
    pub variants: Vec<String>,
}

impl Enum {
    pub fn variant(&self, name: &str) -> Option<usize> {
        self.variants.iter().position(|v| v == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    /// Name of the key field. Its type is `Id<name>`; values come from `auto`.
    pub key: String,
    pub fields: Vec<Field>,
    pub indexes: Vec<Index>,
}

impl Table {
    /// Position of a field in [`Table::fields`].
    pub fn field_pos(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }

    pub fn key_pos(&self) -> usize {
        self.field_pos(&self.key)
            .expect("the key field is one of the fields")
    }

    pub fn index(&self, name: &str) -> Option<&Index> {
        self.indexes.iter().find(|i| i.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub ty: Type,
    /// Target table of a `ref` (always its key).
    pub reference: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub name: String,
    pub fields: Vec<String>,
    pub unique: bool,
    /// The fields stored in each entry with `include(...)`, in declaration
    /// order; empty without (L-IR v2, ADR 0020).
    pub include: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub name: String,
    pub fields: Vec<RecordField>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordField {
    pub name: String,
    pub ty: Type,
}

/// A value type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Type {
    Bool,
    I64,
    U64,
    /// Microseconds since 1970, UTC.
    Timestamp,
    /// `str[..N]`, N in bytes.
    Str(u64),
    Enum(String),
    /// The key of the named table.
    Id(String),
    Opt(Box<Type>),
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Bool => write!(f, "bool"),
            Type::I64 => write!(f, "i64"),
            Type::U64 => write!(f, "u64"),
            Type::Timestamp => write!(f, "timestamp"),
            Type::Str(n) => write!(f, "str[..{n}]"),
            Type::Enum(name) => write!(f, "{name}"),
            Type::Id(table) => write!(f, "Id<{table}>"),
            Type::Opt(inner) => write!(f, "{inner}?"),
        }
    }
}

/// A value: a constant in the L-IR, an argument or a result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    I64(i64),
    U64(u64),
    Timestamp(i64),
    Str(String),
    Enum {
        name: String,
        variant: String,
    },
    Id(u64),
    /// An absent optional value.
    None,
    /// A present optional value.
    Some(Box<Value>),
}

// ----- operations --------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    Query(Query),
    Txn(Txn),
}

impl Op {
    pub fn name(&self) -> &str {
        match self {
            Op::Query(q) => &q.name,
            Op::Txn(t) => &t.name,
        }
    }

    pub fn origin(&self) -> &Origin {
        match self {
            Op::Query(q) => &q.origin,
            Op::Txn(t) => &t.origin,
        }
    }
}

/// Where an operation is declared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// File name as listed in `mesa.toml`.
    pub file: String,
    /// 1-based line.
    pub line: u32,
    /// 1-based column in characters.
    pub column: u32,
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    pub ty: Type,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub name: String,
    pub origin: Origin,
    pub params: Vec<Param>,
    pub returns: QueryReturns,
    pub body: Rel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryReturns {
    pub kind: RetKind,
    pub record: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetKind {
    /// `Option<R>`: at most one row.
    Option,
    /// `Seq<R>`: rows in index order, cut at `Limit`.
    Seq,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Txn {
    pub name: String,
    pub origin: Origin,
    pub params: Vec<Param>,
    pub returns: Option<Type>,
    /// Abort names in order of first appearance. The built-in errors
    /// `Conflict`, `ReferenceMissing` and `ReferenceInUse` are implied.
    pub aborts: Vec<String>,
    pub body: Vec<Stmt>,
    /// The returned value; `None` returns `()`.
    pub ret: Option<Expr>,
}

// ----- nodes -------------------------------------------------------------------

/// A row source. Every row source is ordered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rel {
    /// The row with the given key, if any.
    Get {
        table: String,
        key: Expr,
    },
    /// All rows whose leading index fields equal `prefix`, in index order.
    IndexScan {
        table: String,
        index: String,
        prefix: Vec<FieldExpr>,
    },
    Filter {
        input: Box<Rel>,
        cond: Pred,
    },
    /// Builds one record per row, fields in record order.
    Project {
        input: Box<Rel>,
        record: String,
        fields: Vec<FieldExpr>,
    },
    /// The first `n` rows; more rows mark the result as truncated.
    Limit {
        input: Box<Rel>,
        n: u64,
    },
    /// A protected row filter from an access policy. Defined but never
    /// produced in the MVP; no rewrite may move, merge or drop it.
    Guard {
        input: Box<Rel>,
        policy: String,
        cond: Pred,
    },
}

/// `field = value`, in index prefixes, projections, inserts and updates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldExpr {
    pub field: String,
    pub value: Expr,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pred {
    Cmp {
        op: CmpOp,
        lhs: Expr,
        rhs: Expr,
    },
    And(Box<Pred>, Box<Pred>),
    Or(Box<Pred>, Box<Pred>),
    Not(Box<Pred>),
    /// True if the row source yields at least one row.
    Exists(Box<Rel>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expr {
    /// A parameter of the operation.
    Param(String),
    /// A variable bound by `insert` (the new key).
    Var(String),
    /// A field of a row bound by a `Read`.
    VarField {
        var: String,
        field: String,
    },
    /// A field of the current row (in `Filter`, `Project`, `Guard`).
    Col(String),
    Const(Value),
    /// The time of the transaction.
    Now,
    /// Wraps a value into a present optional value.
    Some(Box<Expr>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stmt {
    /// Reads one row; aborts with `else_abort` if there is none.
    Read {
        bind: Option<String>,
        access: Rel,
        else_abort: String,
    },
    /// Aborts with `abort` if `cond` holds.
    AbortIf {
        cond: Pred,
        abort: String,
    },
    /// Inserts a row with a fresh key (`auto`). `values` lists every other
    /// field in table order.
    Insert {
        bind: Option<String>,
        table: String,
        values: Vec<FieldExpr>,
    },
    /// Changes fields of an existing row, in table order.
    Update {
        table: String,
        key: Expr,
        set: Vec<FieldExpr>,
    },
    Delete {
        table: String,
        key: Expr,
    },
}

#[cfg(test)]
mod tests;
