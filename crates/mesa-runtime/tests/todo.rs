//! Acceptance of S3: the hand-written functions against the runtime give
//! the same results as the reference interpreter (MVP concept, section 13).
//!
//! Both sides run the same operations with the same clock and the same
//! `auto` permutation: the interpreter maps counters to keys over
//! `IdScheme` with the permutation keys the store was created with. After
//! every step the results must be equal, and the store's indexes must
//! match its tables exactly.

mod hand;

use std::path::Path;

use hand::*;
use mesa_clock::ManualClock;
use mesa_codec::ids::IdPermutation;
use mesa_ir::lir::{Module, Value};
use mesa_ref::{IdScheme, Interpreter, QueryResult, Record};
use mesa_runtime::{IdKeys, Rows, Store, index_entries, table_rows, unique_entries};
use proptest::prelude::*;

const MAP_SIZE: usize = 10 << 20;
const TODO: &str = include_str!("../../../examples/todo/todo.mesa");

/// The fixed permutation key of a table in these tests.
fn key_of(table: &str) -> [u8; 16] {
    let mut k = [0x5A; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

/// The store's permutation, as the interpreter takes it.
struct StoreIds;

impl IdScheme for StoreIds {
    fn id(&self, table: &str, counter: u64) -> u64 {
        IdPermutation::new(key_of(table)).id(counter)
    }
}

fn module() -> Module {
    let file = mesa_syntax::parse(0, TODO).expect("parses");
    let program = mesa_check::check(vec![file]).expect("checks");
    let module = mesa_check::lower(
        &program,
        "todo",
        &[mesa_check::Source {
            name: "todo.mesa",
            text: TODO,
        }],
    );
    // Through the JSON form, the boundary.
    Module::from_json(&module.to_json()).expect("the L-IR survives its JSON form")
}

/// A transaction result in the interpreter's terms: the returned value,
/// or the name of the abort.
type Outcome = Result<Option<Value>, String>;

fn outcome<T, E: std::fmt::Debug>(
    r: Result<T, E>,
    value: impl FnOnce(T) -> Option<Value>,
) -> Outcome {
    r.map(value).map_err(|e| format!("{e:?}"))
}

struct Both {
    clock: ManualClock,
    interp: Interpreter<ManualClock, StoreIds>,
    store: Store<ManualClock>,
    db: Dbs,
}

impl Both {
    fn new(dir: &Path, start: i64) -> Both {
        let clock = ManualClock::new(start);
        let store = Store::open(dir, MAP_SIZE, &SPEC, clock.clone(), IdKeys::Fixed(&key_of))
            .expect("opens");
        let db = Dbs::new(&store);
        Both {
            interp: Interpreter::new(module(), clock.clone(), StoreIds),
            clock,
            store,
            db,
        }
    }

    fn interp_txn(&mut self, op: &str, args: &[Value]) -> Outcome {
        self.interp
            .txn(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
            .map_err(|a| a.name().to_string())
    }

    fn create_list(&mut self, title: &str) -> Outcome {
        let expected = self.interp_txn("create_list", &[Value::Str(title.into())]);
        let db = &self.db;
        let got = self
            .store
            .write(|w| create_list(w, db, title))
            .expect("no runtime error");
        let got = outcome(got, |id| Some(Value::Id(id)));
        assert_eq!(got, expected, "create_list({title:?})");
        self.check();
        got
    }

    fn add_todo(
        &mut self,
        list: u64,
        title: &str,
        priority: Priority,
        due: Option<i64>,
    ) -> Outcome {
        let expected = self.interp_txn(
            "add_todo",
            &[
                Value::Id(list),
                Value::Str(title.into()),
                priority_value(priority),
                due.map_or(Value::None, |d| Value::Some(Box::new(Value::Timestamp(d)))),
            ],
        );
        let db = &self.db;
        let got = self
            .store
            .write(|w| add_todo(w, db, list, title, priority, due))
            .expect("no runtime error");
        let got = outcome(got, |id| Some(Value::Id(id)));
        assert_eq!(got, expected, "add_todo({list}, {title:?})");
        self.check();
        got
    }

    fn set_done(&mut self, todo: u64, done: bool) -> Outcome {
        let expected = self.interp_txn("set_done", &[Value::Id(todo), Value::Bool(done)]);
        let db = &self.db;
        let got = self
            .store
            .write(|w| set_done(w, db, todo, done))
            .expect("no runtime error");
        let got = outcome(got, |()| None);
        assert_eq!(got, expected, "set_done({todo}, {done})");
        self.check();
        got
    }

    fn open_todos(&self, list: u64) -> Rows<TodoRow> {
        let expected = match self.interp.query("open_todos", &[Value::Id(list)]) {
            Ok(QueryResult::Many { rows, truncated }) => (rows, truncated),
            other => panic!("open_todos: {other:?}"),
        };
        let db = &self.db;
        let got = self
            .store
            .read(|r| open_todos(r, db, list))
            .expect("no runtime error");
        let records: Vec<Record> = got.rows.iter().map(todo_record).collect();
        assert_eq!((records, got.truncated), expected, "open_todos({list})");
        got
    }

    /// Time, counters and sizes agree, and every index holds exactly the
    /// entries of the rows of its table (`spec/storage.md`, section 2).
    fn check(&self) {
        assert_eq!(self.store.last_time().unwrap(), self.interp.last_time());
        let (lists, todos, by_title, by_list) = self
            .store
            .read(|r| {
                Ok((
                    table_rows::<ListsRow>(r, &self.db.lists)?,
                    table_rows::<TodosRow>(r, &self.db.todos)?,
                    unique_entries(r, &self.db.lists_by_title)?,
                    index_entries(r, &self.db.todos_by_list)?,
                ))
            })
            .unwrap();
        assert_eq!(lists.len(), self.interp.len("lists"));
        assert_eq!(todos.len(), self.interp.len("todos"));

        let mut expected: Vec<(Vec<u8>, u64, Vec<u8>)> = lists
            .iter()
            .map(|(id, row)| (lists_by_title_key(row).into_bytes(), *id, Vec::new()))
            .collect();
        expected.sort();
        assert_eq!(by_title, expected, "iu/lists/by_title");

        let mut expected: Vec<(Vec<u8>, Vec<u8>)> = todos
            .iter()
            .map(|(id, row)| {
                (
                    todos_by_list_key(row).id(*id).into_bytes(),
                    todos_by_list_value(row),
                )
            })
            .collect();
        expected.sort();
        assert_eq!(by_list, expected, "i/todos/by_list");
    }
}

fn priority_value(p: Priority) -> Value {
    Value::Enum {
        name: "Priority".into(),
        variant: p.name().into(),
    }
}

fn todo_record(t: &TodoRow) -> Record {
    Record {
        name: "TodoRow".into(),
        fields: vec![
            ("id".into(), Value::Id(t.id)),
            ("title".into(), Value::Str(t.title.clone())),
            ("done".into(), Value::Bool(t.done)),
            ("priority".into(), priority_value(t.priority)),
            (
                "due".into(),
                t.due
                    .map_or(Value::None, |d| Value::Some(Box::new(Value::Timestamp(d)))),
            ),
            ("created".into(), Value::Timestamp(t.created)),
        ],
    }
}

fn id(o: &Outcome) -> u64 {
    match o {
        Ok(Some(Value::Id(id))) => *id,
        other => panic!("keine ID: {other:?}"),
    }
}

// ----- fixed scenarios -------------------------------------------------------------

#[test]
fn set_done_moves_a_todo_out_of_open_todos_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = Both::new(dir.path(), 1_000);
    let list = id(&both.create_list("Einkauf"));
    let milk = id(&both.add_todo(list, "Milch", Priority::Normal, None));
    let bread = id(&both.add_todo(list, "Brot", Priority::High, Some(-5)));
    both.clock.set(10);
    let eggs = id(&both.add_todo(list, "Eier", Priority::Low, Some(7)));
    let open: Vec<u64> = both.open_todos(list).rows.iter().map(|t| t.id).collect();
    assert_eq!(open, [milk, bread, eggs], "by created");

    assert_eq!(both.set_done(bread, true), Ok(None));
    let open: Vec<u64> = both.open_todos(list).rows.iter().map(|t| t.id).collect();
    assert_eq!(open, [milk, eggs]);

    // Setting the same value again keeps the index entry where it is.
    assert_eq!(both.set_done(bread, true), Ok(None));
    assert_eq!(both.set_done(milk, false), Ok(None));
    assert_eq!(both.set_done(bread, false), Ok(None));
    let open: Vec<u64> = both.open_todos(list).rows.iter().map(|t| t.id).collect();
    assert_eq!(open, [milk, bread, eggs]);
}

#[test]
fn set_done_on_a_missing_todo_aborts() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = Both::new(dir.path(), 0);
    assert_eq!(both.set_done(42, true), Err("NotFound".into()));
    let list = id(&both.create_list("L"));
    let todo = id(&both.add_todo(list, "a", Priority::Low, None));
    // A list key is no todo key.
    assert_eq!(both.set_done(list, true), Err("NotFound".into()));
    assert_eq!(both.set_done(todo, true), Ok(None));
}

#[test]
fn the_fixtures_abort_like_the_interpreter() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = Both::new(dir.path(), 0);
    assert_eq!(both.create_list(""), Err("EmptyTitle".into()));
    let list = id(&both.create_list("L"));
    assert_eq!(both.create_list("L"), Err("Conflict".into()));
    assert_eq!(
        both.add_todo(list, "", Priority::Low, None),
        Err("EmptyTitle".into())
    );
    assert_eq!(
        both.add_todo(list ^ 1, "a", Priority::Low, None),
        Err("ListNotFound".into())
    );
}

