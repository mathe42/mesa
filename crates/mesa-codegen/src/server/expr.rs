//! Expressions, conditions and access paths of the P-IR as Rust.
//!
//! Every expression is written in one of two forms: *owned* (a value to
//! store or return: strings are cloned) and *compare* (an operand of a
//! comparison or key part: strings as `&str`). The order of values in
//! Mesa (`spec/semantics.md`) is the order of these Rust values: numbers
//! by value, `false < true`, enums by declaration order (derived `Ord`),
//! strings bytewise, keys as `u64`.

use std::cell::Cell;
use std::collections::HashMap;

use mesa_ir::lir::{CmpOp, Expr, Param, Schema, Table, Type, Value};
use mesa_ir::pir::{Cond, KeyEnc, KeyPart, Source};
use proc_macro2::{Ident, Literal, TokenStream};
use quote::quote;

use super::{index_field, key_push};
use crate::CodegenError;
use crate::names::{camel, ident, snake};

/// What a name bound in a transaction stands for.
#[derive(Clone, Debug)]
pub enum Bound {
    /// A row read by `Read`: `r_<name>`, its key `k_<name>`.
    Row { table: String },
    /// The key of a row inserted by `Insert`: `k_<name>`.
    Id { table: String },
}

/// The current row of a query pipeline: `row` (`&Row` in a filter, the
/// owned row in a projection) and its key `id`. Records whether the key
/// was used, so an unused closure parameter can be named `_id`.
pub struct CurrentRow<'a> {
    pub table: &'a Table,
    pub used_id: Cell<bool>,
    pub used_row: Cell<bool>,
}

impl<'a> CurrentRow<'a> {
    pub fn new(table: &'a Table) -> Self {
        CurrentRow {
            table,
            used_id: Cell::new(false),
            used_row: Cell::new(false),
        }
    }
}

pub struct Scope<'a> {
    pub schema: &'a Schema,
    pub params: &'a [Param],
    pub row: Option<CurrentRow<'a>>,
    pub vars: HashMap<String, Bound>,
    /// The read transaction: `txn` in a query, `w.reader()` in a txn.
    pub reader: TokenStream,
    /// Whether `exists` may be written (it needs `?`).
    pub may_fail: bool,
}

pub fn row_var(name: &str) -> Ident {
    ident(&format!("r_{name}"))
}

pub fn key_var(name: &str) -> Ident {
    ident(&format!("k_{name}"))
}

fn is_copy(ty: &Type) -> bool {
    match ty {
        Type::Str(_) => false,
        Type::Opt(inner) => is_copy(inner),
        _ => true,
    }
}

fn err<T>(message: impl Into<String>) -> Result<T, CodegenError> {
    Err(CodegenError(message.into()))
}

