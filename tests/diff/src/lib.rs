//! The harness of the differential test: random sequences of TODO calls,
//! run through the generated client against the generated server and
//! against the reference interpreter `mesa-ref`, with the same clock and
//! the same `auto` permutation. Every result must be equal.
//!
//! Level 1 (`tests/inproc.rs`) calls the server's dispatcher in the same
//! process; level 2 (`tests/socket.rs`) goes over the real socket to a
//! server process.

pub mod compat;
pub mod crash;
pub mod group;

use std::io;
use std::path::{Path, PathBuf};

use mesa_client::Exchange;
use mesa_clock::ManualClock;
use mesa_codec::ids::IdPermutation;
use mesa_ir::lir::{Module, Value};
use mesa_proto::frame::ErrorCode;
use mesa_ref::{CallError, IdScheme, Interpreter, QueryResult, Record};
use mesa_runtime::Dispatcher;
use proptest::prelude::*;
use todo_client::{Error, ListRow, ListsId, Priority, RequestId, TodoClient, TodoRow, TodosId};

/// The root of the Mesa repository.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The golden L-IR of the TODO app; `mesa explain --json` is checked
/// against it.
pub fn module() -> Module {
    let path = repo_root().join("tests/lir/todo.lir.json");
    let text = std::fs::read_to_string(&path).expect("tests/lir/todo.lir.json");
    Module::from_json(&text).expect("the golden L-IR loads")
}

/// The fixed permutation key of a table.
pub fn key_of(table: &str) -> [u8; 16] {
    let mut k = [0xA5; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

/// The store's permutation, as the interpreter takes it.
pub struct StoreIds;

impl IdScheme for StoreIds {
    fn id(&self, table: &str, counter: u64) -> u64 {
        IdPermutation::new(key_of(table)).id(counter)
    }
}

pub const MAP_SIZE: usize = 64 << 20;

/// Creates an empty store with the fixed permutation keys; a server
/// started on `dir` later reads them from the catalog.
pub fn create_store(dir: &Path, clock: ManualClock) -> mesa_runtime::Store<ManualClock> {
    mesa_runtime::Store::open(
        dir,
        MAP_SIZE,
        &<todo_server::Server as mesa_runtime::Service>::SPEC,
        clock,
        mesa_runtime::IdKeys::Fixed(&key_of),
    )
    .expect("the store opens")
}

/// The server in the same process: frames go straight to the dispatcher.
pub struct InProcess(pub Dispatcher<todo_server::Server>);

thread_local! {
    /// The request and response frames of calls in this thread, used again
    /// for every call (ADR 0021).
    static FRAMES: std::cell::RefCell<(Vec<u8>, Vec<u8>)> = const {
        std::cell::RefCell::new((Vec::new(), Vec::new()))
    };
}

impl Exchange for InProcess {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        FRAMES.with(|frames| {
            let (req, out) = &mut *frames.borrow_mut();
            req.clear();
            request(req)?;
            self.0.exchange_into(req, out);
            if out.is_empty() {
                Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "keine Antwort",
                ))
            } else {
                Ok(response(out))
            }
        })
    }
}

// ----- calls ------------------------------------------------------------------

/// A key argument: one handed out earlier (by position) or any number.
#[derive(Clone, Debug)]
pub enum Key {
    Known(usize),
    Unknown(u64),
}

#[derive(Clone, Debug)]
pub enum Call {
    CreateList(String),
    AddTodo(Key, String, u8, Option<i64>),
    SetDone(Key, bool),
    RenameTodo(Key, String),
    DeleteTodo(Key),
    DeleteList(Key),
}

#[derive(Clone, Debug)]
pub enum Query {
    AllLists,
    OpenTodos(Key),
    DoneTodos(Key),
    UrgentTodos(Key),
    GetTodo(Key),
}

#[derive(Clone, Debug)]
pub enum Step {
    Txn(Call),
    Query(Query),
    /// The same transaction again, with its request ID and arguments.
    Repeat(usize),
    /// The request ID of an earlier transaction with another call.
    Reuse(usize),
    /// Sets the clock (level 1 only); may go backwards.
    Clock(i64),
}

