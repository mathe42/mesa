//! The TODO app written by hand against the runtime, the way the code
//! generator will write it in S4: row types, one function per operation,
//! index maintenance per table. S3 needs `set_done` and `open_todos`;
//! `create_list` and `add_todo` fill the database for the comparison with
//! the reference interpreter (ADR 0013).
//!
//! Each function names its source in `examples/todo/todo.mesa`.

#![allow(dead_code)]

use mesa_codec::key::KeyBuf;
use mesa_runtime::{
    Index, IndexSpec, RoTxn, Rows, RtError, Store, StoreSpec, StoredRow, Table, TableSpec,
    TxnError, UniqueIndex, Write, prefix_scan,
};
use serde::{Deserialize, Serialize};

/// SHA-256 of the canonical schema of `todo.mesa` (`spec/storage.md`);
/// `the_hand_spec_matches_the_lir` checks it against the L-IR.
pub const SCHEMA_DIGEST: [u8; 32] = [
    0xb8, 0x85, 0x22, 0x86, 0xe0, 0x08, 0x5c, 0xb4, 0x4d, 0xca, 0xf1, 0xcd, 0xbd, 0x1a, 0x2b, 0xb7,
    0x90, 0x39, 0xcb, 0x2c, 0xeb, 0x66, 0x3a, 0xff, 0xd3, 0xfa, 0xac, 0x2e, 0x5c, 0x2b, 0x26, 0xbb,
];

/// The same schema without `include`: format version 1 (ADR 0020).
pub const SCHEMA_DIGEST_FORMAT1: [u8; 32] = [
    0xb3, 0x3f, 0x71, 0x8a, 0xa2, 0xef, 0x18, 0x01, 0xe4, 0x4f, 0x60, 0x8e, 0x67, 0x8c, 0xdf, 0xb0,
    0x9f, 0xb9, 0x67, 0xfc, 0x51, 0x50, 0xa9, 0x9b, 0x14, 0xd9, 0xea, 0xdc, 0x8d, 0x8b, 0x5c, 0x82,
];

pub const SPEC: StoreSpec = StoreSpec {
    schema_digest: SCHEMA_DIGEST,
    format1_digest: SCHEMA_DIGEST_FORMAT1,
    tables: &[
        TableSpec {
            name: "lists",
            indexes: &[IndexSpec {
                name: "by_title",
                unique: true,
            }],
        },
        TableSpec {
            name: "todos",
            indexes: &[IndexSpec {
                name: "by_list",
                unique: false,
            }],
        },
    ],
};

// ----- types ---------------------------------------------------------------------

/// `enum Priority { low, normal, high }`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Priority {
    Low,
    Normal,
    High,
}

impl Priority {
    /// The variant number in declaration order.
    pub fn variant(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Normal => "normal",
            Priority::High => "high",
        }
    }
}

/// The stored fields of `lists` without the key, in table order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListsRow {
    pub title: String,
    pub created: i64,
}

/// The stored fields of `todos` without the key, in table order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodosRow {
    pub list_id: u64,
    pub title: String,
    pub done: bool,
    pub priority: Priority,
    pub due: Option<i64>,
    pub created: i64,
}

// Hand-written rows decode through serde (ADR 0018).
impl StoredRow for ListsRow {}
impl StoredRow for TodosRow {}

