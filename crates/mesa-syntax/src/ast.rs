//! Abstract syntax tree. Every node carries its source span.

use crate::span::{Ident, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Enum(EnumDecl),
    Table(TableDecl),
    Record(RecordDecl),
    Query(Box<QueryDecl>),
    Txn(Box<TxnDecl>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: Ident,
    pub variants: Vec<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDecl {
    pub name: Ident,
    pub fields: Vec<FieldDecl>,
    pub indexes: Vec<IndexDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDecl {
    pub name: Ident,
    pub ty: TypeExpr,
    pub attr: Option<FieldAttr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldAttr {
    /// `key`
    Key(Span),
    /// `ref <table>.<field>`
    Ref {
        table: Ident,
        field: Ident,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexDecl {
    pub name: Ident,
    pub fields: Vec<Ident>,
    pub unique: bool,
    /// The fields stored in the index entry with `include(...)`, in
    /// declaration order (ADR 0020); empty without `include`.
    pub include: Vec<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordDecl {
    pub name: Ident,
    pub fields: Vec<RecordField>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordField {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeExpr {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeKind {
    /// `bool`, `u64`, an enum or record name, ...
    Named(Ident),
    /// `str[..N]`
    Str { max: u64 },
    /// `Id<T>`, `Seq<R>`, `Option<R>`
    Generic { name: Ident, arg: Box<TypeExpr> },
    /// `T?`
    Optional(Box<TypeExpr>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    pub access: Call,
    pub filter: Option<Cond>,
    pub map: Option<MapStage>,
    pub limit: Option<Limit>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapStage {
    pub fields: Vec<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub value: u64,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxnDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// `<table>.<method>(...)` with the method-specific shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub table: Ident,
    pub kind: CallKind,
    /// Span of the method name (`get`, `insert`, index name, ...).
    pub method_span: Span,
    pub args: Vec<Arg>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallKind {
    Get,
    Index(Ident),
    Insert(Assigns),
    Update(Assigns),
    Delete,
}

impl CallKind {
    /// The method name as written.
    pub fn method_name(&self) -> &str {
        match self {
            CallKind::Get => "get",
            CallKind::Index(name) => &name.name,
            CallKind::Insert(_) => "insert",
            CallKind::Update(_) => "update",
            CallKind::Delete => "delete",
        }
    }
}

/// A call argument, positional (`get(x)`) or named (`by_list(list_id = x)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arg {
    pub name: Option<Ident>,
    pub value: Expr,
    pub span: Span,
}

/// `{ field: value, field, ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigns {
    pub items: Vec<Assign>,
    pub span: Span,
}

/// `field: value`; the shorthand `field` is parsed as `field: field`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assign {
    pub field: Ident,
    pub value: Expr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Not(Box<Cond>, Span),
    Cmp {
        lhs: Expr,
        op: CmpOp,
        rhs: Expr,
        span: Span,
    },
    Exists {
        call: Call,
        span: Span,
    },
}

impl Cond {
    pub fn span(&self) -> Span {
        match self {
            Cond::And(a, b) | Cond::Or(a, b) => a.span().to(b.span()),
            Cond::Not(_, span) | Cond::Cmp { span, .. } | Cond::Exists { span, .. } => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprKind {
    /// A parameter, a `let` variable or (in `filter`) a row field.
    Name(String),
    /// `row.field`
    Field {
        base: Ident,
        field: Ident,
    },
    /// Integer literal, including a leading minus.
    Int(i128),
    Str(String),
    Bool(bool),
    /// `now()`
    Now,
    /// `auto`
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StmtKind {
    /// `let x = <call> [else abort Name]`
    Let {
        name: Ident,
        call: Call,
        else_abort: Option<Abort>,
    },
    /// `if <cond> { abort Name }`
    If { cond: Cond, abort: Abort },
    /// `<call>` as a statement (`update`, `delete`)
    Exec(Call),
    /// `return <expr>`
    Return(Expr),
}

/// `abort [Name]`. The name is optional in the grammar so that the checker
/// can report a missing name with its own code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Abort {
    pub name: Option<Ident>,
    pub span: Span,
}
