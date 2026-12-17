use std::cmp::Ordering;
use std::collections::HashSet;

use mesa_ir::lir::*;

use super::{Clock, IdScheme, Interpreter, ManualClock, QueryResult, ScrambledIds, SystemClock};
use crate::value::compare;

#[test]
fn scrambled_ids_are_distinct_and_not_monotone() {
    let ids: Vec<u64> = (1..=10_000).map(|c| ScrambledIds.id("t", c)).collect();
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    assert!(ids.windows(2).any(|w| w[0] > w[1]));
}

#[test]
fn system_clock_is_after_2026() {
    assert!(SystemClock.now() > 1_767_225_600_000_000);
}

#[test]
fn manual_clock_is_shared() {
    let a = ManualClock::new(5);
    let mut b = a.clone();
    a.set(-7);
    assert_eq!(b.now(), -7);
}

#[test]
fn value_order_follows_the_key_encoding() {
    let schema = Schema {
        enums: vec![Enum {
            name: "P".into(),
            variants: vec!["low".into(), "high".into()],
        }],
        ..Schema::default()
    };
    let lt = |a: Value, b: Value| assert_eq!(compare(&schema, &a, &b), Ordering::Less);
    lt(Value::Bool(false), Value::Bool(true));
    lt(Value::I64(-1), Value::I64(0));
    lt(Value::Timestamp(i64::MIN), Value::Timestamp(0));
    lt(Value::U64(1), Value::U64(u64::MAX));
    lt(Value::Id(2), Value::Id(10));
    lt(Value::Str("Zebra".into()), Value::Str("apfel".into()));
    lt(Value::Str("a".into()), Value::Str("a\0".into()));
    lt(Value::Str("z".into()), Value::Str("ä".into()));
    let e = |v: &str| Value::Enum {
        name: "P".into(),
        variant: v.into(),
    };
    lt(e("low"), e("high"));
}

/// `Guard` is never produced by the lowering; built by hand it filters
/// like `Filter` (ADR 0010).
#[test]
fn guard_filters_rows() {
    let scan = Rel::IndexScan {
        table: "items".into(),
        index: "by_owner".into(),
        prefix: vec![],
    };
    let module = Module {
        lir_version: VERSION,
        project: "g".into(),
        sources: vec![],
        schema: Schema {
            enums: vec![],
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
                        name: "owner".into(),
                        ty: Type::U64,
                        reference: None,
                    },
                ],
                indexes: vec![Index {
                    name: "by_owner".into(),
                    fields: vec!["owner".into()],
                    unique: false,
                }],
            }],
            records: vec![Record {
                name: "Item".into(),
                fields: vec![RecordField {
                    name: "owner".into(),
                    ty: Type::U64,
                }],
            }],
        },
        ops: vec![
            Op::Txn(Txn {
                name: "add".into(),
                origin: Origin {
                    file: "g".into(),
                    line: 1,
                    column: 1,
                },
                params: vec![Param {
                    name: "o".into(),
                    ty: Type::U64,
                }],
                returns: None,
                aborts: vec![],
                body: vec![Stmt::Insert {
                    bind: None,
                    table: "items".into(),
                    values: vec![FieldExpr {
                        field: "owner".into(),
                        value: Expr::Param("o".into()),
                    }],
                }],
                ret: None,
            }),
            Op::Query(Query {
                name: "mine".into(),
                origin: Origin {
                    file: "g".into(),
                    line: 2,
                    column: 1,
                },
                params: vec![Param {
                    name: "me".into(),
                    ty: Type::U64,
                }],
                returns: QueryReturns {
                    kind: RetKind::Seq,
                    record: "Item".into(),
                },
                body: Rel::Limit {
                    n: 10,
                    input: Box::new(Rel::Project {
                        record: "Item".into(),
                        fields: vec![FieldExpr {
                            field: "owner".into(),
                            value: Expr::Col("owner".into()),
                        }],
                        input: Box::new(Rel::Guard {
                            policy: "own".into(),
                            cond: Pred::Cmp {
                                op: CmpOp::Eq,
                                lhs: Expr::Col("owner".into()),
                                rhs: Expr::Param("me".into()),
                            },
                            input: Box::new(scan),
                        }),
                    }),
                },
            }),
        ],
    };
    let mut db = Interpreter::new(module, ManualClock::new(0), ScrambledIds);
    for o in [1, 2, 1, 3] {
        assert_eq!(db.txn("add", &[Value::U64(o)]), Ok(Ok(None)));
    }
    let QueryResult::Many { rows, truncated } = db.query("mine", &[Value::U64(1)]).unwrap() else {
        panic!()
    };
    assert!(!truncated);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| *r.get("owner") == Value::U64(1)));
}