/// `limit 500`: 500 open todos are complete, 501 are truncated.
#[test]
fn open_todos_is_truncated_after_500_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = Both::new(dir.path(), 0);
    let list = id(&both.create_list("L"));
    let other = id(&both.create_list("M"));
    for i in 0..500 {
        both.add_todo(list, &format!("t{i}"), Priority::Normal, None)
            .unwrap();
    }
    both.add_todo(other, "x", Priority::Normal, None).unwrap();
    let rows = both.open_todos(list);
    assert_eq!((rows.rows.len(), rows.truncated), (500, false));

    let last = id(&both.add_todo(list, "t500", Priority::Normal, None));
    let rows = both.open_todos(list);
    assert_eq!((rows.rows.len(), rows.truncated), (500, true));

    // Done todos do not count.
    both.set_done(last, true).unwrap();
    let rows = both.open_todos(list);
    assert_eq!((rows.rows.len(), rows.truncated), (500, false));
}

// ----- random sequences --------------------------------------------------------------

const TITLES: &[&str] = &["", "Milch", "Brot", "a\0", "ä", "Milch\0"];

/// A row picked from those created so far, or a key nobody handed out.
#[derive(Clone, Debug)]
enum Pick {
    Known(prop::sample::Index),
    Unknown(u64),
}

