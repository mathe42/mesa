//! Hand-written scenarios for the TODO app (MVP concept 4.1), run in the
//! reference interpreter with expected results.

mod common;

use std::slice::from_ref;

use common::*;
use mesa_ir::lir::Value;
use mesa_ref::{Abort, CallError, IdScheme, ScrambledIds};

const TODO: &str = include_str!("../../../examples/todo/todo.mesa");

fn db() -> Db {
    Db::new(compile("todo.mesa", TODO), 1_000)
}

fn prio(v: &str) -> Value {
    variant("Priority", v)
}

/// `add_todo` with normal priority and no due date.
fn add(db: &mut Db, list: &Value, title: &str) -> Value {
    add_with(db, list, title, "normal", Value::None)
}

fn add_with(db: &mut Db, list: &Value, title: &str, priority: &str, due: Value) -> Value {
    db.ok("add_todo", &[list.clone(), s(title), prio(priority), due])
        .expect("returns the new id")
}

fn new_list(db: &mut Db, title: &str) -> Value {
    db.ok("create_list", &[s(title)])
        .expect("returns the new id")
}

#[test]
fn lists_come_in_byte_order_of_their_titles() {
    let mut db = db();
    let apfel = new_list(&mut db, "apfel");
    let zebra = new_list(&mut db, "Zebra");
    let milch = new_list(&mut db, "Milch");
    let (rows, truncated) = db.many("all_lists", &[]);
    assert!(!truncated);
    assert_eq!(strings(&rows, "title"), ["Milch", "Zebra", "apfel"]);
    let ids: Vec<&Value> = rows.iter().map(|r| r.get("id")).collect();
    assert_eq!(ids, [&milch, &zebra, &apfel]);
    assert_eq!(apfel, Value::Id(ScrambledIds.id("lists", 1)));
    assert_eq!(rows[0].name, "ListRow");
    assert_eq!(rows[0].fields.len(), 2);
}

#[test]
fn an_abort_leaves_no_trace() {
    let mut db = db();
    assert_eq!(db.abort("create_list", &[s("")]), user("EmptyTitle"));
    assert_eq!(db.db.len("lists"), 0);
    assert_eq!(db.db.last_time(), None);
    // The counter did not move: the first committed list gets counter 1.
    assert_eq!(
        new_list(&mut db, "A"),
        Value::Id(ScrambledIds.id("lists", 1))
    );
}

#[test]
fn a_duplicate_title_conflicts() {
    let mut db = db();
    new_list(&mut db, "Einkauf");
    assert_eq!(db.abort("create_list", &[s("Einkauf")]), Abort::Conflict);
    assert_eq!(db.db.len("lists"), 1);
    assert_eq!(
        new_list(&mut db, "Arbeit"),
        Value::Id(ScrambledIds.id("lists", 2))
    );
}

#[test]
fn add_todo_needs_the_list() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    assert_eq!(
        db.abort(
            "add_todo",
            &[Value::Id(42), s("Milch"), prio("low"), Value::None]
        ),
        user("ListNotFound")
    );
    assert_eq!(
        db.abort("add_todo", &[list, s(""), prio("low"), Value::None]),
        user("EmptyTitle")
    );
    assert_eq!(db.db.len("todos"), 0);
}

#[test]
fn open_todos_in_creation_order() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    let other = new_list(&mut db, "Arbeit");
    let milch = add(&mut db, &list, "Milch");
    add(&mut db, &other, "Bericht");
    let brot = add_with(
        &mut db,
        &list,
        "Brot",
        "high",
        some(ts(1_798_070_400_000_000)),
    );
    let eier = add(&mut db, &list, "Eier");

    let (rows, truncated) = db.many("open_todos", from_ref(&list));
    assert!(!truncated);
    assert_eq!(strings(&rows, "title"), ["Milch", "Brot", "Eier"]);
    let ids: Vec<&Value> = rows.iter().map(|r| r.get("id")).collect();
    assert_eq!(ids, [&milch, &brot, &eier]);
    // The clock stands still at 1000: every transaction is 1 µs later.
    let created: Vec<&Value> = rows.iter().map(|r| r.get("created")).collect();
    assert_eq!(created, [&ts(1_002), &ts(1_004), &ts(1_005)]);
    assert_eq!(*rows[0].get("due"), Value::None);
    assert_eq!(*rows[1].get("due"), some(ts(1_798_070_400_000_000)));
    assert_eq!(*rows[1].get("priority"), prio("high"));
    assert_eq!(*rows[0].get("done"), Value::Bool(false));
    let fields: Vec<&str> = rows[0].fields.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        fields,
        ["id", "title", "done", "priority", "due", "created"]
    );
}

