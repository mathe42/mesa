//! Value order, type conformance and state invariants.

use std::cmp::Ordering;
use std::collections::HashMap;

use mesa_ir::lir::{Param, Schema, Type, Value};

use crate::{CallError, State};

/// The order of values, the same as the order of their key encoding:
/// numbers by value, `false < true`, enums by declaration order, strings
/// bytewise, keys by their 64-bit value. Optional values are never
/// compared (M2107, M2303).
pub(crate) fn compare(schema: &Schema, a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::I64(x), Value::I64(y)) | (Value::Timestamp(x), Value::Timestamp(y)) => x.cmp(y),
        (Value::U64(x), Value::U64(y)) | (Value::Id(x), Value::Id(y)) => x.cmp(y),
        (Value::Str(x), Value::Str(y)) => x.as_bytes().cmp(y.as_bytes()),
        (Value::Enum { name, variant: x }, Value::Enum { variant: y, .. }) => {
            let e = schema
                .enum_def(name)
                .unwrap_or_else(|| panic!("unbekanntes Enum `{name}`"));
            let pos = |v: &str| {
                e.variant(v)
                    .unwrap_or_else(|| panic!("`{name}` hat keine Variante `{v}`"))
            };
            pos(x).cmp(&pos(y))
        }
        _ => panic!("nicht vergleichbar: {a:?} und {b:?}"),
    }
}

pub(crate) enum Conform {
    Yes,
    No,
    TooLong { max: u64, len: usize },
}

pub(crate) fn conforms(schema: &Schema, v: &Value, ty: &Type) -> Conform {
    let yes = |b: bool| if b { Conform::Yes } else { Conform::No };
    match (v, ty) {
        (Value::Bool(_), Type::Bool)
        | (Value::I64(_), Type::I64)
        | (Value::U64(_), Type::U64)
        | (Value::Timestamp(_), Type::Timestamp)
        | (Value::Id(_), Type::Id(_))
        | (Value::None, Type::Opt(_)) => Conform::Yes,
        (Value::Str(s), Type::Str(max)) => {
            if s.len() as u64 > *max {
                Conform::TooLong {
                    max: *max,
                    len: s.len(),
                }
            } else {
                Conform::Yes
            }
        }
        (Value::Enum { name, variant }, Type::Enum(e)) => yes(name == e
            && schema
                .enum_def(e)
                .is_some_and(|d| d.variant(variant).is_some())),
        (Value::Some(inner), Type::Opt(t)) => conforms(schema, inner, t),
        _ => Conform::No,
    }
}

/// Checks the arguments of a call against the parameters.
pub(crate) fn bind_args(
    schema: &Schema,
    params: &[Param],
    args: &[Value],
) -> Result<HashMap<String, Value>, CallError> {
    if params.len() != args.len() {
        return Err(CallError::Arity {
            expected: params.len(),
            found: args.len(),
        });
    }
    let mut bound = HashMap::new();
    for (p, v) in params.iter().zip(args) {
        match conforms(schema, v, &p.ty) {
            Conform::Yes => {}
            Conform::No => {
                return Err(CallError::ArgType {
                    param: p.name.clone(),
                    expected: p.ty.clone(),
                });
            }
            Conform::TooLong { max, len } => {
                return Err(CallError::TooLong {
                    param: p.name.clone(),
                    max,
                    len,
                });
            }
        }
        bound.insert(p.name.clone(), v.clone());
    }
    Ok(bound)
}

/// The key a `ref` field points to, if any.
pub(crate) fn referenced(v: &Value) -> Option<u64> {
    match v {
        Value::Id(id) => Some(*id),
        Value::Some(inner) => referenced(inner),
        _ => None,
    }
}

pub(crate) fn check_invariants(schema: &Schema, state: &State) -> Result<(), String> {
    for t in &schema.tables {
        let rows = &state.tables[&t.name];
        let key = t.key_pos();
        for (id, row) in rows {
            if row.len() != t.fields.len() {
                return Err(format!("{}#{id}: falsche Feldzahl", t.name));
            }
            if row[key] != Value::Id(*id) {
                return Err(format!("{}#{id}: Schlüsselfeld passt nicht", t.name));
            }
            for (f, v) in t.fields.iter().zip(row) {
                if !matches!(conforms(schema, v, &f.ty), Conform::Yes) {
                    return Err(format!(
                        "{}#{id}.{}: {v:?} ist kein `{}`",
                        t.name, f.name, f.ty
                    ));
                }
                if let (Some(target), Some(r)) = (&f.reference, referenced(v))
                    && !state.tables[target].contains_key(&r)
                {
                    return Err(format!(
                        "{}#{id}.{}: Verweis auf fehlende Zeile {target}#{r}",
                        t.name, f.name
                    ));
                }
            }
        }
        for index in t.indexes.iter().filter(|i| i.unique) {
            let pos: Vec<usize> = index
                .fields
                .iter()
                .map(|f| t.field_pos(f).expect("index field"))
                .collect();
            let mut seen: Vec<Vec<&Value>> = Vec::new();
            for row in rows.values() {
                let tuple: Vec<&Value> = pos.iter().map(|&p| &row[p]).collect();
                if seen.contains(&tuple) {
                    return Err(format!("{}.{}: Werte doppelt", t.name, index.name));
                }
                seen.push(tuple);
            }
        }
    }
    Ok(())
}
