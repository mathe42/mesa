//! The write cases of `bench-load --write` (Schreibhypothese; ADR 0023):
//! `add_todo`, `set_done`, `rename_todo` and `delete_todo`, each call one
//! transaction with a synchronous commit, on Mesa and PostgreSQL.
//!
//! Every client works on its own todos ([`Work`]) and records what the
//! store must hold afterwards; [`verify`] reads it back. A difference is an
//! error, so a measurement never counts writes that did not happen.

use std::collections::HashMap;

/// A system under write load: one connection per client.
pub trait WriteBackend {
    /// Adds a todo to `list` with priority `normal` and no due date;
    /// returns its key.
    fn add_todo(&mut self, list: u64, title: &str) -> Result<u64, String>;
    fn set_done(&mut self, todo: u64, done: bool) -> Result<(), String>;
    fn rename_todo(&mut self, todo: u64, title: &str) -> Result<(), String>;
    fn delete_todo(&mut self, todo: u64) -> Result<(), String>;
    /// `done` and `title` of a todo, `None` if it does not exist.
    fn read_todo(&mut self, todo: u64) -> Result<Option<(bool, String)>, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteCase {
    AddTodo,
    SetDone,
    RenameTodo,
    DeleteTodo,
}

impl WriteCase {
    pub fn parse(s: &str) -> Result<WriteCase, String> {
        match s {
            "add_todo" => Ok(WriteCase::AddTodo),
            "set_done" => Ok(WriteCase::SetDone),
            "rename_todo" => Ok(WriteCase::RenameTodo),
            "delete_todo" => Ok(WriteCase::DeleteTodo),
            _ => Err(format!("unbekannter Schreibfall `{s}`")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            WriteCase::AddTodo => "add_todo",
            WriteCase::SetDone => "set_done",
            WriteCase::RenameTodo => "rename_todo",
            WriteCase::DeleteTodo => "delete_todo",
        }
    }
}

/// The title of every added todo.
pub const NEW_TITLE: &str = "Neue Aufgabe für morgen";

/// What a todo must look like after the load.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Expect {
    Done(bool),
    Title(String),
    Gone,
    /// Added by this client.
    Added,
}

/// What one client works on: its own todos (every `clients`-th, in its own
/// order) and the small lists, and what it changed.
pub struct Work<'a> {
    case: WriteCase,
    todos: Vec<u64>,
    lists: &'a [u64],
    done: HashMap<u64, bool>,
    next: usize,
    expect: HashMap<u64, Expect>,
}

impl<'a> Work<'a> {
    /// The work of client `c` of `clients`: its todos are the `c`-th of
    /// every `clients`, in an order of its own; `done` holds the state of
    /// every todo before the load.
    pub fn new(
        case: WriteCase,
        c: usize,
        clients: usize,
        todos: &[u64],
        lists: &'a [u64],
        done: &HashMap<u64, bool>,
    ) -> Work<'a> {
        let mine: Vec<u64> = todos.iter().copied().skip(c).step_by(clients).collect();
        Work {
            case,
            done: mine.iter().map(|t| (*t, done[t])).collect(),
            todos: crate::key_order(&mine, 0x5C41_0000 + c as u64),
            lists,
            next: c * 7,
            expect: HashMap::new(),
        }
    }

    /// One transaction; `false` when `delete_todo` has no todo left.
    pub fn call(&mut self, b: &mut dyn WriteBackend) -> Result<bool, String> {
        let i = self.next;
        self.next += 1;
        let todo = self.todos[i % self.todos.len()];
        let text = |e: String| format!("{}: {e}", self.case.name());
        match self.case {
            WriteCase::AddTodo => {
                let list = self.lists[i % self.lists.len()];
                let id = b.add_todo(list, NEW_TITLE).map_err(text)?;
                self.expect.insert(id, Expect::Added);
            }
            WriteCase::SetDone => {
                let d = self.done.entry(todo).or_default();
                *d = !*d;
                let d = *d;
                b.set_done(todo, d).map_err(text)?;
                self.expect.insert(todo, Expect::Done(d));
            }
            WriteCase::RenameTodo => {
                let title = format!("Umbenannt {i}");
                b.rename_todo(todo, &title).map_err(text)?;
                self.expect.insert(todo, Expect::Title(title));
            }
            WriteCase::DeleteTodo => {
                let Some(&todo) = self.todos.get(i) else {
                    return Ok(false);
                };
                b.delete_todo(todo).map_err(text)?;
                self.expect.insert(todo, Expect::Gone);
            }
        }
        Ok(true)
    }

    /// How many todos this client changed or added.
    pub fn changed(&self) -> usize {
        self.expect.len()
    }
}

/// Reads back every todo the clients changed or added; returns how many,
/// or the first difference.
pub fn verify(b: &mut dyn WriteBackend, works: &[Work<'_>]) -> Result<usize, String> {
    let mut n = 0;
    for w in works {
        for (&todo, expect) in &w.expect {
            let found = b.read_todo(todo)?;
            let ok = match (expect, &found) {
                (Expect::Gone, None) => true,
                (Expect::Added, Some((false, t))) => t == NEW_TITLE,
                (Expect::Done(d), Some((done, _))) => d == done,
                (Expect::Title(t), Some((_, title))) => t == title,
                _ => false,
            };
            if !ok {
                return Err(format!(
                    "{}: Aufgabe {todo:#x} sollte {expect:?} sein, gefunden {found:?}",
                    w.case.name()
                ));
            }
            n += 1;
        }
    }
    Ok(n)
}