#[test]
fn set_done_moves_between_open_and_done() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    let milch = add(&mut db, &list, "Milch");
    let brot = add(&mut db, &list, "Brot");
    add(&mut db, &list, "Eier");

    assert_eq!(db.ok("set_done", &[brot.clone(), Value::Bool(true)]), None);
    assert_eq!(db.ok("set_done", &[milch.clone(), Value::Bool(true)]), None);
    let (open, _) = db.many("open_todos", from_ref(&list));
    assert_eq!(strings(&open, "title"), ["Eier"]);
    // Done todos are ordered by creation, not by the time they were done.
    let (done, _) = db.many("done_todos", from_ref(&list));
    assert_eq!(strings(&done, "title"), ["Milch", "Brot"]);
    assert_eq!(*done[0].get("done"), Value::Bool(true));

    db.ok("set_done", &[milch, Value::Bool(false)]);
    let (open, _) = db.many("open_todos", from_ref(&list));
    assert_eq!(strings(&open, "title"), ["Milch", "Eier"]);
    assert_eq!(
        db.abort("set_done", &[Value::Id(7), Value::Bool(true)]),
        user("NotFound")
    );
}

#[test]
fn urgent_todos_are_open_and_high() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    add_with(&mut db, &list, "Milch", "high", Value::None);
    add_with(&mut db, &list, "Brot", "low", Value::None);
    let eier = add_with(&mut db, &list, "Eier", "high", Value::None);
    add_with(&mut db, &list, "Salz", "normal", Value::None);
    db.ok("set_done", &[eier, Value::Bool(true)]);
    let (rows, truncated) = db.many("urgent_todos", &[list]);
    assert!(!truncated);
    assert_eq!(strings(&rows, "title"), ["Milch"]);
}

#[test]
fn get_todo_finds_one_or_none() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    let milch = add(&mut db, &list, "Milch");
    let row = db.one("get_todo", from_ref(&milch)).expect("exists");
    assert_eq!(row.name, "TodoRow");
    assert_eq!(*row.get("id"), milch);
    assert_eq!(*row.get("title"), s("Milch"));
    assert_eq!(db.one("get_todo", &[Value::Id(99)]), None);

    db.ok("delete_todo", from_ref(&milch));
    assert_eq!(db.one("get_todo", from_ref(&milch)), None);
    assert_eq!(db.abort("delete_todo", &[milch]), user("NotFound"));
}

#[test]
fn rename_todo() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    let milch = add(&mut db, &list, "Milch");
    db.ok("rename_todo", &[milch.clone(), s("Hafermilch")]);
    let row = db.one("get_todo", from_ref(&milch)).unwrap();
    assert_eq!(*row.get("title"), s("Hafermilch"));
    assert_eq!(
        db.abort("rename_todo", &[milch.clone(), s("")]),
        user("EmptyTitle")
    );
    assert_eq!(
        db.abort("rename_todo", &[Value::Id(5), s("x")]),
        user("NotFound")
    );
    // EmptyTitle is checked before the row is read.
    assert_eq!(
        db.abort("rename_todo", &[Value::Id(5), s("")]),
        user("EmptyTitle")
    );
    assert_eq!(
        *db.one("get_todo", &[milch]).unwrap().get("title"),
        s("Hafermilch")
    );
}

#[test]
fn delete_list_only_when_empty() {
    let mut db = db();
    let list = new_list(&mut db, "Einkauf");
    let milch = add(&mut db, &list, "Milch");
    let brot = add(&mut db, &list, "Brot");
    db.ok("set_done", &[brot.clone(), Value::Bool(true)]);

    assert_eq!(db.abort("delete_list", from_ref(&list)), user("NotEmpty"));
    db.ok("delete_todo", &[milch]);
    // A done todo still counts: `exists` uses an empty prefix after list_id.
    assert_eq!(db.abort("delete_list", from_ref(&list)), user("NotEmpty"));
    db.ok("delete_todo", &[brot]);
    db.ok("delete_list", from_ref(&list));
    assert_eq!(db.many("all_lists", &[]).0.len(), 0);
    assert_eq!(db.abort("delete_list", &[list]), user("NotFound"));
}