/// `record TodoRow`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoRow {
    pub id: u64,
    pub title: String,
    pub done: bool,
    pub priority: Priority,
    pub due: Option<i64>,
    pub created: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateListError {
    EmptyTitle,
    Conflict,
    ReferenceMissing,
    ReferenceInUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddTodoError {
    EmptyTitle,
    ListNotFound,
    Conflict,
    ReferenceMissing,
    ReferenceInUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetDoneError {
    NotFound,
    Conflict,
    ReferenceMissing,
    ReferenceInUse,
}

// ----- databases -------------------------------------------------------------------

/// The handles of all tables and indexes, looked up once.
pub struct Dbs {
    pub lists: Table,
    pub lists_by_title: UniqueIndex,
    pub todos: Table,
    pub todos_by_list: Index,
}

impl Dbs {
    pub fn new<C: mesa_clock::Clock>(store: &Store<C>) -> Dbs {
        Dbs {
            lists: store.table("lists").expect("lists"),
            lists_by_title: store.unique_index("lists", "by_title").expect("by_title"),
            todos: store.table("todos").expect("todos"),
            todos_by_list: store.index("todos", "by_list").expect("by_list"),
        }
    }
}

/// The fields of `lists.by_title(title)`.
pub fn lists_by_title_key(row: &ListsRow) -> KeyBuf {
    KeyBuf::new().str(&row.title)
}

/// The fields of `todos.by_list(list_id, done, created)`.
pub fn todos_by_list_key(row: &TodosRow) -> KeyBuf {
    KeyBuf::new()
        .id(row.list_id)
        .bool(row.done)
        .timestamp(row.created)
}

// ----- index maintenance per table -------------------------------------------------

fn insert_lists(w: &mut Write, db: &Dbs, id: u64, row: &ListsRow) -> Result<(), RtError> {
    w.put_row(&db.lists, id, row)?;
    w.unique_put(&db.lists_by_title, &lists_by_title_key(row), id, &[])
}

fn insert_todos(w: &mut Write, db: &Dbs, id: u64, row: &TodosRow) -> Result<(), RtError> {
    w.put_row(&db.todos, id, row)?;
    w.index_put(
        &db.todos_by_list,
        &todos_by_list_key(row),
        id,
        &todos_by_list_value(row),
    )
}

/// The entry value of `by_list` with `include(title, priority, due)`: the
/// format byte, then the fields in postcard (`spec/storage.md`, section
/// 4.1), as a row of these three fields is stored.
pub fn todos_by_list_value(row: &TodosRow) -> Vec<u8> {
    mesa_codec::row::encode_row(&(&row.title, row.priority, row.due))
}

/// Replaces a row of `todos`. An index entry moves only if its fields
/// changed; `set_done` moves the entry in `by_list`, because `done` is
/// one of its fields.
fn update_todos(
    w: &mut Write,
    db: &Dbs,
    id: u64,
    old: &TodosRow,
    new: &TodosRow,
) -> Result<(), RtError> {
    let (old_key, new_key) = (todos_by_list_key(old), todos_by_list_key(new));
    if old_key != new_key {
        w.index_remove(&db.todos_by_list, &old_key, id)?;
    }
    // Moved or not, the entry carries the new `include` values.
    w.index_put(&db.todos_by_list, &new_key, id, &todos_by_list_value(new))?;
    w.put_row(&db.todos, id, new)
}

// ----- operations --------------------------------------------------------------------

/// todo.mesa:43 (open_todos), by hand in S3.
///
/// ```text
/// Limit 500
///   Project TodoRow {id, title, done, priority, due, created}
///     IndexScan todos.by_list prefix(list_id = $list, done = false)
/// ```
pub fn open_todos(txn: &RoTxn, db: &Dbs, list: u64) -> Result<Rows<TodoRow>, RtError> {
    let prefix = KeyBuf::new().id(list).bool(false);
    prefix_scan(
        txn,
        &db.todos_by_list,
        &db.todos,
        &prefix,
        500,
        |_, _: &TodosRow| true,
        |id, row: TodosRow| TodoRow {
            id,
            title: row.title,
            done: row.done,
            priority: row.priority,
            due: row.due,
            created: row.created,
        },
    )
}

/// todo.mesa:82 (set_done), by hand in S3.
///
/// ```text
/// Get      todos $todo  else Abort(NotFound)
/// Update   todos $todo  {done = $done}
/// ```
pub fn set_done(
    w: &mut Write,
    db: &Dbs,
    todo: u64,
    done: bool,
) -> Result<(), TxnError<SetDoneError>> {
    let Some(old) = w.get_row::<TodosRow>(&db.todos, todo)? else {
        return Err(TxnError::Abort(SetDoneError::NotFound));
    };
    // `done` is no `ref` field and `todos` has no unique index: neither
    // ReferenceMissing nor Conflict can occur.
    let new = TodosRow {
        done,
        ..old.clone()
    };
    update_todos(w, db, todo, &old, &new)?;
    Ok(())
}

/// todo.mesa:67 (create_list), test fixture.
pub fn create_list(w: &mut Write, db: &Dbs, title: &str) -> Result<u64, TxnError<CreateListError>> {
    if title.is_empty() {
        return Err(TxnError::Abort(CreateListError::EmptyTitle));
    }
    let id = w.next_id(&db.lists)?;
    let row = ListsRow {
        title: title.to_string(),
        created: w.now(),
    };
    if w.unique_get(&db.lists_by_title, &lists_by_title_key(&row))?
        .is_some()
    {
        return Err(TxnError::Abort(CreateListError::Conflict));
    }
    insert_lists(w, db, id, &row)?;
    Ok(id)
}

/// todo.mesa:73 (add_todo), test fixture.
pub fn add_todo(
    w: &mut Write,
    db: &Dbs,
    list: u64,
    title: &str,
    priority: Priority,
    due: Option<i64>,
) -> Result<u64, TxnError<AddTodoError>> {
    if title.is_empty() {
        return Err(TxnError::Abort(AddTodoError::EmptyTitle));
    }
    if w.get_row::<ListsRow>(&db.lists, list)?.is_none() {
        return Err(TxnError::Abort(AddTodoError::ListNotFound));
    }
    let id = w.next_id(&db.todos)?;
    let row = TodosRow {
        list_id: list,
        title: title.to_string(),
        done: false,
        priority,
        due,
        created: w.now(),
    };
    // ref list_id -> lists.id
    if w.get_row::<ListsRow>(&db.lists, row.list_id)?.is_none() {
        return Err(TxnError::Abort(AddTodoError::ReferenceMissing));
    }
    insert_todos(w, db, id, &row)?;
    Ok(id)
}
