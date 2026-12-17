//! `todo`: the command line of the TODO example (MVP concept, section
//! 4.3). It uses nothing but the generated client.
//!
//! Every write command carries a request ID. Without `--request-id` it is
//! new; with it, repeating a command has no second effect and prints the
//! stored result. If the connection breaks during a write, `todo` prints
//! the command to repeat with the same ID.

mod date;

use std::fmt::Display;
use std::io::ErrorKind;
use std::process::ExitCode;

use todo_client::{
    AddTodoAbort, CreateListAbort, DeleteListAbort, DeleteTodoAbort, Error, ErrorCode, ListsId,
    Priority, RenameTodoAbort, RequestId, Rows, SetDoneAbort, TodoClient, TodoRow, TodosId,
};

const USAGE: &str = "\
Aufruf: todo [--socket <pfad>] [--request-id <uuid>] <befehl> …

Befehle:
  lists                                  alle Listen
  new-list <titel>                       Liste anlegen; gibt ihre ID aus
  add <liste> <titel> [--prio low|normal|high] [--due JJJJ-MM-TT]
                                         Aufgabe anlegen; gibt ihre ID aus
  ls <liste> [--done | --urgent]         offene, erledigte oder dringende Aufgaben
  done <aufgabe>  |  undo <aufgabe>      als erledigt oder wieder offen markieren
  rename <aufgabe> <titel>               Aufgabe umbenennen
  rm <aufgabe>    |  rm-list <liste>     Aufgabe oder leere Liste löschen

<liste> ist die ID einer Liste (16 Hexziffern) oder ihr genauer Titel,
<aufgabe> die ID einer Aufgabe. --due ist ein Tag in UTC.

Optionen:
  --socket <pfad>       Socket des Servers, Standard ./run/todo.sock
  --request-id <uuid>   Vorgangs-ID eines Schreibbefehls. Derselbe Befehl mit
                        derselben ID wirkt nur einmal und liefert dieselbe
                        Antwort. Ohne die Option erzeugt todo eine neue.";

/// How `todo` ends when it fails.
enum Failure {
    /// Wrong use: exit code 2, with the usage.
    Usage(String),
    /// The command failed: exit code 1.
    Failed(String),
}

fn usage(message: impl Into<String>) -> Failure {
    Failure::Usage(message.into())
}

/// The command line after parsing.
struct Command {
    socket: String,
    request_id: Option<RequestId>,
    name: String,
    args: Vec<String>,
    prio: Option<Priority>,
    due: Option<i64>,
    done: bool,
    urgent: bool,
    /// The arguments without `--request-id`, to repeat the command.
    repeat: Vec<String>,
}

fn parse(argv: &[String]) -> Result<Option<Command>, Failure> {
    let mut cmd = Command {
        socket: "./run/todo.sock".into(),
        request_id: None,
        name: String::new(),
        args: Vec::new(),
        prio: None,
        due: None,
        done: false,
        urgent: false,
        repeat: Vec::new(),
    };
    let mut positional = Vec::new();
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| usage(format!("`{arg}` braucht einen Wert")))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--socket" => {
                cmd.socket = value()?;
                cmd.repeat.extend([arg.clone(), cmd.socket.clone()]);
            }
            "--request-id" => {
                let v = value()?;
                cmd.request_id = Some(v.parse().map_err(usage)?);
            }
            "--prio" => {
                let v = value()?;
                cmd.prio = Some(match v.as_str() {
                    "low" => Priority::Low,
                    "normal" => Priority::Normal,
                    "high" => Priority::High,
                    _ => {
                        return Err(usage(format!(
                            "`--prio {v}`: erlaubt sind low, normal und high"
                        )));
                    }
                });
                cmd.repeat.extend([arg.clone(), v]);
            }
            "--due" => {
                let v = value()?;
                cmd.due = Some(date::parse_date(&v).map_err(usage)?);
                cmd.repeat.extend([arg.clone(), v]);
            }
            "--done" => {
                cmd.done = true;
                cmd.repeat.push(arg.clone());
            }
            "--urgent" => {
                cmd.urgent = true;
                cmd.repeat.push(arg.clone());
            }
            s if s.starts_with("--") => return Err(usage(format!("unbekannte Option `{s}`"))),
            _ => {
                positional.push(arg.clone());
                cmd.repeat.push(arg.clone());
            }
        }
    }
    let Some((name, args)) = positional.split_first() else {
        return Ok(None);
    };
    cmd.name = name.clone();
    cmd.args = args.to_vec();

    let arity = match name.as_str() {
        "lists" => 0,
        "new-list" | "ls" | "done" | "undo" | "rm" | "rm-list" => 1,
        "add" | "rename" => 2,
        other => return Err(usage(format!("unbekannter Befehl `{other}`"))),
    };
    if cmd.args.len() != arity {
        return Err(usage(format!(
            "`{name}` braucht {arity} Argument{}, nicht {}",
            if arity == 1 { "" } else { "e" },
            cmd.args.len()
        )));
    }
    if name != "add" && (cmd.prio.is_some() || cmd.due.is_some()) {
        return Err(usage("`--prio` und `--due` gehören zu `add`"));
    }
    if name != "ls" && (cmd.done || cmd.urgent) {
        return Err(usage("`--done` und `--urgent` gehören zu `ls`"));
    }
    if cmd.done && cmd.urgent {
        return Err(usage("`--done` und `--urgent` schließen sich aus"));
    }
    if matches!(name.as_str(), "lists" | "ls") && cmd.request_id.is_some() {
        return Err(usage(
            "`--request-id` gehört zu Schreibbefehlen, nicht zu `lists` und `ls`",
        ));
    }
    Ok(Some(cmd))
}

