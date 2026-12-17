//! Edge cases of the semantics that the TODO app does not reach.

mod common;

use std::slice::from_ref;

use common::*;
use mesa_ir::lir::Value;
use mesa_ref::{Abort, IdScheme, ScrambledIds};

const EDGE: &str = include_str!("edge.mesa");

fn db() -> Db {
    Db::new(compile("edge.mesa", EDGE), 100)
}

fn size(v: &str) -> Value {
    variant("Size", v)
}

fn owner(db: &mut Db, name: &str) -> Value {
    db.ok("add_owner", &[s(name)]).unwrap()
}

fn pet(db: &mut Db, o: &Value, name: &str, sz: &str) -> Value {
    db.ok("add_pet", &[o.clone(), s(name), size(sz)]).unwrap()
}

#[test]
fn insert_checks_references_before_uniqueness() {
    let mut db = db();
    let o = owner(&mut db, "Ida");
    let p = pet(&mut db, &o, "Rex", "big");
    db.ok("add_tag", &[p.clone(), s("lieb")]);
    // Missing pet and a duplicate label: the reference wins.
    assert_eq!(
        db.abort("add_tag", &[Value::Id(1), s("lieb")]),
        Abort::ReferenceMissing
    );
    assert_eq!(db.abort("add_tag", &[p, s("lieb")]), Abort::Conflict);
    assert_eq!(
        db.abort("add_pet", &[Value::Id(3), s("Rex"), size("big")]),
        Abort::ReferenceMissing
    );
    assert_eq!(db.abort("add_owner", &[s("Ida")]), Abort::Conflict);
}

#[test]
fn update_checks_references_and_uniqueness_but_not_against_itself() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let max = owner(&mut db, "Max");
    let rex = pet(&mut db, &ida, "Rex", "big");
    let bello = pet(&mut db, &max, "Rex", "small");

    assert_eq!(
        db.abort("move_pet", &[rex.clone(), Value::Id(5)]),
        Abort::ReferenceMissing
    );
    // Max already has a pet called Rex.
    assert_eq!(
        db.abort("move_pet", &[rex.clone(), max.clone()]),
        Abort::Conflict
    );
    // Keeping its own values is no conflict.
    db.ok("move_pet", &[rex.clone(), ida.clone()]);
    assert_eq!(
        db.ok("rename_pet", &[rex.clone(), s("Rex")]),
        Some(some(ts(7)))
    );
    db.ok("rename_pet", &[bello.clone(), s("Bello")]);
    db.ok("move_pet", &[rex.clone(), max.clone()]);
    // Bello is small and sorts before "m": filtered out.
    let (rows, _) = db.many("pets_of", &[max]);
    assert_eq!(strings(&rows, "name"), ["Rex"]);
    assert_eq!(db.many("pets_of", &[ida]).0.len(), 0);
}

#[test]
fn delete_of_a_referenced_row_fails() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let rex = pet(&mut db, &ida, "Rex", "big");
    assert_eq!(
        db.abort("drop_owner", from_ref(&ida)),
        Abort::ReferenceInUse
    );
    db.ok("drop_pet", &[rex]);
    db.ok("drop_owner", from_ref(&ida));
    assert_eq!(db.abort("drop_owner", &[ida]), user("NotFound"));
}

#[test]
fn abort_after_a_write_rolls_everything_back() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let before = db.db.last_time();
    assert_eq!(
        db.abort("add_then_fail", &[ida.clone(), s("Rex"), Value::Bool(true)]),
        user("Stop")
    );
    assert_eq!(db.db.len("pets"), 0);
    assert_eq!(db.db.last_time(), before);
    // The counter of `pets` did not move either.
    let rex = db
        .ok("add_then_fail", &[ida, s("Rex"), Value::Bool(false)])
        .unwrap();
    assert_eq!(rex, Value::Id(ScrambledIds.id("pets", 1)));
    let row = db.one("pet", &[rex]);
    assert_eq!(row, None, "small pets are filtered out");
}

#[test]
fn a_transaction_sees_its_own_writes() {
    let mut db = db();
    db.clock.set(500);
    let ida = owner(&mut db, "Ida");
    // The second insert collides with the first one of the same txn.
    assert_eq!(
        db.abort("add_two", &[ida.clone(), s("Rex"), s("Rex")]),
        Abort::Conflict
    );
    assert_eq!(db.db.len("pets"), 0);
    let second = db
        .ok("add_two", &[ida.clone(), s("Rex"), s("Max")])
        .unwrap();
    let row = db
        .one("pet", &[second])
        .expect("big, copied from the first");
    assert_eq!(*row.get("born"), some(ts(501)));
    assert_eq!(db.db.len("pets"), 2);
}

#[test]
fn a_transaction_sees_its_own_deletes() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let rex = pet(&mut db, &ida, "Rex", "big");
    assert_eq!(db.abort("drop_pet_twice", from_ref(&rex)), user("Gone"));
    assert_eq!(db.db.len("pets"), 1, "the delete was rolled back");
}

#[test]
fn filter_on_get() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let rex = pet(&mut db, &ida, "Rex", "big");
    let row = db.one("pet", from_ref(&rex)).unwrap();
    assert_eq!(*row.get("id"), rex);
    assert_eq!(*row.get("born"), some(ts(7)));
    assert_eq!(db.one("pet", &[Value::Id(0)]), None);
}

#[test]
fn filter_counts_before_limit() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    for (name, sz) in [
        ("a", "small"),
        ("b", "big"),
        ("c", "small"),
        ("d", "big"),
        ("m", "small"),
        ("z", "small"),
    ] {
        pet(&mut db, &ida, name, sz);
    }
    let (rows, truncated) = db.many("pets_of", from_ref(&ida));
    assert_eq!(strings(&rows, "name"), ["b", "d", "m"]);
    assert!(truncated);
    let other = owner(&mut db, "Max");
    pet(&mut db, &other, "a", "small");
    let (rows, truncated) = db.many("pets_of", &[other]);
    assert!(rows.is_empty() && !truncated);
}

#[test]
fn equal_index_values_are_ordered_by_key() {
    let mut db = db();
    let ida = owner(&mut db, "Ida");
    let rex = pet(&mut db, &ida, "Rex", "big");
    let mut ids = Vec::new();
    for i in 0..20 {
        ids.push(
            db.ok("add_tag", &[rex.clone(), s(&format!("t{i}"))])
                .unwrap(),
        );
    }
    let (rows, _) = db.many("tags_of", &[rex]);
    let got: Vec<Value> = rows.iter().map(|r| r.get("id").clone()).collect();
    let mut sorted = ids.clone();
    sorted.sort_by_key(|v| match v {
        Value::Id(id) => *id,
        _ => unreachable!(),
    });
    assert_eq!(got, sorted);
    assert_ne!(got, ids, "the scrambled ids are not in insertion order");
}
