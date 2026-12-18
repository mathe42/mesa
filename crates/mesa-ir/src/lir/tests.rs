use super::*;

fn origin(line: u32) -> Origin {
    Origin {
        file: "t.mesa".into(),
        line,
        column: 1,
    }
}

/// A small module by hand, including a `Guard` that no lowering produces.
fn sample() -> Module {
    let scan = Rel::IndexScan {
        table: "items".into(),
        index: "by_owner".into(),
        prefix: vec![FieldExpr {
            field: "owner".into(),
            value: Expr::Param("owner".into()),
        }],
    };
    let guarded = Rel::Guard {
        input: Box::new(scan.clone()),
        policy: "own_items".into(),
        cond: Pred::Cmp {
            op: CmpOp::Eq,
            lhs: Expr::Col("owner".into()),
            rhs: Expr::Param("owner".into()),
        },
    };
    let query = Query {
        name: "mine".into(),
        origin: origin(10),
        params: vec![Param {
            name: "owner".into(),
            ty: Type::U64,
        }],
        returns: QueryReturns {
            kind: RetKind::Seq,
            record: "Item".into(),
        },
        body: Rel::Limit {
            n: 5,
            input: Box::new(Rel::Project {
                record: "Item".into(),
                fields: vec![
                    FieldExpr {
                        field: "id".into(),
                        value: Expr::Col("id".into()),
                    },
                    FieldExpr {
                        field: "note".into(),
                        value: Expr::Some(Box::new(Expr::Col("name".into()))),
                    },
                ],
                input: Box::new(Rel::Filter {
                    input: Box::new(guarded),
                    cond: Pred::And(
                        Box::new(Pred::Not(Box::new(Pred::Cmp {
                            op: CmpOp::Lt,
                            lhs: Expr::Col("size".into()),
                            rhs: Expr::Const(Value::I64(-3)),
                        }))),
                        Box::new(Pred::Or(
                            Box::new(Pred::Cmp {
                                op: CmpOp::Eq,
                                lhs: Expr::Col("kind".into()),
                                rhs: Expr::Const(Value::Enum {
                                    name: "Kind".into(),
                                    variant: "big".into(),
                                }),
                            }),
                            Box::new(Pred::Cmp {
                                op: CmpOp::Ne,
                                lhs: Expr::Col("name".into()),
                                rhs: Expr::Const(Value::Str("x".into())),
                            }),
                        )),
                    ),
                }),
            }),
        },
    };
    let txn = Txn {
        name: "drop".into(),
        origin: origin(20),
        params: vec![Param {
            name: "item".into(),
            ty: Type::Id("items".into()),
        }],
        returns: None,
        aborts: vec!["Missing".into(), "Busy".into()],
        body: vec![
            Stmt::Read {
                bind: Some("it".into()),
                access: Rel::Get {
                    table: "items".into(),
                    key: Expr::Param("item".into()),
                },
                else_abort: "Missing".into(),
            },
            Stmt::AbortIf {
                cond: Pred::Exists(Box::new(scan)),
                abort: "Busy".into(),
            },
            Stmt::Delete {
                table: "items".into(),
                key: Expr::VarField {
                    var: "it".into(),
                    field: "id".into(),
                },
            },
        ],
        ret: None,
    };
    Module {
        lir_version: VERSION,
        project: "t".into(),
        sources: vec!["t.mesa".into()],
        schema: Schema {
            enums: vec![Enum {
                name: "Kind".into(),
                variants: vec!["small".into(), "big".into()],
            }],
            tables: vec![Table {
                name: "items".into(),
                key: "id".into(),
                fields: vec![Field {
                    name: "id".into(),
                    ty: Type::Id("items".into()),
                    reference: None,
                }],
                indexes: vec![],
            }],
            records: vec![],
        },
        ops: vec![Op::Query(query), Op::Txn(txn)],
    }
}

#[test]
fn json_round_trip() {
    let m = sample();
    let text = m.to_json();
    assert_eq!(Module::from_json(&text).unwrap(), m);
}

#[test]
fn other_version_is_rejected() {
    // Version 1 (before `include`, ADR 0020) and any later one.
    for other in [1, 3] {
        let text = sample().to_json().replacen(
            "\"lir_version\": 2",
            &format!("\"lir_version\": {other}"),
            1,
        );
        match Module::from_json(&text) {
            Err(LoadError::Version(Some(v))) if v == other => {}
            found => panic!("{found:?}"),
        }
    }
    let text = sample().to_json().replacen("\"lir_version\": 2,", "", 1);
    assert!(matches!(
        Module::from_json(&text),
        Err(LoadError::Version(None))
    ));
}

#[test]
fn unknown_fields_are_rejected() {
    let text = sample()
        .to_json()
        .replacen("\"project\"", "\"extra\": 0, \"project\"", 1);
    assert!(matches!(Module::from_json(&text), Err(LoadError::Json(_))));
}

#[test]
fn text_form() {
    let m = sample();
    assert_eq!(
        m.op("mine").unwrap().to_string(),
        "\
Query mine(owner: u64) -> Seq<Item>  // L-IR v2, t.mesa:10:1
  Limit 5
    Project Item {id, note = some(name)}
      Filter not size < -3 and (kind == Kind.big or name != \"x\")
        Guard own_items owner == $owner
          IndexScan items.by_owner prefix(owner = $owner)
"
    );
    assert_eq!(
        m.op("drop").unwrap().to_string(),
        "\
Txn drop(item: Id<items>)  // L-IR v2, t.mesa:20:1
  let it = Get items $item else Abort(Missing)
  If exists(IndexScan items.by_owner prefix(owner = $owner)) Abort(Busy)
  Delete items it.id
"
    );
}

/// The canonical signatures of the TODO app. They are the input of the
/// method IDs and must never change for an unchanged operation
/// (`spec/protocol.md`, section 3.1).
#[test]
fn todo_signatures() {
    let text = include_str!("../../../../tests/lir/todo.lir.json");
    let module = Module::from_json(text).expect("golden L-IR loads");
    let todo_row = "TodoRow{id:Id<todos>,title:str[..200],done:bool,priority:Priority,\
                    due:timestamp?,created:timestamp}";
    let expected = [
        "query all_lists()->Seq<ListRow{id:Id<lists>,title:str[..80]}>".to_string(),
        format!("query open_todos(Id<lists>)->Seq<{todo_row}>"),
        format!("query done_todos(Id<lists>)->Seq<{todo_row}>"),
        format!("query urgent_todos(Id<lists>)->Seq<{todo_row}>"),
        format!("query get_todo(Id<todos>)->Option<{todo_row}>"),
        "txn create_list(str[..80])->Id<lists>".to_string(),
        "txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>".to_string(),
        "txn set_done(Id<todos>,bool)->()".to_string(),
        "txn rename_todo(Id<todos>,str[..200])->()".to_string(),
        "txn delete_todo(Id<todos>)->()".to_string(),
        "txn delete_list(Id<lists>)->()".to_string(),
    ];
    let got: Vec<String> = module
        .ops
        .iter()
        .map(|op| signature(&module.schema, op))
        .collect();
    assert_eq!(got, expected);
}