/// Text for a command line argument: quoted if it needs to be.
fn shell_word(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_./:".contains(c))
    {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('"', "\\\""))
    }
}

impl Command {
    /// A message for a failed call. `abort` describes the declared aborts.
    fn failure<A>(
        &self,
        rid: Option<RequestId>,
        e: Error<A>,
        abort: impl Fn(A) -> String,
    ) -> Failure {
        let text = match e {
            Error::Abort(a) => abort(a),
            Error::UnknownAbort(code) => format!(
                "der Server meldet einen unbekannten Abbruch {code:#010x}; \
                 ist todo älter als der Server?"
            ),
            Error::Protocol {
                code: ErrorCode::RequestIdReused,
                ..
            } => format!(
                "die Vorgangs-ID {} wurde schon für einen anderen Aufruf benutzt",
                rid.unwrap_or_default()
            ),
            Error::Protocol { code, message } => format!("der Server lehnt ab ({code}): {message}"),
            Error::Io(e)
                if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) =>
            {
                format!("kein Server auf {} ({e}); läuft todo-server?", self.socket)
            }
            Error::Io(e) => match rid {
                Some(rid) => {
                    let words: Vec<String> = self.repeat.iter().map(|w| shell_word(w)).collect();
                    format!(
                        "die Verbindung zum Server ist abgerissen ({e}). Ob der Befehl gewirkt hat, \
                         ist unbekannt. Wiederhole ihn ohne zweite Wirkung mit:\n  \
                         todo --request-id {rid} {}",
                        words.join(" ")
                    )
                }
                None => format!("die Verbindung zum Server ist abgerissen: {e}"),
            },
            Error::BadResponse(m) => format!("ungültige Antwort des Servers: {m}"),
        };
        Failure::Failed(text)
    }

    fn list(&self, client: &TodoClient, arg: &str) -> Result<ListsId, Failure> {
        if arg.len() == 16
            && let Ok(id) = arg.parse::<ListsId>()
        {
            return Ok(id);
        }
        let lists = client
            .all_lists()
            .map_err(|e| self.failure(None, e, |a| match a {}))?;
        if let Some(l) = lists.iter().find(|l| l.title == arg) {
            return Ok(l.id);
        }
        let more = if lists.truncated() {
            "; es gibt mehr Listen, als todo durchsucht – gib die ID an"
        } else {
            ""
        };
        Err(Failure::Failed(format!(
            "eine Liste „{arg}“ gibt es nicht{more}"
        )))
    }

    fn todo(&self, arg: &str) -> Result<TodosId, Failure> {
        arg.parse::<TodosId>()
            .map_err(|_| usage(format!("`{arg}` ist keine Aufgaben-ID (16 Hexziffern)")))
    }

    fn run(&self) -> Result<(), Failure> {
        let client = TodoClient::connect(&self.socket);
        // Not `unwrap_or_default`: the default request ID is all zeros, the ID
        // of a query.
        let rid = match self.request_id {
            Some(rid) => rid,
            None => RequestId::new(),
        };
        let a = &self.args;
        let no_list = |id: &dyn Display| format!("die Liste {id} gibt es nicht");
        let no_todo = |id: &dyn Display| format!("die Aufgabe {id} gibt es nicht");
        match self.name.as_str() {
            "lists" => {
                let lists = client
                    .all_lists()
                    .map_err(|e| self.failure(None, e, |a| match a {}))?;
                if lists.is_empty() {
                    println!("Keine Listen.");
                }
                for l in lists.iter() {
                    println!("{}  {}", l.id, l.title);
                }
                more(&lists);
            }
            "new-list" => {
                let id = client.create_list(rid, &a[0]).map_err(|e| {
                    self.failure(Some(rid), e, |x| match x {
                        CreateListAbort::EmptyTitle => empty_title(),
                        CreateListAbort::Conflict => {
                            format!("eine Liste „{}“ gibt es schon", a[0])
                        }
                        other => builtin(other),
                    })
                })?;
                println!("{id}");
            }
            "add" => {
                let list = self.list(&client, &a[0])?;
                let prio = self.prio.unwrap_or(Priority::Normal);
                let id = client
                    .add_todo(rid, list, &a[1], prio, self.due)
                    .map_err(|e| {
                        self.failure(Some(rid), e, |x| match x {
                            AddTodoAbort::EmptyTitle => empty_title(),
                            AddTodoAbort::ListNotFound => no_list(&list),
                            other => builtin(other),
                        })
                    })?;
                println!("{id}");
            }
            "ls" => {
                let list = self.list(&client, &a[0])?;
                let (rows, empty) = if self.done {
                    (client.done_todos(list), "Noch nichts erledigt.")
                } else if self.urgent {
                    (client.urgent_todos(list), "Keine dringenden Aufgaben.")
                } else {
                    (client.open_todos(list), "Keine offenen Aufgaben.")
                };
                let rows = rows.map_err(|e| self.failure(None, e, |a| match a {}))?;
                if rows.is_empty() {
                    println!("{empty}");
                }
                for t in rows.iter() {
                    println!("{}", todo_line(t));
                }
                more(&rows);
            }
            "done" | "undo" => {
                let todo = self.todo(&a[0])?;
                client
                    .set_done(rid, todo, self.name == "done")
                    .map_err(|e| {
                        self.failure(Some(rid), e, |x| match x {
                            SetDoneAbort::NotFound => no_todo(&todo),
                            other => builtin(other),
                        })
                    })?;
            }
            "rename" => {
                let todo = self.todo(&a[0])?;
                client.rename_todo(rid, todo, &a[1]).map_err(|e| {
                    self.failure(Some(rid), e, |x| match x {
                        RenameTodoAbort::EmptyTitle => empty_title(),
                        RenameTodoAbort::NotFound => no_todo(&todo),
                        other => builtin(other),
                    })
                })?;
            }
            "rm" => {
                let todo = self.todo(&a[0])?;
                client.delete_todo(rid, todo).map_err(|e| {
                    self.failure(Some(rid), e, |x| match x {
                        DeleteTodoAbort::NotFound => no_todo(&todo),
                        other => builtin(other),
                    })
                })?;
            }
            "rm-list" => {
                let list = self.list(&client, &a[0])?;
                client.delete_list(rid, list).map_err(|e| {
                    self.failure(Some(rid), e, |x| match x {
                        DeleteListAbort::NotFound => no_list(&list),
                        DeleteListAbort::NotEmpty => {
                            "die Liste ist nicht leer; lösche zuerst ihre Aufgaben".into()
                        }
                        other => builtin(other),
                    })
                })?;
            }
            _ => unreachable!("checked in parse"),
        }
        Ok(())
    }
}

fn empty_title() -> String {
    "der Titel darf nicht leer sein".into()
}

/// The built-in aborts the TODO app never triggers in a way a user can
/// fix (`Conflict` only for `create_list`, references are checked by the
/// transactions themselves).
fn builtin(abort: impl Display) -> String {
    format!("der Server bricht ab: {abort}")
}

fn more<T>(rows: &Rows<T>) {
    if rows.truncated() {
        println!("… weitere Einträge");
    }
}

fn todo_line(t: &TodoRow) -> String {
    let prio = match t.priority {
        Priority::Low => "niedrig",
        Priority::Normal => "normal",
        Priority::High => "hoch",
    };
    let due = t.due.map_or_else(|| "-".to_string(), date::format_due);
    format!(
        "{}  {}  {prio:<7}  {due:<10}  {}",
        t.id,
        if t.done { "[x]" } else { "[ ]" },
        t.title
    )
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let result = match parse(&argv) {
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Some(cmd)) => cmd.run(),
        Err(f) => Err(f),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(m)) => {
            eprintln!("todo: {m}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Failed(m)) => {
            eprintln!("todo: {m}");
            ExitCode::from(1)
        }
    }
}