/// A transaction result in common terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok(Option<Value>),
    Abort(String),
    /// Arguments refused before running (`BadPayload`, `TooLong`).
    Invalid,
    /// `RequestIdReused`.
    Reused,
}

fn priority(n: u8) -> Priority {
    match n % 3 {
        0 => Priority::Low,
        1 => Priority::Normal,
        _ => Priority::High,
    }
}

fn str_value(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn ts_opt(t: Option<i64>) -> Value {
    t.map_or(Value::None, |t| Value::Some(Box::new(Value::Timestamp(t))))
}

fn enum_value(p: Priority) -> Value {
    Value::Enum {
        name: "Priority".into(),
        variant: p.name().into(),
    }
}

fn list_record(r: &ListRow) -> Record {
    Record {
        name: "ListRow".into(),
        fields: vec![
            ("id".into(), Value::Id(r.id.0)),
            ("title".into(), str_value(&r.title)),
        ],
    }
}

fn todo_record(r: &TodoRow) -> Record {
    Record {
        name: "TodoRow".into(),
        fields: vec![
            ("id".into(), Value::Id(r.id.0)),
            ("title".into(), str_value(&r.title)),
            ("done".into(), Value::Bool(r.done)),
            ("priority".into(), enum_value(r.priority)),
            ("due".into(), ts_opt(r.due)),
            ("created".into(), Value::Timestamp(r.created)),
        ],
    }
}

/// Maps a client error to an outcome; anything but an abort or an
/// expected refusal fails the test.
fn client_err<A: std::fmt::Display + std::fmt::Debug>(e: Error<A>) -> Outcome {
    match e {
        Error::Abort(a) => Outcome::Abort(a.to_string()),
        Error::Protocol {
            code: ErrorCode::BadPayload,
            ..
        } => Outcome::Invalid,
        Error::Protocol {
            code: ErrorCode::RequestIdReused,
            ..
        } => Outcome::Reused,
        other => panic!("unerwarteter Fehler des Servers: {other}"),
    }
}

fn client_txn<T, A: std::fmt::Display + std::fmt::Debug>(
    r: Result<T, Error<A>>,
    value: impl FnOnce(T) -> Option<Value>,
) -> Outcome {
    match r {
        Ok(v) => Outcome::Ok(value(v)),
        Err(e) => client_err(e),
    }
}

/// Both sides and what they handed out so far.
pub struct Run<E: Exchange> {
    pub client: TodoClient<E>,
    pub interp: Interpreter<ManualClock, StoreIds>,
    pub clock: ManualClock,
    lists: Vec<u64>,
    todos: Vec<u64>,
    /// Every fresh transaction: request ID, resolved call, outcome.
    history: Vec<(RequestId, Resolved, Outcome)>,
    pub log: Vec<String>,
}

impl<E: Exchange> Run<E> {
    pub fn new(client: TodoClient<E>, clock: ManualClock) -> Self {
        Run {
            client,
            interp: Interpreter::new(module(), clock.clone(), StoreIds),
            clock,
            lists: Vec::new(),
            todos: Vec::new(),
            history: Vec::new(),
            log: Vec::new(),
        }
    }

    fn key(&self, k: &Key, of: &[u64]) -> u64 {
        match k {
            Key::Known(i) if !of.is_empty() => of[i % of.len()],
            Key::Known(i) => *i as u64,
            Key::Unknown(v) => *v,
        }
    }

    fn list(&self, k: &Key) -> u64 {
        self.key(k, &self.lists)
    }

    fn todo(&self, k: &Key) -> u64 {
        self.key(k, &self.todos)
    }

    /// The call with its keys resolved, for both sides.
    fn resolve(&self, c: &Call) -> Resolved {
        match c {
            Call::CreateList(t) => Resolved::CreateList(t.clone()),
            Call::AddTodo(l, t, p, d) => {
                Resolved::AddTodo(self.list(l), t.clone(), priority(*p), *d)
            }
            Call::SetDone(k, d) => Resolved::SetDone(self.todo(k), *d),
            Call::RenameTodo(k, t) => Resolved::RenameTodo(self.todo(k), t.clone()),
            Call::DeleteTodo(k) => Resolved::DeleteTodo(self.todo(k)),
            Call::DeleteList(k) => Resolved::DeleteList(self.list(k)),
        }
    }

    fn reference(&mut self, r: &Resolved) -> Outcome {
        let (op, args) = r.reference();
        match self.interp.txn(op, &args) {
            Ok(Ok(v)) => Outcome::Ok(v),
            Ok(Err(a)) => Outcome::Abort(a.name().to_string()),
            Err(CallError::TooLong { .. }) => Outcome::Invalid,
            Err(e) => panic!("{op}: {e}"),
        }
    }

    fn generated(&self, rid: RequestId, r: &Resolved) -> Outcome {
        generated(&self.client, rid, r)
    }

    /// Runs one step on both sides; panics with the log on a difference.
    pub fn step(&mut self, step: &Step) {
        self.log.push(format!("{step:?}"));
        match step {
            Step::Txn(call) => {
                let r = self.resolve(call);
                let rid = RequestId::new();
                let expected = self.reference(&r);
                let got = self.generated(rid, &r);
                self.check(&got, &expected, &format!("{r:?}"));
                if let Outcome::Ok(Some(Value::Id(id))) = got {
                    match &r {
                        Resolved::CreateList(_) => self.lists.push(id),
                        _ => self.todos.push(id),
                    }
                }
                self.history.push((rid, r, got));
            }
            Step::Repeat(i) if !self.history.is_empty() => {
                let (rid, r, first) = self.history[i % self.history.len()].clone();
                let got = self.generated(rid, &r);
                self.check(&got, &first, &format!("Wiederholung von {r:?}"));
            }
            Step::Reuse(i) if !self.history.is_empty() => {
                let (rid, _, first) = self.history[i % self.history.len()].clone();
                if first == Outcome::Invalid {
                    // Refused arguments leave no entry; the ID is free.
                    return;
                }
                let r = Resolved::CreateList("§ anderer Aufruf §".into());
                let got = self.generated(rid, &r);
                self.check(&got, &Outcome::Reused, "Vorgangs-ID mit anderem Aufruf");
            }
            Step::Repeat(_) | Step::Reuse(_) => {}
            Step::Clock(t) => self.clock.set(*t),
            Step::Query(q) => self.query(q),
        }
    }

    fn check(&self, got: &Outcome, expected: &Outcome, what: &str) {
        assert_eq!(
            got,
            expected,
            "{what}: Server und Referenz weichen ab\nFolge:\n  {}",
            self.log.join("\n  ")
        );
    }

    fn query(&mut self, q: &Query) {
        let c = &self.client;
        let (op, args, got) = match q {
            Query::AllLists => {
                let rows = c.all_lists().expect("all_lists");
                let got = QueryResult::Many {
                    rows: rows.iter().map(list_record).collect(),
                    truncated: rows.truncated(),
                };
                ("all_lists", vec![], got)
            }
            Query::OpenTodos(k) | Query::DoneTodos(k) | Query::UrgentTodos(k) => {
                let list = self.list(k);
                let (op, rows) = match q {
                    Query::OpenTodos(_) => ("open_todos", c.open_todos(ListsId(list))),
                    Query::DoneTodos(_) => ("done_todos", c.done_todos(ListsId(list))),
                    _ => ("urgent_todos", c.urgent_todos(ListsId(list))),
                };
                let rows = rows.expect(op);
                let got = QueryResult::Many {
                    rows: rows.iter().map(todo_record).collect(),
                    truncated: rows.truncated(),
                };
                (op, vec![Value::Id(list)], got)
            }
            Query::GetTodo(k) => {
                let todo = self.todo(k);
                let row = c.get_todo(TodosId(todo)).expect("get_todo");
                let got = QueryResult::One(row.as_ref().map(todo_record));
                ("get_todo", vec![Value::Id(todo)], got)
            }
        };
        let expected = self.interp.query(op, &args).expect(op);
        assert_eq!(
            got,
            expected,
            "{op}({args:?}): Server und Referenz weichen ab\nFolge:\n  {}",
            self.log.join("\n  ")
        );
    }
}

/// A transaction through the generated client of one thread.
fn generated<E: Exchange>(c: &TodoClient<E>, rid: RequestId, r: &Resolved) -> Outcome {
    let id = |v: u64| Some(Value::Id(v));
    match r {
        Resolved::CreateList(t) => client_txn(c.create_list(rid, t), |k: ListsId| id(k.0)),
        Resolved::AddTodo(l, t, p, d) => client_txn(
            c.add_todo(rid, ListsId(*l), t, *p, *d),
            |k: TodosId| id(k.0),
        ),
        Resolved::SetDone(k, d) => client_txn(c.set_done(rid, TodosId(*k), *d), |()| None),
        Resolved::RenameTodo(k, t) => client_txn(c.rename_todo(rid, TodosId(*k), t), |()| None),
        Resolved::DeleteTodo(k) => client_txn(c.delete_todo(rid, TodosId(*k)), |()| None),
        Resolved::DeleteList(k) => client_txn(c.delete_list(rid, ListsId(*k)), |()| None),
    }
}

/// A call with its keys resolved.
#[derive(Clone, Debug)]
enum Resolved {
    CreateList(String),
    AddTodo(u64, String, Priority, Option<i64>),
    SetDone(u64, bool),
    RenameTodo(u64, String),
    DeleteTodo(u64),
    DeleteList(u64),
}

impl Resolved {
    fn reference(&self) -> (&'static str, Vec<Value>) {
        match self {
            Resolved::CreateList(t) => ("create_list", vec![str_value(t)]),
            Resolved::AddTodo(l, t, p, d) => (
                "add_todo",
                vec![Value::Id(*l), str_value(t), enum_value(*p), ts_opt(*d)],
            ),
            Resolved::SetDone(k, d) => ("set_done", vec![Value::Id(*k), Value::Bool(*d)]),
            Resolved::RenameTodo(k, t) => ("rename_todo", vec![Value::Id(*k), str_value(t)]),
            Resolved::DeleteTodo(k) => ("delete_todo", vec![Value::Id(*k)]),
            Resolved::DeleteList(k) => ("delete_list", vec![Value::Id(*k)]),
        }
    }
}

// ----- strategies -------------------------------------------------------------

fn title() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just(String::new()),
        4 => prop::sample::select(vec!["a", "b", "Einkauf", "Arbeit", "ü"]).prop_map(String::from),
        2 => "[a-c]{1,3}",
        1 => Just("x".repeat(80)),
        1 => Just("x".repeat(81)),
        1 => Just("ü".repeat(40)),
        1 => Just("ü".repeat(41)),
        1 => Just("y".repeat(200)),
        1 => Just("y".repeat(201)),
    ]
}