impl Pick {
    fn resolve(&self, known: &[u64]) -> u64 {
        match self {
            Pick::Known(i) if !known.is_empty() => known[i.index(known.len())],
            Pick::Known(_) => 0,
            Pick::Unknown(k) => *k,
        }
    }
}

#[derive(Clone, Debug)]
enum Step {
    CreateList(usize),
    AddTodo {
        list: Pick,
        title: usize,
        priority: Priority,
        due: Option<i64>,
    },
    SetDone {
        todo: Pick,
        done: bool,
    },
    OpenTodos(Pick),
    /// Moves the clock, also backwards.
    Clock(i64),
}

fn pick() -> impl Strategy<Value = Pick> {
    prop_oneof![
        6 => any::<prop::sample::Index>().prop_map(Pick::Known),
        1 => any::<u64>().prop_map(Pick::Unknown),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let priority = prop_oneof![
        Just(Priority::Low),
        Just(Priority::Normal),
        Just(Priority::High)
    ];
    prop_oneof![
        2 => (0..TITLES.len()).prop_map(Step::CreateList),
        4 => (pick(), 0..TITLES.len(), priority, any::<Option<i64>>()).prop_map(
            |(list, title, priority, due)| Step::AddTodo { list, title, priority, due }
        ),
        4 => (pick(), any::<bool>()).prop_map(|(todo, done)| Step::SetDone { todo, done }),
        2 => pick().prop_map(Step::OpenTodos),
        1 => prop_oneof![-1_000..1_000i64, Just(i64::MIN / 2), Just(i64::MAX / 2)]
            .prop_map(Step::Clock),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hand_functions_agree_with_the_interpreter(
        start in -1_000_000..1_000_000i64,
        steps in prop::collection::vec(step(), 1..30),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut both = Both::new(dir.path(), start);
        let (mut lists, mut todos) = (Vec::new(), Vec::new());
        for step in &steps {
            match step {
                Step::CreateList(t) => {
                    if let Ok(Some(Value::Id(id))) = both.create_list(TITLES[*t]) {
                        lists.push(id);
                    }
                }
                Step::AddTodo { list, title, priority, due } => {
                    let list = list.resolve(&lists);
                    if let Ok(Some(Value::Id(id))) =
                        both.add_todo(list, TITLES[*title], *priority, *due)
                    {
                        todos.push(id);
                    }
                }
                Step::SetDone { todo, done } => {
                    let _ = both.set_done(todo.resolve(&todos), *done);
                }
                Step::OpenTodos(list) => {
                    both.open_todos(list.resolve(&lists));
                }
                Step::Clock(delta) => both.clock.set(both.clock.get().saturating_add(*delta)),
            }
        }
    }
}

/// The comparison depends on both sides using the same permutation: a
/// store with other keys hands out other keys than the interpreter.
#[test]
fn a_different_permutation_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(0);
    let mut store = Store::open(
        dir.path(),
        MAP_SIZE,
        &SPEC,
        clock.clone(),
        IdKeys::Fixed(&|_| [0; 16]),
    )
    .unwrap();
    let db = Dbs::new(&store);
    let id = store.write(|w| create_list(w, &db, "L")).unwrap().unwrap();
    assert_ne!(id, StoreIds.id("lists", 1));
    assert_eq!(id, IdPermutation::new([0; 16]).id(1));
}
