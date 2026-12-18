use super::*;
use crate::lir::{Enum, Field, Index, Module, Record, RecordField, Table, Type};

fn todo() -> Schema {
    Module::from_json(include_str!("../../../../tests/lir/todo.lir.json"))
        .expect("the golden L-IR loads")
        .schema
}

/// A small schema; `spec/storage.md` shows its canonical form and digest.
fn small() -> Schema {
    Schema {
        enums: vec![Enum {
            name: "Color".into(),
            variants: vec!["red".into(), "green".into()],
        }],
        tables: vec![Table {
            name: "items".into(),
            key: "id".into(),
            fields: vec![
                Field {
                    name: "id".into(),
                    ty: Type::Id("items".into()),
                    reference: None,
                },
                Field {
                    name: "name".into(),
                    ty: Type::Str(20),
                    reference: None,
                },
                Field {
                    name: "color".into(),
                    ty: Type::Opt(Box::new(Type::Enum("Color".into()))),
                    reference: None,
                },
            ],
            indexes: vec![Index {
                name: "by_name".into(),
                fields: vec!["name".into()],
                unique: true,
                include: vec![],
            }],
        }],
        records: vec![],
    }
}

#[test]
fn example_from_the_spec() {
    assert_eq!(
        canonical_schema(&small()),
        r#"{"enums":[{"name":"Color","variants":["red","green"]}],"tables":[{"name":"items","key":"id","fields":[{"name":"id","ty":"Id<items>","ref":null},{"name":"name","ty":"str[..20]","ref":null},{"name":"color","ty":"Color?","ref":null}],"indexes":[{"name":"by_name","fields":["name"],"unique":true}]}]}"#
    );
    assert_eq!(
        hex(&schema_digest(&small())),
        "313934a6efb49fae9d6f42ea4ec1911d189e18d27c25186d752ead11eff30824"
    );
}

/// Cross-checked with an independent Python script over
/// `tests/lir/todo.lir.json`. A change here means every TODO database
/// refuses to open.
///
/// Since O3 `todos.by_list` has `include(title, priority, due)` (ADR 0020).
/// Without it the digest is the one of format version 1, which `--migrate`
/// expects in a database of that version.
#[test]
fn todo_digest_is_pinned() {
    assert_eq!(
        hex(&schema_digest(&todo())),
        "b8852286e0085cb44dcaf1cdbd1a2bb79039cb2ceb663affd3faac2e5c2b26bb"
    );
    let mut format1 = todo();
    for t in &mut format1.tables {
        for i in &mut t.indexes {
            i.include.clear();
        }
    }
    assert_eq!(
        hex(&schema_digest(&format1)),
        "b33f718aa2ef1801e44f608e678cdfb09fb967fc5150a99b14d9eadc8d8b5c82"
    );
}

#[test]
fn sha256_is_sha256() {
    // FIPS 180-2, "abc".
    let d: [u8; 32] = Sha256::digest(b"abc").into();
    assert_eq!(
        hex(&d),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

/// What does not reach storage does not change the digest.
#[test]
fn order_of_declarations_and_records_do_not_matter() {
    let base = schema_digest(&todo());
    let mut s = todo();
    s.tables.reverse();
    s.enums.reverse();
    for t in &mut s.tables {
        t.indexes.reverse();
    }
    s.records.push(Record {
        name: "Extra".into(),
        fields: vec![RecordField {
            name: "x".into(),
            ty: Type::Bool,
        }],
    });
    s.records.reverse();
    assert_eq!(schema_digest(&s), base);
}

/// What reaches storage changes the digest.
#[test]
fn stored_shape_matters() {
    let base = schema_digest(&todo());
    let changed = |f: &dyn Fn(&mut Schema)| {
        let mut s = todo();
        f(&mut s);
        assert_ne!(schema_digest(&s), base);
    };
    let todos =
        |s: &mut Schema| -> usize { s.tables.iter().position(|t| t.name == "todos").unwrap() };
    changed(&|s| {
        let t = todos(s);
        s.tables[t].fields.swap(2, 3);
    });
    changed(&|s| s.enums[0].variants.swap(0, 1));
    changed(&|s| s.enums[0].variants.push("urgent".into()));
    changed(&|s| {
        let t = todos(s);
        s.tables[t].fields[2].ty = Type::Str(201);
    });
    changed(&|s| {
        let t = todos(s);
        s.tables[t].indexes[0].unique = true;
    });
    changed(&|s| {
        let t = todos(s);
        s.tables[t].indexes[0].fields.pop();
    });
    changed(&|s| {
        let t = todos(s);
        s.tables[t].fields[1].reference = None;
    });
    changed(&|s| s.tables[0].name.push('x'));
}

/// `include` (ADR 0020) shapes the index entries: it enters the canonical
/// form after `unique`, and only if it is not empty, so a schema without it
/// keeps its digest from format version 1.
#[test]
fn include_enters_only_when_present() {
    let mut s = small();
    s.tables[0].indexes[0].include = vec!["color".into()];
    assert_eq!(
        canonical_schema(&s),
        r#"{"enums":[{"name":"Color","variants":["red","green"]}],"tables":[{"name":"items","key":"id","fields":[{"name":"id","ty":"Id<items>","ref":null},{"name":"name","ty":"str[..20]","ref":null},{"name":"color","ty":"Color?","ref":null}],"indexes":[{"name":"by_name","fields":["name"],"unique":true,"include":["color"]}]}]}"#
    );
    assert_ne!(schema_digest(&s), schema_digest(&small()));
    s.tables[0].indexes[0].include.clear();
    assert_eq!(schema_digest(&s), schema_digest(&small()));
}
