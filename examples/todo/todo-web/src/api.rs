//! The routes of the JSON API (MVP concept, section 4.4): each maps to
//! exactly one operation of the generated client.
//!
//! - IDs are strings of 16 hex digits, the text form of the client.
//! - Timestamps are RFC 3339 in UTC, `priority` is `"low"`, `"normal"` or
//!   `"high"`.
//! - Every write carries the header `Idempotency-Key` with a UUID, passed
//!   on as request ID. Without it: 400.
//! - Errors are `{"error": "<Code>", "message": "<deutsch>"}`.
//! - A broken connection to the server is retried once with the same
//!   request ID: that is safe, and it hides a restart of the server.

use serde_json::{Map, Value, json};
use todo_client::{
    Error, ErrorCode, ListRow, ListsId, Priority, RequestId, Rows, TodoClient, TodoRow, TodosId,
};

use crate::http::{Request, Response};
use crate::time;

/// An error response.
fn error(status: u16, code: &str, message: impl Into<String>) -> Response {
    Response::json(status, &json!({ "error": code, "message": message.into() }))
}

fn bad_request(message: impl Into<String>) -> Response {
    error(400, "BadRequest", message)
}

/// The German text of an abort.
fn abort_message(name: &str) -> &'static str {
    match name {
        "EmptyTitle" => "Der Titel darf nicht leer sein.",
        "NotFound" => "Nicht gefunden – vielleicht schon gelöscht.",
        "ListNotFound" => "Die Liste gibt es nicht.",
        "NotEmpty" => "Die Liste ist nicht leer. Lösche zuerst alle Aufgaben.",
        "Conflict" => "Eine Liste mit diesem Namen gibt es schon.",
        "ReferenceMissing" => "Ein Verweis zeigt ins Leere.",
        "ReferenceInUse" => "Darauf wird noch verwiesen.",
        _ => "Die Transaktion wurde abgebrochen.",
    }
}

/// The HTTP form of a failed call.
fn failure<A: std::fmt::Display>(e: Error<A>) -> Response {
    match e {
        Error::Abort(a) => {
            let name = a.to_string();
            let status = match name.as_str() {
                "NotFound" | "ListNotFound" => 404,
                "EmptyTitle" | "ReferenceMissing" => 422,
                "NotEmpty" | "Conflict" | "ReferenceInUse" => 409,
                _ => 500,
            };
            error(status, &name, abort_message(&name))
        }
        Error::Protocol {
            code: ErrorCode::RequestIdReused,
            message,
        } => error(409, "RequestIdReused", message),
        Error::Protocol {
            code: ErrorCode::BadPayload,
            message,
        } => error(400, "BadPayload", message),
        Error::Protocol { code, message } => error(500, code.name(), message),
        Error::UnknownAbort(code) => error(
            500,
            "UnknownAbort",
            format!("unbekannter Abbruch {code:#010x}; ist todo-web älter als der Server?"),
        ),
        Error::Io(e) => error(
            500,
            "Unavailable",
            format!("todo-server ist nicht erreichbar: {e}"),
        ),
        Error::BadResponse(m) => error(500, "BadResponse", format!("ungültige Antwort: {m}")),
    }
}

/// Runs a call; after a broken connection once more, with the same
/// request ID inside `f`.
fn call<T, A>(f: impl Fn() -> Result<T, Error<A>>) -> Result<T, Error<A>> {
    match f() {
        Err(Error::Io(_)) => f(),
        other => other,
    }
}

fn priority_name(p: Priority) -> &'static str {
    p.name()
}

fn list_json(r: &ListRow) -> Value {
    json!({ "id": r.id.to_string(), "title": r.title })
}

fn todo_json(t: &TodoRow) -> Value {
    json!({
        "id": t.id.to_string(),
        "title": t.title,
        "done": t.done,
        "priority": priority_name(t.priority),
        "due": t.due.map(time::format),
        "created": time::format(t.created),
    })
}

fn rows_json<T>(rows: &Rows<T>, f: impl Fn(&T) -> Value) -> Response {
    let list: Vec<Value> = rows.iter().map(f).collect();
    Response::json(200, &json!({ "rows": list, "truncated": rows.truncated() }))
}

fn created(id: impl std::fmt::Display) -> Response {
    Response::json(201, &json!({ "id": id.to_string() }))
}

/// The JSON object of a body with exactly the allowed fields.
fn body(req: &Request, allowed: &[&str]) -> Result<Map<String, Value>, Response> {
    let value: Value = serde_json::from_slice(&req.body)
        .map_err(|e| bad_request(format!("der Rumpf ist kein gültiges JSON: {e}")))?;
    let Value::Object(map) = value else {
        return Err(bad_request("der Rumpf muss ein JSON-Objekt sein"));
    };
    if let Some(k) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(bad_request(format!(
            "unbekanntes Feld `{k}`; erlaubt: {}",
            allowed.join(", ")
        )));
    }
    Ok(map)
}

fn string_field(map: &Map<String, Value>, name: &str) -> Result<String, Response> {
    match map.get(name) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(bad_request(format!("`{name}` muss eine Zeichenkette sein"))),
        None => Err(bad_request(format!("`{name}` fehlt"))),
    }
}

/// The request ID from `Idempotency-Key`.
fn request_id(req: &Request) -> Result<RequestId, Response> {
    let key = req
        .header("Idempotency-Key")
        .ok_or_else(|| bad_request("der Kopf Idempotency-Key mit einer UUID fehlt"))?;
    key.parse::<RequestId>()
        .map_err(|e| bad_request(format!("Idempotency-Key: {e}")))
}

