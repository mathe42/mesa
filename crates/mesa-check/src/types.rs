//! Resolved types and the checked schema.

use std::fmt;

use mesa_syntax::Span;

/// A value type: what a field, parameter, record field or variable can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    Bool,
    I64,
    U64,
    Timestamp,
    /// `str[..N]`, N in bytes.
    Str(u64),
    Enum(String),
    /// `Id<T>`: the key of table `T`.
    Id(String),
    /// `T?`
    Opt(Box<Ty>),
}

impl Ty {
    pub fn is_optional(&self) -> bool {
        matches!(self, Ty::Opt(_))
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Bool => write!(f, "bool"),
            Ty::I64 => write!(f, "i64"),
            Ty::U64 => write!(f, "u64"),
            Ty::Timestamp => write!(f, "timestamp"),
            Ty::Str(n) => write!(f, "str[..{n}]"),
            Ty::Enum(name) => write!(f, "{name}"),
            Ty::Id(table) => write!(f, "Id<{table}>"),
            Ty::Opt(inner) => write!(f, "{inner}?"),
        }
    }
}

/// How many rows a query returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetKind {
    /// `Option<R>`, from `get`.
    Option,
    /// `Seq<R>`, from an index access.
    Seq,
}

impl RetKind {
    pub fn name(self) -> &'static str {
        match self {
            RetKind::Option => "Option",
            RetKind::Seq => "Seq",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schema {
    pub enums: Vec<EnumDef>,
    pub tables: Vec<TableDef>,
    pub records: Vec<RecordDef>,
}

impl Schema {
    pub fn table(&self, name: &str) -> Option<&TableDef> {
        self.tables.iter().find(|t| t.name == name)
    }

    pub fn enum_def(&self, name: &str) -> Option<&EnumDef> {
        self.enums.iter().find(|e| e.name == name)
    }

    pub fn record(&self, name: &str) -> Option<&RecordDef> {
        self.records.iter().find(|r| r.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDef {
    pub name: String,
    /// Variants in declaration order; the position is the stored number.
    pub variants: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    /// Position of the key field in `fields`.
    pub key: usize,
    pub indexes: Vec<IndexDef>,
    pub span: Span,
}

impl TableDef {
    pub fn field(&self, name: &str) -> Option<(usize, &FieldDef)> {
        self.fields.iter().enumerate().find(|(_, f)| f.name == name)
    }

    pub fn index(&self, name: &str) -> Option<&IndexDef> {
        self.indexes.iter().find(|i| i.name == name)
    }

    pub fn is_key(&self, field: usize) -> bool {
        field == self.key
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDef {
    pub name: String,
    /// The key field has type `Id<table>`.
    pub ty: Ty,
    /// Target table of a `ref` (always its key field).
    pub reference: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexDef {
    pub name: String,
    /// Positions in `TableDef::fields`.
    pub fields: Vec<usize>,
    pub unique: bool,
    /// Positions of the `include(...)` fields, in declaration order.
    pub include: Vec<usize>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordDef {
    pub name: String,
    pub fields: Vec<(String, Ty)>,
    pub span: Span,
}