fn key() -> impl Strategy<Value = Key> {
    prop_oneof![
        8 => (0usize..64).prop_map(Key::Known),
        1 => any::<u64>().prop_map(Key::Unknown),
    ]
}

fn call() -> impl Strategy<Value = Call> {
    prop_oneof![
        3 => title().prop_map(Call::CreateList),
        6 => (key(), title(), 0u8..3, prop::option::of(-5i64..5)).prop_map(|(l, t, p, d)| {
            Call::AddTodo(l, t, p, d.map(|d| d * 1_000_000))
        }),
        3 => (key(), any::<bool>()).prop_map(|(k, d)| Call::SetDone(k, d)),
        2 => (key(), title()).prop_map(|(k, t)| Call::RenameTodo(k, t)),
        2 => key().prop_map(Call::DeleteTodo),
        2 => key().prop_map(Call::DeleteList),
    ]
}

fn query() -> impl Strategy<Value = Query> {
    prop_oneof![
        Just(Query::AllLists),
        key().prop_map(Query::OpenTodos),
        key().prop_map(Query::DoneTodos),
        key().prop_map(Query::UrgentTodos),
        key().prop_map(Query::GetTodo),
    ]
}

/// One step; `clock` adds steps that set the clock, also backwards.
pub fn step(clock: bool) -> BoxedStrategy<Step> {
    let base = prop_oneof![
        12 => call().prop_map(Step::Txn),
        6 => query().prop_map(Step::Query),
        2 => any::<usize>().prop_map(Step::Repeat),
        1 => any::<usize>().prop_map(Step::Reuse),
    ];
    if clock {
        prop_oneof![
            20 => base,
            1 => (-3i64..10).prop_map(|t| Step::Clock(1_700_000_000_000_000 + t * 1_000_000)),
        ]
        .boxed()
    } else {
        base.boxed()
    }
}