/// Which operation a request names.
enum Route {
    Index,
    Lists,
    List(String),
    ListTodos(String),
    Todo(String),
}

fn route(path: &str) -> Option<Route> {
    let parts: Vec<&str> = path.split('/').collect();
    Some(match parts.as_slice() {
        ["", ""] | ["", "index.html"] => Route::Index,
        ["", "api", "lists"] => Route::Lists,
        ["", "api", "lists", id] => Route::List(id.to_string()),
        ["", "api", "lists", id, "todos"] => Route::ListTodos(id.to_string()),
        ["", "api", "todos", id] => Route::Todo(id.to_string()),
        _ => return None,
    })
}

/// Answers one request.
pub fn handle(client: &TodoClient, index: &'static str, req: &Request) -> Response {
    match respond(client, index, req) {
        Ok(r) | Err(r) => r,
    }
}

fn respond(client: &TodoClient, index: &'static str, req: &Request) -> Result<Response, Response> {
    let Some(route) = route(&req.path) else {
        return Err(error(
            404,
            "UnknownRoute",
            format!("keine Route {}", req.path),
        ));
    };
    let method = req.method.as_str();
    let not_allowed = || {
        error(
            405,
            "MethodNotAllowed",
            format!("{method} ist für {} nicht vorgesehen", req.path),
        )
    };
    // A path ID that does not read is a row that does not exist.
    let list_id = |s: &str, code: &str| {
        s.parse::<ListsId>()
            .map_err(|_| error(404, code, abort_message(code)))
    };
    let todo_id = |s: &str| {
        s.parse::<TodosId>()
            .map_err(|_| error(404, "NotFound", abort_message("NotFound")))
    };
    let writes = matches!(method, "POST" | "PATCH" | "DELETE");
    let rid = if writes { Some(request_id(req)?) } else { None };
    let rid = || rid.expect("a write has a request ID");

    match (route, method) {
        (Route::Index, "GET") => Ok(Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: index.as_bytes().to_vec(),
        }),
        (Route::Lists, "GET") => {
            let rows = call(|| client.all_lists()).map_err(failure)?;
            Ok(rows_json(&rows, list_json))
        }
        (Route::Lists, "POST") => {
            let map = body(req, &["title"])?;
            let title = string_field(&map, "title")?;
            let id = call(|| client.create_list(rid(), &title)).map_err(failure)?;
            Ok(created(id))
        }
        (Route::List(id), "DELETE") => {
            let list = list_id(&id, "NotFound")?;
            call(|| client.delete_list(rid(), list)).map_err(failure)?;
            Ok(Response::empty(204))
        }
        (Route::ListTodos(id), "GET") => {
            let list = list_id(&id, "NotFound")?;
            let rows = match req.param("filter") {
                Some("open") => call(|| client.open_todos(list)),
                Some("done") => call(|| client.done_todos(list)),
                Some("urgent") => call(|| client.urgent_todos(list)),
                _ => {
                    return Err(bad_request(
                        "`filter` fehlt; erlaubt sind open, done und urgent",
                    ));
                }
            }
            .map_err(failure)?;
            Ok(rows_json(&rows, todo_json))
        }
        (Route::ListTodos(id), "POST") => {
            let map = body(req, &["title", "priority", "due"])?;
            let title = string_field(&map, "title")?;
            let priority = match string_field(&map, "priority")?.as_str() {
                "low" => Priority::Low,
                "normal" => Priority::Normal,
                "high" => Priority::High,
                other => {
                    return Err(bad_request(format!(
                        "`priority` ist `{other}`; erlaubt sind low, normal und high"
                    )));
                }
            };
            let due = match map.get("due") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(time::parse(s).map_err(bad_request)?),
                Some(_) => {
                    return Err(bad_request(
                        "`due` muss eine Zeichenkette wie 2026-12-24T00:00:00Z oder null sein",
                    ));
                }
            };
            let list = list_id(&id, "ListNotFound")?;
            let id =
                call(|| client.add_todo(rid(), list, &title, priority, due)).map_err(failure)?;
            Ok(created(id))
        }
        (Route::Todo(id), "GET") => {
            let todo = todo_id(&id)?;
            match call(|| client.get_todo(todo)).map_err(failure)? {
                Some(t) => Ok(Response::json(200, &todo_json(&t))),
                None => Err(error(404, "NotFound", abort_message("NotFound"))),
            }
        }
        (Route::Todo(id), "PATCH") => {
            let map = body(req, &["done", "title"])?;
            let todo = todo_id(&id)?;
            match (map.get("done"), map.get("title")) {
                (Some(Value::Bool(done)), None) => {
                    call(|| client.set_done(rid(), todo, *done)).map_err(failure)?;
                }
                (None, Some(Value::String(title))) => {
                    call(|| client.rename_todo(rid(), todo, title)).map_err(failure)?;
                }
                (Some(_), Some(_)) | (None, None) => {
                    return Err(bad_request(
                        "genau eines der Felder `done` oder `title` ist nötig",
                    ));
                }
                _ => {
                    return Err(bad_request(
                        "`done` muss wahr oder falsch, `title` eine Zeichenkette sein",
                    ));
                }
            }
            Ok(Response::empty(204))
        }
        (Route::Todo(id), "DELETE") => {
            let todo = todo_id(&id)?;
            call(|| client.delete_todo(rid(), todo)).map_err(failure)?;
            Ok(Response::empty(204))
        }
        _ => Err(not_allowed()),
    }
}
