//! `todo-web`: the HTTP bridge of the TODO example (MVP concept, section
//! 4.4). It serves `index.html` and maps every route of the JSON API to
//! exactly one operation of the generated client. It listens on
//! 127.0.0.1 only and has no login.
//!
//! `todo-web [--port <n>] [--socket <pfad>]`

mod api;
mod http;
mod time;

use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::Arc;

use todo_client::TodoClient;

/// The page, built in: no files next to the binary.
const INDEX: &str = include_str!("../index.html");

const USAGE: &str = "\
Aufruf: todo-web [--port <n>] [--socket <pfad>]

Lauscht nur auf 127.0.0.1 und reicht jede Route an todo-server weiter.
  --port <n>        Port, Standard 8080; 0 wählt einen freien
  --socket <pfad>   Socket von todo-server, Standard ./run/todo.sock";

fn serve(mut conn: TcpStream, client: &TodoClient) {
    let response = match http::read_request(&mut conn) {
        Ok(req) => api::handle(client, INDEX, &req),
        Err(http::ReadError::Gone) => return,
        Err(http::ReadError::Bad(message)) => http::Response::json(
            400,
            &serde_json::json!({ "error": "BadRequest", "message": message }),
        ),
    };
    let _ = http::write_response(&mut conn, &response);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port: u16 = 8080;
    let mut socket = String::from("./run/todo.sock");
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let value = it.next();
        match (arg.as_str(), value) {
            ("-h" | "--help", _) => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            ("--port", Some(v)) => match v.parse() {
                Ok(p) => port = p,
                Err(_) => {
                    eprintln!("todo-web: `{v}` ist kein Port\n\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            ("--socket", Some(v)) => socket = v.clone(),
            _ => {
                eprintln!("todo-web: unbekanntes oder unvollständiges Argument `{arg}`\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("todo-web: 127.0.0.1:{port} lässt sich nicht binden: {e}");
            return ExitCode::from(1);
        }
    };
    let addr = listener.local_addr().expect("a bound address");
    // The first line names the address; tests read the port from it.
    println!("todo-web: http://{addr}/ (todo-server auf {socket})");
    let client = Arc::new(TodoClient::connect(&socket));
    for conn in listener.incoming() {
        let Ok(conn) = conn else { continue };
        let client = Arc::clone(&client);
        if let Err(e) = std::thread::Builder::new()
            .name("todo-web-conn".into())
            .spawn(move || serve(conn, &client))
        {
            eprintln!("todo-web: kein Thread für eine Verbindung: {e}");
        }
    }
    ExitCode::SUCCESS
}