#[test]
fn results_are_truncated_at_their_limit() {
    let mut db = db();
    let list = new_list(&mut db, "Viel");
    let mut todos = Vec::new();
    for i in 0..501 {
        let priority = if i < 101 { "high" } else { "low" };
        todos.push(add_with(
            &mut db,
            &list,
            &format!("t{i:03}"),
            priority,
            Value::None,
        ));
    }

    let (rows, truncated) = db.many("open_todos", from_ref(&list));
    assert_eq!((rows.len(), truncated), (500, true));
    assert_eq!(*rows[499].get("title"), s("t499"));

    // urgent_todos: 101 high ones after the filter, limit 100.
    let (rows, truncated) = db.many("urgent_todos", from_ref(&list));
    assert_eq!((rows.len(), truncated), (100, true));
    assert!(rows.iter().all(|r| *r.get("priority") == prio("high")));

    db.ok("set_done", &[todos[500].clone(), Value::Bool(true)]);
    let (rows, truncated) = db.many("open_todos", from_ref(&list));
    assert_eq!((rows.len(), truncated), (500, false));

    // Only 100 high ones left open: not truncated, although the scan had
    // many more rows than the limit.
    db.ok("set_done", &[todos[0].clone(), Value::Bool(true)]);
    let (rows, truncated) = db.many("urgent_todos", from_ref(&list));
    assert_eq!((rows.len(), truncated), (100, false));

    // t500 and t000 are done; 98 more make 100.
    for t in &todos[1..99] {
        db.ok("set_done", &[t.clone(), Value::Bool(true)]);
    }
    let (rows, truncated) = db.many("done_todos", from_ref(&list));
    assert_eq!((rows.len(), truncated), (100, false));
    db.ok("set_done", &[todos[99].clone(), Value::Bool(true)]);
    let (rows, truncated) = db.many("done_todos", &[list]);
    assert_eq!((rows.len(), truncated), (100, true));
    assert_eq!(*rows[0].get("title"), s("t000"));
}

#[test]
fn created_stays_strictly_monotone_when_the_clock_goes_back() {
    let mut db = db();
    db.clock.set(5_000);
    let list = new_list(&mut db, "Einkauf");
    assert_eq!(db.db.last_time(), Some(5_000));
    db.clock.set(10);
    add(&mut db, &list, "a");
    add(&mut db, &list, "b");
    // An aborted transaction does not consume a time.
    assert_eq!(db.abort("create_list", &[s("")]), user("EmptyTitle"));
    db.clock.set(-3_000);
    add(&mut db, &list, "c");
    db.clock.set(9_000);
    add(&mut db, &list, "d");
    let (rows, _) = db.many("open_todos", &[list]);
    let created: Vec<&Value> = rows.iter().map(|r| r.get("created")).collect();
    assert_eq!(created, [&ts(5_001), &ts(5_002), &ts(5_003), &ts(9_000)]);
}

#[test]
fn arguments_are_checked_before_anything_runs() {
    let mut db = db();
    let long = "x".repeat(81);
    assert_eq!(
        db.db.txn("create_list", &[s(&long)]),
        Err(CallError::TooLong {
            param: "title".into(),
            max: 80,
            len: 81
        })
    );
    // 80 bytes in 40 characters is fine, 81 bytes are not.
    assert!(db.db.txn("create_list", &[s(&"ä".repeat(40))]).is_ok());
    assert!(matches!(
        db.db
            .txn("create_list", &[s(&format!("{}x", "ä".repeat(40)))]),
        Err(CallError::TooLong { len: 81, .. })
    ));
    assert_eq!(
        db.db.txn("create_list", &[]),
        Err(CallError::Arity {
            expected: 1,
            found: 0
        })
    );
    assert!(matches!(
        db.db.txn("create_list", &[Value::U64(1)]),
        Err(CallError::ArgType { .. })
    ));
    assert!(matches!(
        db.db
            .query("open_todos", &[Value::Id(1), Value::Bool(true)]),
        Err(CallError::Arity { .. })
    ));
    assert!(matches!(
        db.db.txn(
            "add_todo",
            &[Value::Id(1), s("a"), prio("urgent"), Value::None]
        ),
        Err(CallError::ArgType { .. })
    ));
    assert_eq!(
        db.db.txn("all_lists", &[]),
        Err(CallError::NotATxn("all_lists".into()))
    );
    assert_eq!(
        db.db.query("create_list", &[s("a")]),
        Err(CallError::NotAQuery("create_list".into()))
    );
    assert_eq!(
        db.db.query("nope", &[]),
        Err(CallError::UnknownOp("nope".into()))
    );
    assert_eq!(db.db.len("lists"), 1);
}
