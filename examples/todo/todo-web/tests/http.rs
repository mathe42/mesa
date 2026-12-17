//! `todo-web` between a small HTTP client and the real `todo-server` from
//! `mesa build examples/todo`: every route, status codes, IDs as strings,
//! the time format, error bodies, and the replay protection with
//! `Idempotency-Key`, also across a restart of the server while
//! `todo-web` keeps running.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use todo_client::TodoClient;

fn todo_server_exe() -> PathBuf {
    let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/debug")
        .join(format!("todo-server{}", std::env::consts::EXE_SUFFIX));
    assert!(
        exe.is_file(),
        "{} fehlt; zuerst `mesa build examples/todo`",
        exe.display()
    );
    exe
}

/// A child process, killed when the guard is dropped, also when a test
/// fails.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts `todo-server` on `<dir>/t.sock` and waits until it answers.
fn start_server(dir: &Path) -> Process {
    let socket = dir.join("t.sock");
    let child = Command::new(todo_server_exe())
        .arg("--socket")
        .arg(&socket)
        .arg("--data-dir")
        .arg(dir.join("data"))
        .arg("--map-size")
        .arg("64MiB")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("todo-server starts");
    let mut p = Process(child);
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = p.0.try_wait() {
            panic!("todo-server endete beim Start: {status}");
        }
        if TodoClient::connect(&socket).all_lists().is_ok() {
            return p;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "todo-server lauscht nicht"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Starts `todo-web` on a free port; returns the guard and the address.
fn start_web(dir: &Path) -> (Process, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_todo-web"))
        .arg("--port")
        .arg("0")
        .arg("--socket")
        .arg(dir.join("t.sock"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("todo-web starts");
    let stdout = child.stdout.take().unwrap();
    let p = Process(child);
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    let addr = line
        .split("http://")
        .nth(1)
        .and_then(|r| r.split('/').next())
        .unwrap_or_else(|| panic!("keine Adresse in {line:?}"))
        .to_string();
    (p, addr)
}

/// A response: status, content type and body.
struct Reply {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("kein JSON ({e}): {}", String::from_utf8_lossy(&self.body)))
    }

    fn error(&self) -> String {
        self.json()["error"].as_str().unwrap().to_string()
    }
}

/// One HTTP request over its own connection.
fn request(addr: &str, method: &str, path: &str, key: Option<&str>, body: Option<&str>) -> Reply {
    let mut conn = TcpStream::connect(addr).unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    if let Some(k) = key {
        head.push_str(&format!("Idempotency-Key: {k}\r\n"));
    }
    let body = body.unwrap_or("");
    if !body.is_empty() {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes()).unwrap();
    conn.write_all(body.as_bytes()).unwrap();
    let mut raw = Vec::new();
    conn.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response head");
    let head = String::from_utf8(raw[..split].to_vec()).unwrap();
    let status = head[9..12].parse().unwrap();
    let content_type = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Type: "))
        .unwrap_or("")
        .to_string();
    Reply {
        status,
        content_type,
        body: raw[split + 4..].to_vec(),
    }
}

/// A fresh UUID for `Idempotency-Key`, as the browser makes one.
fn key(n: u32) -> String {
    format!("0190c2a4-7b1e-4c3d-8e5f-{n:012x}")
}

struct Api {
    addr: String,
    n: std::cell::Cell<u32>,
}

impl Api {
    fn get(&self, path: &str) -> Reply {
        request(&self.addr, "GET", path, None, None)
    }

    /// A write with a new key.
    fn write(&self, method: &str, path: &str, body: Value) -> Reply {
        self.n.set(self.n.get() + 1);
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        request(
            &self.addr,
            method,
            path,
            Some(&key(self.n.get())),
            Some(&body),
        )
    }
}

fn is_id(v: &Value) -> String {
    let s = v
        .as_str()
        .unwrap_or_else(|| panic!("die ID ist ein String: {v}"));
    assert_eq!(s.len(), 16);
    assert!(s.bytes().all(|b| b.is_ascii_hexdigit()));
    s.to_string()
}

#[test]
fn every_route_maps_to_its_operation() {
    let dir = tempfile::tempdir().unwrap();
    let _server = start_server(dir.path());
    let (_web, addr) = start_web(dir.path());
    let api = Api { addr, n: 0.into() };

    // The page.
    let page = api.get("/");
    assert_eq!(page.status, 200);
    assert_eq!(page.content_type, "text/html; charset=utf-8");
    let file = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("index.html")).unwrap();
    assert_eq!(page.body, file);
    assert_eq!(api.get("/index.html").body, file);

    let r = api.get("/api/lists");
    assert_eq!(
        (r.status, r.json()),
        (200, json!({"rows": [], "truncated": false}))
    );
    let r = api.write("POST", "/api/lists", json!({"title": "Einkauf"}));
    assert_eq!(r.status, 201);
    let list = is_id(&r.json()["id"]);
    assert_eq!(
        api.get("/api/lists").json(),
        json!({"rows": [{"id": list, "title": "Einkauf"}], "truncated": false})
    );

    let todos = format!("/api/lists/{list}/todos");
    let r = api.write(
        "POST",
        &todos,
        json!({"title": "Milch", "priority": "high", "due": "2026-12-24T00:00:00Z"}),
    );
    assert_eq!(r.status, 201);
    let milk = is_id(&r.json()["id"]);
    let r = api.write(
        "POST",
        &todos,
        json!({"title": "Brot", "priority": "low", "due": null}),
    );
    let bread = is_id(&r.json()["id"]);
    let r = api.write(
        "POST",
        &todos,
        json!({"title": "Salz", "priority": "normal"}),
    );
    assert_eq!(r.status, 201);
    let salt = is_id(&r.json()["id"]);

    let open = api.get(&format!("{todos}?filter=open")).json();
    assert_eq!(open["truncated"], false);
    let rows = open["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["id"], milk);
    assert_eq!(rows[0]["title"], "Milch");
    assert_eq!(rows[0]["done"], false);
    assert_eq!(rows[0]["priority"], "high");
    assert_eq!(rows[0]["due"], "2026-12-24T00:00:00Z");
    let created = rows[0]["created"].as_str().unwrap();
    assert!(created.ends_with('Z') && created.len() >= 20, "{created}");
    assert_eq!(rows[1]["due"], Value::Null);
    assert_eq!(rows[1]["priority"], "low");

    let urgent = api.get(&format!("{todos}?filter=urgent")).json();
    assert_eq!(urgent["rows"].as_array().unwrap().len(), 1);

    let one = api.get(&format!("/api/todos/{milk}"));
    assert_eq!((one.status, &one.json()), (200, &rows[0]));

    assert_eq!(
        api.write(
            "PATCH",
            &format!("/api/todos/{milk}"),
            json!({"done": true})
        )
        .status,
        204
    );
    let done = api.get(&format!("{todos}?filter=done")).json();
    assert_eq!(done["rows"][0]["id"], milk);
    assert_eq!(done["rows"][0]["done"], true);
    assert_eq!(
        api.write(
            "PATCH",
            &format!("/api/todos/{bread}"),
            json!({"title": "Vollkornbrot"})
        )
        .status,
        204
    );
    assert_eq!(
        api.get(&format!("/api/todos/{bread}")).json()["title"],
        "Vollkornbrot"
    );

    let r = api.write("DELETE", &format!("/api/lists/{list}"), Value::Null);
    assert_eq!((r.status, r.error()), (409, "NotEmpty".into()));
    assert!(r.json()["message"].as_str().unwrap().contains("nicht leer"));
    for t in [&milk, &bread, &salt] {
        let r = api.write("DELETE", &format!("/api/todos/{t}"), Value::Null);
        assert_eq!((r.status, r.body.len()), (204, 0));
    }
    let r = api.get(&format!("/api/todos/{milk}"));
    assert_eq!((r.status, r.error()), (404, "NotFound".into()));
    assert_eq!(
        api.write("DELETE", &format!("/api/lists/{list}"), Value::Null)
            .status,
        204
    );
    assert_eq!(api.get("/api/lists").json()["rows"], json!([]));
}

#[test]
fn errors_have_their_status_codes() {
    let dir = tempfile::tempdir().unwrap();
    let _server = start_server(dir.path());
    let (_web, addr) = start_web(dir.path());
    let api = Api { addr, n: 0.into() };
    let list = is_id(
        &api.write("POST", "/api/lists", json!({"title": "A"}))
            .json()["id"],
    );
    let todos = format!("/api/lists/{list}/todos");
    let unknown = "0123456789abcdef";

    let cases: Vec<(Reply, u16, &str)> = vec![
        (
            api.write("POST", "/api/lists", json!({"title": ""})),
            422,
            "EmptyTitle",
        ),
        (
            api.write("POST", "/api/lists", json!({"title": "A"})),
            409,
            "Conflict",
        ),
        (
            api.write(
                "POST",
                &format!("/api/lists/{unknown}/todos"),
                json!({"title": "x", "priority": "low"}),
            ),
            404,
            "ListNotFound",
        ),
        (
            api.write(
                "POST",
                "/api/lists/zz/todos",
                json!({"title": "x", "priority": "low"}),
            ),
            404,
            "ListNotFound",
        ),
        (
            api.write(
                "PATCH",
                &format!("/api/todos/{unknown}"),
                json!({"done": true}),
            ),
            404,
            "NotFound",
        ),
        (
            api.write(
                "PATCH",
                &format!("/api/todos/{unknown}"),
                json!({"title": ""}),
            ),
            422,
            "EmptyTitle",
        ),
        (
            api.write("DELETE", &format!("/api/todos/{unknown}"), Value::Null),
            404,
            "NotFound",
        ),
        (
            api.write("DELETE", &format!("/api/lists/{unknown}"), Value::Null),
            404,
            "NotFound",
        ),
        (
            api.write(
                "POST",
                &todos,
                json!({"title": "ä".repeat(101), "priority": "low"}),
            ),
            400,
            "BadPayload",
        ),
        (
            api.write("POST", &todos, json!({"title": "x"})),
            400,
            "BadRequest",
        ),
        (
            api.write("POST", &todos, json!({"title": "x", "priority": "urgent"})),
            400,
            "BadRequest",
        ),
        (
            api.write(
                "POST",
                &todos,
                json!({"title": "x", "priority": "low", "due": "2026-12-24"}),
            ),
            400,
            "BadRequest",
        ),
        (
            api.write(
                "POST",
                &todos,
                json!({"title": "x", "priority": "low", "color": 1}),
            ),
            400,
            "BadRequest",
        ),
        (
            api.write("POST", "/api/lists", json!([1])),
            400,
            "BadRequest",
        ),
        (
            api.write(
                "PATCH",
                &format!("/api/todos/{unknown}"),
                json!({"done": true, "title": "x"}),
            ),
            400,
            "BadRequest",
        ),
        (
            api.write("PATCH", &format!("/api/todos/{unknown}"), json!({})),
            400,
            "BadRequest",
        ),
        (
            api.write(
                "PATCH",
                &format!("/api/todos/{unknown}"),
                json!({"done": "ja"}),
            ),
            400,
            "BadRequest",
        ),
        (api.get(&todos), 400, "BadRequest"),
        (api.get(&format!("{todos}?filter=all")), 400, "BadRequest"),
        (api.get("/api/nothing"), 404, "UnknownRoute"),
        (api.get("/api/todos/zz"), 404, "NotFound"),
        (
            api.write("PUT", "/api/lists", json!({"title": "x"})),
            405,
            "MethodNotAllowed",
        ),
        (
            api.get(&format!("/api/lists/{list}")),
            405,
            "MethodNotAllowed",
        ),
    ];
    for (i, (reply, status, code)) in cases.into_iter().enumerate() {
        assert_eq!(
            (reply.status, reply.error()),
            (status, code.to_string()),
            "Fall {i}: {}",
            String::from_utf8_lossy(&reply.body)
        );
        assert!(reply.json()["message"].is_string(), "Fall {i}");
    }
    let r = api.write(
        "POST",
        &todos,
        json!({"title": "ä".repeat(101), "priority": "low"}),
    );
    assert!(
        r.json()["message"]
            .as_str()
            .unwrap()
            .contains("erlaubt sind 200"),
        "{}",
        r.json()
    );
    // Not JSON at all.
    let r = request(
        &api.addr,
        "POST",
        "/api/lists",
        Some(&key(999)),
        Some("{title"),
    );
    assert_eq!((r.status, r.error()), (400, "BadRequest".into()));
    assert_eq!(
        api.get(&format!("{todos}?filter=open")).json()["rows"],
        json!([])
    );
}

#[test]
fn idempotency_key_gives_one_effect_also_across_a_server_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start_server(dir.path());
    let (_web, addr) = start_web(dir.path());
    let api = Api {
        addr: addr.clone(),
        n: 0.into(),
    };
    let list = is_id(
        &api.write("POST", "/api/lists", json!({"title": "Einkauf"}))
            .json()["id"],
    );
    let todos = format!("/api/lists/{list}/todos");
    let milk = json!({"title": "Milch", "priority": "normal"}).to_string();

    // Without, with an invalid and with the nil key: 400, nothing runs.
    for k in [
        None,
        Some("keine-uuid"),
        Some("00000000-0000-0000-0000-000000000000"),
    ] {
        let r = request(&addr, "POST", &todos, k, Some(&milk));
        assert_eq!((r.status, r.error()), (400, "BadRequest".into()), "{k:?}");
        assert!(
            r.json()["message"]
                .as_str()
                .unwrap()
                .contains("Idempotency-Key")
        );
    }
    let r = request(&addr, "DELETE", &format!("/api/lists/{list}"), None, None);
    assert_eq!(r.status, 400);
    assert_eq!(
        api.get(&format!("{todos}?filter=open")).json()["rows"],
        json!([])
    );

    let k = "0190c2a4-7b1e-4c3d-8e5f-aaaaaaaaaaaa";
    let first = request(&addr, "POST", &todos, Some(k), Some(&milk));
    assert_eq!(first.status, 201);
    let again = request(&addr, "POST", &todos, Some(k), Some(&milk));
    assert_eq!((again.status, again.json()), (201, first.json()));

    // Restart the server; todo-web keeps its old, now broken connection
    // and must recover without an error.
    drop(server);
    server = start_server(dir.path());
    let after = request(&addr, "POST", &todos, Some(k), Some(&milk));
    assert_eq!(
        (after.status, after.json()),
        (201, first.json()),
        "{}",
        String::from_utf8_lossy(&after.body)
    );
    let open = api.get(&format!("{todos}?filter=open")).json();
    assert_eq!(
        open["rows"].as_array().unwrap().len(),
        1,
        "genau eine Aufgabe"
    );

    // The same key for another call: 409, nothing runs.
    let other = json!({"title": "Hafermilch", "priority": "normal"}).to_string();
    let r = request(&addr, "POST", &todos, Some(k), Some(&other));
    assert_eq!((r.status, r.error()), (409, "RequestIdReused".into()));
    let r = request(
        &addr,
        "DELETE",
        &format!("/api/lists/{list}"),
        Some(k),
        None,
    );
    assert_eq!((r.status, r.error()), (409, "RequestIdReused".into()));
    assert_eq!(
        api.get(&format!("{todos}?filter=open")).json()["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // An abort is stored too: the same answer again.
    let gone = "/api/todos/0123456789abcdef";
    let k2 = "0190c2a4-7b1e-4c3d-8e5f-bbbbbbbbbbbb";
    let a = request(&addr, "DELETE", gone, Some(k2), None);
    let b = request(&addr, "DELETE", gone, Some(k2), None);
    assert_eq!((a.status, a.json()), (404, b.json()));

    // Without the server: 500 Unavailable.
    drop(server);
    let r = api.get("/api/lists");
    assert_eq!((r.status, r.error()), (500, "Unavailable".into()));
}
