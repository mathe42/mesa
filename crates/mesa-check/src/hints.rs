//! Warnings: rules that never stop the build (ADR 0020).
//!
//! **M2501, covering index.** The rule, kept simple on purpose:
//!
//! - the query reads through an index (`T.<index>(...)`) and has no
//!   `filter` (only such queries can be answered from the index, as in
//!   the P-IR);
//! - no record field is a `str` field of the index key (the key encoding
//!   of a string is not read back);
//! - some record field is neither the row key, nor a field of the index
//!   key, nor in its `include`.
//!
//! Then each row is fetched from its table, and `include` with the
//! missing fields would spare that. The suggestion keeps the present
//! `include` fields and appends the missing ones in table order.

use mesa_syntax::Diagnostic;
use mesa_syntax::ast::{CallKind, TypeKind};
use mesa_syntax::diag::codes;

use crate::Program;
use crate::types::Ty;

/// The warnings of a checked program, in source order.
pub(crate) fn warnings(program: &Program) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for q in program.queries() {
        let CallKind::Index(index_name) = &q.access.kind else {
            continue;
        };
        if q.filter.is_some() {
            continue;
        }
        let schema = &program.schema;
        let (Some(table), TypeKind::Generic { arg, .. }) =
            (schema.table(&q.access.table.name), &q.ret.kind)
        else {
            continue;
        };
        let TypeKind::Named(record_name) = &arg.kind else {
            continue;
        };
        let (Some(index), Some(record)) = (
            table.indexes.iter().find(|i| i.name == index_name.name),
            schema.record(&record_name.name),
        ) else {
            continue;
        };
        let positions: Vec<usize> = record
            .fields
            .iter()
            .filter_map(|(name, _)| table.fields.iter().position(|f| f.name == *name))
            .collect();
        let str_in_key = positions
            .iter()
            .any(|p| index.fields.contains(p) && matches!(table.fields[*p].ty, Ty::Str(_)));
        if str_in_key {
            continue;
        }
        let mut missing: Vec<usize> = positions
            .iter()
            .copied()
            .filter(|p| *p != table.key && !index.fields.contains(p) && !index.include.contains(p))
            .collect();
        if missing.is_empty() {
            continue;
        }
        missing.sort_unstable();
        let name = |p: &usize| table.fields[*p].name.clone();
        let suggested: Vec<String> = index.include.iter().chain(&missing).map(name).collect();
        let missing: Vec<String> = missing.iter().map(|p| format!("`{}`", name(p))).collect();
        let key: Vec<String> = index.fields.iter().map(name).collect();
        let unique = if index.unique { " unique" } else { "" };
        out.push(Diagnostic::warning(
            codes::COVERING_INDEX,
            format!(
                "`{}` liest jede Zeile aus `{}`, weil der Index `{}.{}` die Felder {} nicht enthält",
                q.name.name,
                table.name,
                table.name,
                index.name,
                missing.join(", ")
            ),
            q.access.method_span,
            "jede Zeile wird zusätzlich aus der Tabelle geholt",
            format!(
                "mit `index {}({}){unique} include({})` liest die Abfrage nur den Index; das kostet Platz und macht Schreiben etwas teurer",
                index.name,
                key.join(", "),
                suggested.join(", ")
            ),
        ));
    }
    out.sort_by_key(|d| (d.primary.span.file, d.primary.span.start));
    out
}
