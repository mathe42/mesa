use super::*;
use crate::lir::{Module as Lir, Value};

const TODO_LIR: &str = include_str!("../../../../tests/lir/todo.lir.json");

fn todo() -> (Lir, Module) {
    let lir = Lir::from_json(TODO_LIR).expect("golden L-IR loads");
    let pir = lower(&lir).expect("the TODO app lowers");
    (lir, pir)
}

fn query<'a>(m: &'a Module, name: &str) -> &'a QueryPlan {
    match m.plan(name) {
        Some(Plan::Query(q)) => q,
        other => panic!("{name}: {other:?}"),
    }
}

fn txn<'a>(m: &'a Module, name: &str) -> &'a TxnPlan {
    match m.plan(name) {
        Some(Plan::Txn(t)) => t,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn one_plan_per_operation_in_source_order() {
    let (lir, pir) = todo();
    let names: Vec<&str> = pir.ops.iter().map(Plan::name).collect();
    let expected: Vec<&str> = lir.ops.iter().map(lir::Op::name).collect();
    assert_eq!(names, expected);
}

#[test]
fn index_access_becomes_a_typed_prefix_scan() {
    // Without `include`, as before P-IR v2.
    let pir = todo_with_include(&[]);
    let q = query(&pir, "open_todos");
    assert_eq!(
        q.source,
        Source::PrefixScan {
            table: "todos".into(),
            index: "by_list".into(),
            unique: false,
            key: vec![
                KeyPart {
                    field: "list_id".into(),
                    enc: KeyEnc::Id("lists".into()),
                    value: Expr::Param("list".into()),
                },
                KeyPart {
                    field: "done".into(),
                    enc: KeyEnc::Bool,
                    value: Expr::Const(Value::Bool(false)),
                },
            ],
        }
    );
    assert_eq!(q.take, Take::Limit(500));
    assert_eq!(q.filter, None);

    let all = query(&pir, "all_lists");
    assert!(matches!(
        &all.source,
        Source::PrefixScan { unique: true, key, .. } if key.is_empty()
    ));
}

#[test]
fn filter_stays_before_take() {
    let (_, pir) = todo();
    let q = query(&pir, "urgent_todos");
    assert!(matches!(q.filter, Some(Cond::Cmp { op: CmpOp::Eq, .. })));
    assert_eq!(q.take, Take::Limit(100));
}

#[test]
fn get_becomes_fetch_of_one_row() {
    let (_, pir) = todo();
    let q = query(&pir, "get_todo");
    assert_eq!(
        q.source,
        Source::Fetch {
            table: "todos".into(),
            key: Expr::Param("todo".into())
        }
    );
    assert_eq!(q.take, Take::One);
}

#[test]
fn writes_name_their_checks_in_order() {
    let (_, pir) = todo();
    let Step::Insert { checks, .. } = &txn(&pir, "create_list").steps[1] else {
        panic!("insert expected");
    };
    assert_eq!(
        checks,
        &[Check::UniqueFree {
            index: "by_title".into()
        }]
    );

    let Step::Insert { checks, .. } = &txn(&pir, "add_todo").steps[2] else {
        panic!("insert expected");
    };
    assert_eq!(
        checks,
        &[Check::RefExists {
            field: "list_id".into(),
            target: "lists".into()
        }]
    );

    let Step::Update {
        checks, reindex, ..
    } = &txn(&pir, "set_done").steps[1]
    else {
        panic!("update expected");
    };
    assert!(checks.is_empty());
    assert_eq!(reindex, &["by_list".to_string()]);

    let Step::Update {
        checks, reindex, ..
    } = &txn(&pir, "rename_todo").steps[2]
    else {
        panic!("update expected");
    };
    assert!(checks.is_empty());
    assert!(reindex.is_empty(), "title is in no index of todos");

    let Step::Delete { checks, .. } = &txn(&pir, "delete_list").steps[2] else {
        panic!("delete expected");
    };
    assert_eq!(
        checks,
        &[Check::NoRefs {
            table: "todos".into(),
            field: "list_id".into(),
            index: "by_list".into()
        }]
    );

    let Step::Delete { checks, .. } = &txn(&pir, "delete_todo").steps[1] else {
        panic!("delete expected");
    };
    assert!(checks.is_empty(), "nothing refers to todos");
}

#[test]
fn exists_names_its_access_path() {
    let (_, pir) = todo();
    let Step::AbortIf {
        cond: Cond::Exists(Source::PrefixScan { index, key, .. }),
        abort,
    } = &txn(&pir, "delete_list").steps[1]
    else {
        panic!("exists expected");
    };
    assert_eq!(index, "by_list");
    assert_eq!(key.len(), 1);
    assert_eq!(abort, "NotEmpty");
}

#[test]
fn guard_has_no_plan() {
    let (mut lir, _) = todo();
    let lir::Op::Query(q) = &mut lir.ops[0] else {
        panic!("query expected");
    };
    let lir::Rel::Limit { input, .. } = &mut q.body else {
        panic!("limit expected");
    };
    let lir::Rel::Project { input, .. } = input.as_mut() else {
        panic!("project expected");
    };
    let scan = std::mem::replace(
        input.as_mut(),
        lir::Rel::Get {
            table: String::new(),
            key: Expr::Now,
        },
    );
    **input = lir::Rel::Guard {
        input: Box::new(scan),
        policy: "p".into(),
        cond: lir::Pred::Exists(Box::new(lir::Rel::Get {
            table: "lists".into(),
            key: Expr::Param("x".into()),
        })),
    };
    let err = lower(&lir).unwrap_err();
    assert!(err.message.contains("Guard"), "{err}");
}

#[test]
fn text_form() {
    // Without `include`, as before P-IR v2.
    let pir = todo_with_include(&[]);
    assert_eq!(
        query(&pir, "open_todos").to_string(),
        "Plan open_todos(list: Id<lists>) -> Seq<TodoRow>  // P-IR v2, todo.mesa:43:1\n\
         \x20 PrefixScan  index=todos.by_list  key=[id($list), bool(false)]\n\
         \x20 FetchRow    table=todos\n\
         \x20 Project     TodoRow [id, title, done, priority, due, created]\n\
         \x20 Take        500\n"
    );
}

/// The TODO app with `include` on `todos.by_list` (ADR 0020).
fn todo_with_include(include: &[&str]) -> Module {
    let mut lir = Lir::from_json(TODO_LIR).expect("golden L-IR loads");
    let todos = lir
        .schema
        .tables
        .iter_mut()
        .find(|t| t.name == "todos")
        .unwrap();
    todos.indexes[0].include = include.iter().map(|f| f.to_string()).collect();
    lower(&lir).expect("lowers")
}

#[test]
fn covered_queries_read_the_index_only() {
    let pir = todo_with_include(&["title", "priority", "due"]);
    let q = query(&pir, "open_todos");
    let Source::IndexOnlyScan {
        table,
        index,
        unique,
        key,
        columns,
    } = &q.source
    else {
        panic!("{:?}", q.source);
    };
    assert_eq!(
        (table.as_str(), index.as_str(), *unique),
        ("todos", "by_list", false)
    );
    assert_eq!(key.len(), 2);
    let col = |field: &str, at: EntryAt| EntryColumn {
        field: field.into(),
        at,
    };
    assert_eq!(
        columns,
        &vec![
            col("id", EntryAt::RowKey),
            col("title", EntryAt::Include { n: 0 }),
            col(
                "done",
                EntryAt::Key {
                    n: 1,
                    enc: KeyEnc::Bool
                }
            ),
            col("priority", EntryAt::Include { n: 1 }),
            col("due", EntryAt::Include { n: 2 }),
            col(
                "created",
                EntryAt::Key {
                    n: 2,
                    enc: KeyEnc::Timestamp
                }
            ),
        ]
    );
    assert!(matches!(
        query(&pir, "done_todos").source,
        Source::IndexOnlyScan { .. }
    ));
    // A filter keeps the row fetch (E10), and so does a string in the key.
    assert!(matches!(
        query(&pir, "urgent_todos").source,
        Source::PrefixScan { .. }
    ));
    assert!(matches!(
        query(&pir, "all_lists").source,
        Source::PrefixScan { .. }
    ));
    assert!(query(&pir, "open_todos").to_string().contains(
        "  IndexOnly   index=todos.by_list  key=[id($list), bool(false)]\n  Entry       [id = rowkey, title = include(0), done = key(1, bool), priority = include(1), due = include(2), created = key(2, timestamp)]\n  Project"
    ));
}

#[test]
fn partly_covered_queries_fetch_the_row() {
    let pir = todo_with_include(&["title"]);
    assert!(matches!(
        query(&pir, "open_todos").source,
        Source::PrefixScan { .. }
    ));
}

#[test]
fn updates_rewrite_entries_whose_include_changes() {
    let pir = todo_with_include(&["title", "priority", "due"]);
    let update = |name: &str| match &txn(&pir, name).steps[..] {
        [
            ..,
            Step::Update {
                reindex, rewrite, ..
            },
        ] => (reindex.clone(), rewrite.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(update("rename_todo"), (vec![], vec!["by_list".to_string()]));
    // The entry moves; moving writes its value anew.
    assert_eq!(update("set_done"), (vec!["by_list".to_string()], vec![]));
    assert!(
        txn(&pir, "rename_todo")
            .to_string()
            .contains("PutRow      table=todos  reindex=[]  rewrite=[by_list]")
    );
    let plain = todo_with_include(&[]);
    match &txn(&plain, "rename_todo").steps[..] {
        [.., Step::Update { rewrite, .. }] => assert!(rewrite.is_empty()),
        other => panic!("{other:?}"),
    }
}