impl Scope<'_> {
    fn table(&self, name: &str) -> Result<&Table, CodegenError> {
        self.schema
            .table(name)
            .ok_or_else(|| CodegenError(format!("unbekannte Tabelle `{name}`")))
    }

    fn field_type(&self, table: &Table, field: &str) -> Result<Type, CodegenError> {
        table
            .fields
            .iter()
            .find(|f| f.name == field)
            .map(|f| f.ty.clone())
            .ok_or_else(|| CodegenError(format!("`{}` hat kein Feld `{field}`", table.name)))
    }

    /// The type of an expression.
    pub fn ty(&self, e: &Expr) -> Result<Type, CodegenError> {
        match e {
            Expr::Param(p) => self
                .params
                .iter()
                .find(|x| x.name == *p)
                .map(|x| x.ty.clone())
                .ok_or_else(|| CodegenError(format!("unbekannter Parameter `{p}`"))),
            Expr::Var(v) => match self.vars.get(v) {
                Some(Bound::Id { table }) => Ok(Type::Id(table.clone())),
                _ => err(format!("`{v}` ist keine neue ID")),
            },
            Expr::VarField { var, field } => match self.vars.get(var) {
                Some(Bound::Row { table }) => {
                    let t = self.table(table)?;
                    self.field_type(t, field)
                }
                _ => err(format!("`{var}` ist keine gelesene Zeile")),
            },
            Expr::Col(c) => match &self.row {
                Some(r) => self.field_type(r.table, c),
                None => err(format!("Spalte `{c}` ohne aktuelle Zeile")),
            },
            Expr::Const(v) => self.value_type(v),
            Expr::Now => Ok(Type::Timestamp),
            Expr::Some(inner) => Ok(Type::Opt(Box::new(self.ty(inner)?))),
        }
    }

    fn value_type(&self, v: &Value) -> Result<Type, CodegenError> {
        Ok(match v {
            Value::Bool(_) => Type::Bool,
            Value::I64(_) => Type::I64,
            Value::U64(_) => Type::U64,
            Value::Timestamp(_) => Type::Timestamp,
            Value::Str(s) => Type::Str(s.len() as u64),
            Value::Enum { name, .. } => Type::Enum(name.clone()),
            // Only the type's copy-ness matters for constants.
            Value::Id(_) => Type::U64,
            Value::None => Type::Opt(Box::new(Type::Bool)),
            Value::Some(inner) => Type::Opt(Box::new(self.value_type(inner)?)),
        })
    }

    /// The place an expression names, if it names one.
    fn place(&self, e: &Expr) -> Result<Option<TokenStream>, CodegenError> {
        Ok(Some(match e {
            Expr::Param(p) => {
                let p = snake(p);
                quote!(a.#p)
            }
            Expr::Var(v) => {
                let k = key_var(v);
                quote!(#k)
            }
            Expr::VarField { var, field } => {
                let Some(Bound::Row { table }) = self.vars.get(var) else {
                    return err(format!("`{var}` ist keine gelesene Zeile"));
                };
                if self.table(table)?.key == *field {
                    let k = key_var(var);
                    quote!(#k)
                } else {
                    let r = row_var(var);
                    let f = snake(field);
                    quote!(#r.#f)
                }
            }
            Expr::Col(c) => {
                let Some(r) = &self.row else {
                    return err(format!("Spalte `{c}` ohne aktuelle Zeile"));
                };
                if r.table.key == *c {
                    r.used_id.set(true);
                    quote!(id)
                } else {
                    r.used_row.set(true);
                    let f = snake(c);
                    quote!(row.#f)
                }
            }
            _ => return Ok(None),
        }))
    }

    /// A column of the owned current row as a value, moved out of the row
    /// instead of cloned: only for a column that a projection takes once
    /// (ADR 0017). Anything else as [`Scope::owned`].
    pub fn moved(&self, e: &Expr) -> Result<TokenStream, CodegenError> {
        if let Expr::Col(_) = e
            && let Some(place) = self.place(e)?
        {
            return Ok(place);
        }
        self.owned(e)
    }

    /// The expression as a value to store or return.
    pub fn owned(&self, e: &Expr) -> Result<TokenStream, CodegenError> {
        if let Some(place) = self.place(e)? {
            return Ok(if is_copy(&self.ty(e)?) {
                place
            } else {
                quote!(#place.clone())
            });
        }
        Ok(match e {
            Expr::Const(v) => value(v, true),
            Expr::Now => quote!(w.now()),
            Expr::Some(inner) => {
                let inner = self.owned(inner)?;
                quote!(Some(#inner))
            }
            _ => unreachable!("places are handled above"),
        })
    }

    /// The expression as an operand: strings as `&str`.
    pub fn operand(&self, e: &Expr) -> Result<TokenStream, CodegenError> {
        if let Some(place) = self.place(e)? {
            return Ok(match self.ty(e)? {
                Type::Str(_) => quote!(#place.as_str()),
                _ => place,
            });
        }
        Ok(match e {
            Expr::Const(v) => value(v, false),
            _ => self.owned(e)?,
        })
    }

    /// A condition as a Rust `bool` expression, without outer parentheses.
    pub fn cond(&self, c: &Cond) -> Result<TokenStream, CodegenError> {
        // Operands of `&&`, `||` and `!` that are themselves compound
        // get parentheses; comparisons bind tighter than `&&` and `||`.
        let nested = |c: &Cond| -> Result<TokenStream, CodegenError> {
            let t = self.cond(c)?;
            Ok(match c {
                Cond::And(..) | Cond::Or(..) => quote!((#t)),
                _ => t,
            })
        };
        Ok(match c {
            Cond::Cmp { op, lhs, rhs } => {
                let l = self.operand(lhs)?;
                let r = self.operand(rhs)?;
                let op = match op {
                    CmpOp::Eq => quote!(==),
                    CmpOp::Ne => quote!(!=),
                    CmpOp::Lt => quote!(<),
                    CmpOp::Le => quote!(<=),
                    CmpOp::Gt => quote!(>),
                    CmpOp::Ge => quote!(>=),
                };
                quote!(#l #op #r)
            }
            Cond::And(a, b) => {
                let (a, b) = (nested(a)?, nested(b)?);
                quote!(#a && #b)
            }
            Cond::Or(a, b) => {
                let (a, b) = (nested(a)?, nested(b)?);
                quote!(#a || #b)
            }
            Cond::Not(a) => {
                let inner = self.cond(a)?;
                match a.as_ref() {
                    Cond::Exists(_) => quote!(!#inner),
                    _ => quote!(!(#inner)),
                }
            }
            Cond::Exists(source) => {
                if !self.may_fail {
                    return err(
                        "`exists` in einem Abfragefilter erzeugt der Generator im MVP nicht",
                    );
                }
                let reader = &self.reader;
                match source {
                    Source::Fetch { table, key } => {
                        let t = snake(table);
                        let k = self.owned(key)?;
                        quote!(key_exists(#reader, &db.#t, #k)?)
                    }
                    // `exists` never reads an entry's value; the lowering
                    // only gives it a `PrefixScan`.
                    Source::PrefixScan {
                        table, index, key, ..
                    }
                    | Source::IndexOnlyScan {
                        table, index, key, ..
                    } => {
                        let ix = index_field(table, index);
                        let k = self.key(key)?;
                        quote!(prefix_exists(#reader, &db.#ix, &#k)?)
                    }
                }
            }
        })
    }

    /// The bytes of an index prefix.
    pub fn key(&self, parts: &[KeyPart]) -> Result<TokenStream, CodegenError> {
        let mut pushes = Vec::new();
        for p in parts {
            let ty = match &p.enc {
                KeyEnc::Bool => Type::Bool,
                KeyEnc::I64 => Type::I64,
                KeyEnc::U64 => Type::U64,
                KeyEnc::Timestamp => Type::Timestamp,
                KeyEnc::Str => Type::Str(0),
                KeyEnc::Enum(e) => Type::Enum(e.clone()),
                KeyEnc::Id(t) => Type::Id(t.clone()),
            };
            pushes.push(key_push(&ty, self.operand(&p.value)?)?);
        }
        Ok(quote!(KeyBuf::new() #(#pushes)*))
    }
}

/// A constant. `owned` writes strings as `String`, else as `&str`.
pub fn value(v: &Value, owned: bool) -> TokenStream {
    match v {
        Value::Bool(b) => quote!(#b),
        Value::I64(n) | Value::Timestamp(n) => i64_lit(*n),
        Value::U64(n) | Value::Id(n) => {
            let l = Literal::u64_suffixed(*n);
            quote!(#l)
        }
        Value::Str(s) => {
            let l = Literal::string(s);
            if owned {
                quote!(String::from(#l))
            } else {
                quote!(#l)
            }
        }
        Value::Enum { name, variant } => {
            let (e, v) = (camel(name), camel(variant));
            quote!(#e::#v)
        }
        Value::None => quote!(None),
        Value::Some(inner) => {
            let inner = value(inner, owned);
            quote!(Some(#inner))
        }
    }
}

fn i64_lit(n: i64) -> TokenStream {
    if n == i64::MIN {
        quote!(i64::MIN)
    } else if n < 0 {
        let l = Literal::i64_suffixed(-n);
        quote!((-#l))
    } else {
        let l = Literal::i64_suffixed(n);
        quote!(#l)
    }
}
