//! Name resolution, type checking and diagnostics for Mesa.
//!
//! Implements the rules of section 3.5 of the MVP concept. The diagnostic
//! codes are listed in `spec/diagnostics.md`. A checked program is lowered
//! to L-IR with [`lower`].

mod lower;
mod ops;
mod protocol;
mod schema;
pub mod types;

use mesa_syntax::Diagnostic;
use mesa_syntax::ast::{self, Item};

pub use lower::{Source, lower};
pub use types::*;

/// A program that passed all checks.
#[derive(Clone, Debug)]
pub struct Program {
    pub schema: Schema,
    pub files: Vec<ast::File>,
}

impl Program {
    pub fn queries(&self) -> impl Iterator<Item = &ast::QueryDecl> {
        self.items().filter_map(|i| match i {
            Item::Query(q) => Some(q.as_ref()),
            _ => None,
        })
    }

    pub fn txns(&self) -> impl Iterator<Item = &ast::TxnDecl> {
        self.items().filter_map(|i| match i {
            Item::Txn(t) => Some(t.as_ref()),
            _ => None,
        })
    }

    fn items(&self) -> impl Iterator<Item = &Item> {
        self.files.iter().flat_map(|f| &f.items)
    }
}

/// Checks parsed source files. Returns all diagnostics found, in source
/// order, if any rule is violated.
pub fn check(files: Vec<ast::File>) -> Result<Program, Vec<Diagnostic>> {
    let mut diags = Vec::new();
    let names = schema::Names::collect(&files, &mut diags);
    let schema = schema::build(&files, &names, &mut diags);

    let mut ops = ops::OpChecker {
        schema: &schema,
        names: &names,
        diags: &mut diags,
    };
    for item in files.iter().flat_map(|f| &f.items) {
        match item {
            Item::Query(q) => ops.query(q),
            Item::Txn(t) => ops.txn(t),
            _ => {}
        }
    }

    if diags.is_empty() {
        let program = Program { schema, files };
        // Method IDs and abort codes are hashes of the lowered signatures
        // and names; they can only be computed for a correct program.
        let module = lower::lower_without_sources(&program);
        protocol::check(&program, &module, &mut diags);
        if diags.is_empty() {
            return Ok(program);
        }
        diags.sort_by_key(|d| (d.primary.span.file, d.primary.span.start));
        Err(diags)
    } else {
        diags.sort_by_key(|d| (d.primary.span.file, d.primary.span.start));
        Err(diags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesa_syntax::Code;
    use mesa_syntax::diag::codes;

    const TODO: &str = include_str!("../../../examples/todo/todo.mesa");

    fn run(src: &str) -> Result<Program, Vec<Diagnostic>> {
        check(vec![mesa_syntax::parse(0, src).expect("parses")])
    }

    fn codes_of(src: &str) -> Vec<Code> {
        run(src)
            .expect_err("expected diagnostics")
            .iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn todo_example_is_clean() {
        let p = run(TODO).unwrap_or_else(|d| panic!("{d:#?}"));
        assert_eq!(p.schema.tables.len(), 2);
        assert_eq!(p.queries().count(), 5);
        assert_eq!(p.txns().count(), 6);
        let todos = p.schema.table("todos").unwrap();
        assert_eq!(todos.fields[todos.key].ty, Ty::Id("todos".into()));
        assert_eq!(todos.fields[1].reference.as_deref(), Some("lists"));
    }

    const BASE: &str = "
        enum P { low, high }
        table a { id: u64 key  name: str[..10]  index by_name(name) unique }
        table b { id: u64 key  a_id: Id<a> ref a.id  p: P  n: i64  d: timestamp?
                  index by_a(a_id, p) }
        record R { id: Id<b>  p: P }
    ";

    fn with(extra: &str) -> Vec<Code> {
        codes_of(&format!("{BASE}\n{extra}"))
    }

    #[test]
    fn base_is_clean() {
        run(BASE).unwrap_or_else(|d| panic!("{d:#?}"));
    }

    #[test]
    fn enum_with_255_variants_is_allowed() {
        let variants = |n: usize| {
            (0..n)
                .map(|i| format!("v{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        run(&format!("enum E {{ {} }}", variants(255))).unwrap_or_else(|d| panic!("{d:#?}"));
        assert_eq!(
            codes_of(&format!("enum E {{ {} }}", variants(256))),
            vec![codes::ENUM_TOO_LARGE]
        );
    }

    /// 511 bytes is the limit; a non-unique index adds the 8-byte row key.
    #[test]
    fn index_key_length_limit() {
        let table = |ty: &str, unique: bool| {
            let u = if unique { "unique" } else { "" };
            format!("table t {{ id: u64 key  s: {ty}  index by_s(s) {u} }}")
        };
        run(&table("str[..254]", true)).unwrap_or_else(|d| panic!("{d:#?}"));
        run(&table("str[..250]", false)).unwrap_or_else(|d| panic!("{d:#?}"));
        assert_eq!(
            codes_of(&table("str[..255]", true)),
            vec![codes::INDEX_KEY_TOO_LONG]
        );
        assert_eq!(
            codes_of(&table("str[..251]", false)),
            vec![codes::INDEX_KEY_TOO_LONG]
        );
        // A huge bound must not overflow the computation.
        assert_eq!(
            codes_of(&table("str[..18446744073709551615]", true)),
            vec![codes::INDEX_KEY_TOO_LONG]
        );
    }

    #[test]
    fn ids_are_distinct() {
        assert_eq!(
            with("query q(x: Id<a>) -> Option<R> { b.get(x) |> map { id, p } }"),
            vec![codes::ID_MISMATCH]
        );
        assert_eq!(
            with("query q(x: u64) -> Option<R> { b.get(x) |> map { id, p } }"),
            vec![codes::ID_MISMATCH]
        );
    }

    #[test]
    fn enum_literal_and_ranges() {
        assert_eq!(
            with(
                "query q(x: Id<a>) -> Seq<R> { b.by_a(a_id = x, p = \"mid\") |> map { id, p } |> limit 5 }"
            ),
            vec![codes::UNKNOWN_VARIANT]
        );
        assert_eq!(
            with(
                "query q(x: Id<a>) -> Seq<R> { b.by_a(a_id = x) |> filter n > -9223372036854775809 |> map { id, p } |> limit 5 }"
            ),
            vec![codes::LITERAL_OUT_OF_RANGE]
        );
    }

    #[test]
    fn row_fields_in_txn() {
        let src = format!(
            "{BASE}\ntxn t(x: Id<b>) {{ let r = b.get(x) else abort Missing  if r.n > 3 {{ abort Big }}  b.delete(r.id) }}"
        );
        run(&src).unwrap_or_else(|d| panic!("{d:#?}"));
    }

    #[test]
    fn update_and_delete_need_a_read_row() {
        let ok = [
            "txn t(x: Id<b>) { let _ = b.get(x) else abort M  b.update(x) { n: 1 }  b.delete(x) }",
            "txn t(x: Id<b>) { let r = b.get(x) else abort M  b.delete(r.id) }",
            "txn t(x: Id<a>, p: P) { let y = b.insert { id: auto, a_id: x, p, n: 1, d: 5 }  b.update(y) { n: 2 } }",
        ];
        for src in ok {
            run(&format!("{BASE}\n{src}")).unwrap_or_else(|d| panic!("{src}: {d:#?}"));
        }
        assert_eq!(
            with("txn t(x: Id<b>) { b.update(x) { n: 1 } }"),
            vec![codes::ROW_NOT_READ]
        );
        assert_eq!(
            with("txn t(x: Id<b>, y: Id<b>) { let _ = b.get(y) else abort M  b.delete(x) }"),
            vec![codes::ROW_NOT_READ]
        );
        assert_eq!(
            with(
                "txn t(x: Id<b>, y: Id<b>) { let _ = b.get(x) else abort M  let _ = b.get(y) else abort M  b.delete(y)  b.update(x) { n: 1 } }"
            ),
            vec![codes::ROW_NOT_READ]
        );
        assert_eq!(
            with("txn t(x: Id<a>) { let _ = a.get(x) else abort M  b.delete(x) }"),
            vec![codes::ROW_NOT_READ, codes::ID_MISMATCH]
        );
    }

    #[test]
    fn txn_rules() {
        assert_eq!(
            with("txn t(x: Id<b>) { let r = b.get(x) else abort M  if r.d == 1 { abort Late } }"),
            vec![codes::OPTIONAL_IN_CONDITION]
        );
        assert_eq!(
            with("txn t(x: Id<b>) { let r = b.get(x) else abort M  if r == 1 { abort X } }"),
            vec![codes::TYPE_MISMATCH]
        );
        assert_eq!(
            with("txn t(x: Id<b>) { let _ = b.get(x) else abort M  b.update(x) { n: 1, n: 2 } }"),
            vec![codes::DUPLICATE_NAME]
        );
        assert_eq!(
            with("txn t(x: Id<b>) { if x == x { abort Conflict } }"),
            vec![codes::DUPLICATE_NAME]
        );
        assert_eq!(
            with("txn t(x: Id<b>) -> Id<b> { let _ = b.get(x) else abort M  b.delete(x) }"),
            vec![codes::RETURN_MISMATCH]
        );
        assert_eq!(
            with(
                "query q(x: Id<a>) -> Seq<R> { b.by_a(a_id = x) |> filter n > 1 and now() == n |> map { id, p } |> limit 5 }"
            ),
            vec![codes::FILTER_FORM]
        );
    }
}
