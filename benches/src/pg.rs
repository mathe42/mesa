//! PostgreSQL over a Unix socket with prepared statements (crate
//! `postgres`, synchronous).
//!
//! The same table and index as SQLite, with the settings of the server
//! unchanged (ADR 0016). For the cross-check with `pgbench`, which cannot
//! produce the 64-bit IDs itself, the tables `bench_keys_*` number the keys;
//! [`PgKeyed`] runs exactly the statements of the `pgbench` scripts, so the
//! difference between the Rust client and libpq can be read off.

use postgres::{Client, NoTls, Statement};

use crate::data::Prepared;
use crate::{Backend, LIMIT, Page, Row};

const SCHEMA: &str = "
DROP TABLE IF EXISTS todos, bench_meta, bench_keys_todo, bench_keys_small, bench_keys_large;
CREATE TABLE todos (
  id       bigint   PRIMARY KEY,
  list_id  bigint   NOT NULL,
  title    text     NOT NULL,
  done     boolean  NOT NULL,
  priority smallint NOT NULL,
  due      bigint,
  created  bigint   NOT NULL
);
-- As Mesa's `by_list` with `include(title, priority, due)` (ADR 0020):
-- `open_todos` reads the index only (Index Only Scan after VACUUM).
CREATE INDEX todos_by_list ON todos (list_id, done, created) INCLUDE (id, title, priority, due);
CREATE TABLE bench_keys_todo  (n integer PRIMARY KEY, id bigint NOT NULL);
CREATE TABLE bench_keys_small (n integer PRIMARY KEY, id bigint NOT NULL);
CREATE TABLE bench_keys_large (n integer PRIMARY KEY, id bigint NOT NULL);
CREATE TABLE bench_meta (stamp text NOT NULL);
";

const COLUMNS: &str = "id, title, done, priority, due, created";

pub fn get_todo_sql() -> String {
    format!("SELECT {COLUMNS} FROM todos WHERE id = $1")
}

/// One row more than the limit, as Mesa reads one more to set `truncated`.
pub fn open_todos_sql() -> String {
    format!(
        "SELECT {COLUMNS} FROM todos WHERE list_id = $1 AND done = false \
         ORDER BY created LIMIT 501"
    )
}

/// The statements of the `pgbench` scripts: the key comes from
/// `bench_keys_<table>` by its number.
pub fn get_todo_keyed_sql() -> String {
    format!(
        "SELECT {COLUMNS} FROM todos \
         WHERE id = (SELECT id FROM bench_keys_todo WHERE n = $1)"
    )
}

pub fn open_todos_keyed_sql(keys: &str) -> String {
    format!(
        "SELECT {COLUMNS} FROM todos \
         WHERE list_id = (SELECT id FROM bench_keys_{keys} WHERE n = $1) AND done = false \
         ORDER BY created LIMIT 501"
    )
}

fn err(e: postgres::Error) -> String {
    // The server's own message; `Display` says only "db error".
    match e.as_db_error() {
        Some(db) => format!("PostgreSQL: {}: {}", db.code().code(), db.message()),
        None => format!("PostgreSQL: {e}"),
    }
}

pub fn connect(conninfo: &str) -> Result<Client, String> {
    Client::connect(conninfo, NoTls).map_err(|e| format!("PostgreSQL ({conninfo}): {e}"))
}

/// `SELECT version()`.
pub fn version(client: &mut Client) -> Result<String, String> {
    let row = client.query_one("SELECT version()", &[]).map_err(err)?;
    Ok(row.get(0))
}

/// The plans of both statements for one key each (`EXPLAIN ANALYZE`).
pub fn explain(client: &mut Client, todo: u64, list: u64) -> Result<String, String> {
    let mut out = String::new();
    for (sql, key) in [(get_todo_sql(), todo), (open_todos_sql(), list)] {
        let explain = format!("EXPLAIN (ANALYZE, COSTS OFF, TIMING OFF) {sql}");
        out.push_str(&sql);
        out.push('\n');
        for row in client.query(&explain, &[&(key as i64)]).map_err(err)? {
            out.push_str("  ");
            out.push_str(row.get::<_, &str>(0));
            out.push('\n');
        }
    }
    Ok(out)
}

/// Loads the rows of `data` unless the database already holds this data
/// set; then `VACUUM ANALYZE`.
pub fn load(client: &mut Client, data: &Prepared) -> Result<(), String> {
    let stamp = data.spec.stamp();
    let current: Option<String> = client
        // Fails while the table does not exist yet.
        .query_opt("SELECT stamp FROM bench_meta", &[])
        .ok()
        .flatten()
        .map(|r| r.get(0));
    if current.as_deref() == Some(stamp.as_str()) {
        eprintln!("bench: PostgreSQL hat den Datensatz schon");
        return Ok(());
    }
    let rows = data.rows()?;
    let mut tx = client.transaction().map_err(err)?;
    tx.batch_execute(SCHEMA).map_err(err)?;
    let insert = tx
        .prepare(
            "INSERT INTO todos (id, list_id, title, done, priority, due, created) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .map_err(err)?;
    for (list, r) in &rows {
        tx.execute(
            &insert,
            &[
                &(r.id as i64),
                &(*list as i64),
                &r.title,
                &r.done,
                &i16::from(r.priority),
                &r.due,
                &r.created,
            ],
        )
        .map_err(err)?;
    }
    for (table, keys) in [
        ("todo", &data.keys.todos),
        ("small", &data.keys.small),
        ("large", &data.keys.large),
    ] {
        let insert = tx
            .prepare(&format!(
                "INSERT INTO bench_keys_{table} (n, id) VALUES ($1, $2)"
            ))
            .map_err(err)?;
        for (n, &id) in keys.iter().enumerate() {
            tx.execute(&insert, &[&(n as i32 + 1), &(id as i64)])
                .map_err(err)?;
        }
    }
    tx.execute("INSERT INTO bench_meta (stamp) VALUES ($1)", &[&stamp])
        .map_err(err)?;
    tx.commit().map_err(err)?;
    client
        .batch_execute("VACUUM ANALYZE todos, bench_keys_todo, bench_keys_small, bench_keys_large")
        .map_err(err)?;
    eprintln!("bench: PostgreSQL geladen ({} Aufgaben)", rows.len());
    Ok(())
}

fn row(r: &postgres::Row) -> Row {
    Row {
        id: r.get::<_, i64>(0) as u64,
        title: r.get(1),
        done: r.get(2),
        priority: r.get::<_, i16>(3) as u8,
        due: r.get(4),
        created: r.get(5),
    }
}

fn page(rows: Vec<postgres::Row>) -> Page {
    let truncated = rows.len() > LIMIT;
    Page {
        rows: rows.iter().take(LIMIT).map(row).collect(),
        truncated,
    }
}

/// One connection with both statements prepared.
pub struct Pg {
    client: Client,
    get: Statement,
    open: Statement,
}

impl Pg {
    pub fn connect(conninfo: &str) -> Result<Pg, String> {
        let mut client = connect(conninfo)?;
        let get = client.prepare(&get_todo_sql()).map_err(err)?;
        let open = client.prepare(&open_todos_sql()).map_err(err)?;
        Ok(Pg { client, get, open })
    }
}

impl Backend for Pg {
    fn get_todo(&mut self, id: u64) -> Result<Option<Row>, String> {
        let r = self
            .client
            .query_opt(&self.get, &[&(id as i64)])
            .map_err(err)?;
        Ok(r.as_ref().map(row))
    }

    fn open_todos(&mut self, list: u64) -> Result<Page, String> {
        let rows = self
            .client
            .query(&self.open, &[&(list as i64)])
            .map_err(err)?;
        Ok(page(rows))
    }

    fn server_pid(&mut self) -> Option<u32> {
        let r = self.client.query_one("SELECT pg_backend_pid()", &[]).ok()?;
        u32::try_from(r.get::<_, i32>(0)).ok()
    }
}

/// Like [`Pg`], but the key is the number in `bench_keys_*`, exactly as in
/// the `pgbench` scripts. `open_todos` reads the list from `keys`
/// (`small` or `large`).
pub struct PgKeyed {
    client: Client,
    get: Statement,
    open: Statement,
}

impl PgKeyed {
    pub fn connect(conninfo: &str, keys: &str) -> Result<PgKeyed, String> {
        let mut client = connect(conninfo)?;
        let get = client.prepare(&get_todo_keyed_sql()).map_err(err)?;
        let open = client.prepare(&open_todos_keyed_sql(keys)).map_err(err)?;
        Ok(PgKeyed { client, get, open })
    }
}

impl Backend for PgKeyed {
    fn get_todo(&mut self, n: u64) -> Result<Option<Row>, String> {
        let r = self
            .client
            .query_opt(&self.get, &[&(n as i32)])
            .map_err(err)?;
        Ok(r.as_ref().map(row))
    }

    fn open_todos(&mut self, n: u64) -> Result<Page, String> {
        let rows = self.client.query(&self.open, &[&(n as i32)]).map_err(err)?;
        Ok(page(rows))
    }

    fn server_pid(&mut self) -> Option<u32> {
        let r = self.client.query_one("SELECT pg_backend_pid()", &[]).ok()?;
        u32::try_from(r.get::<_, i32>(0)).ok()
    }
}

/// Prepares a write measurement (`bench-load --write`): `todos_w`, a fresh
/// copy of `todos` with the same key and index, and the sequence
/// `todos_w_id` for the keys of `add_todo`; then `VACUUM ANALYZE` and a
/// checkpoint, so the measurement starts without pending writes.
pub fn prepare_write(conninfo: &str) -> Result<(), String> {
    let mut client = connect(conninfo)?;
    client
        .batch_execute(
            "DROP TABLE IF EXISTS todos_w; DROP SEQUENCE IF EXISTS todos_w_id; \
             CREATE TABLE todos_w (LIKE todos INCLUDING ALL); \
             INSERT INTO todos_w SELECT * FROM todos; \
             CREATE SEQUENCE todos_w_id",
        )
        .map_err(err)?;
    // Each outside a transaction block.
    client
        .batch_execute("VACUUM ANALYZE todos_w")
        .map_err(err)?;
    client.batch_execute("CHECKPOINT").map_err(err)?;
    Ok(())
}

/// `SHOW` of a setting, for the record of a measurement.
pub fn setting(client: &mut Client, name: &str) -> Result<String, String> {
    let row = client
        .query_one(&format!("SHOW {name}"), &[])
        .map_err(err)?;
    Ok(row.get(0))
}

/// PostgreSQL under write load: one connection with the statements of the
/// four cases prepared, `synchronous_commit = on`; every statement is a
/// transaction of its own and must touch exactly one row.
pub struct PgWriter {
    client: Client,
    add: Statement,
    set_done: Statement,
    rename: Statement,
    delete: Statement,
    read: Statement,
}

impl PgWriter {
    pub fn connect(conninfo: &str) -> Result<PgWriter, String> {
        let mut client = connect(conninfo)?;
        client
            .batch_execute("SET synchronous_commit = on")
            .map_err(err)?;
        let mut p = |sql: &str| client.prepare(sql).map_err(err);
        let add = p(
            "INSERT INTO todos_w (id, list_id, title, done, priority, due, created) \
             VALUES (nextval('todos_w_id'), $1, $2, false, 1, NULL, $3) RETURNING id",
        )?;
        let set_done = p("UPDATE todos_w SET done = $2 WHERE id = $1")?;
        let rename = p("UPDATE todos_w SET title = $2 WHERE id = $1")?;
        let delete = p("DELETE FROM todos_w WHERE id = $1")?;
        let read = p("SELECT done, title FROM todos_w WHERE id = $1")?;
        Ok(PgWriter {
            client,
            add,
            set_done,
            rename,
            delete,
            read,
        })
    }
}

fn one_row(n: u64) -> Result<(), String> {
    if n == 1 {
        Ok(())
    } else {
        Err(format!("PostgreSQL: {n} Zeilen statt einer geändert"))
    }
}

fn micros_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as i64)
}

impl crate::write::WriteBackend for PgWriter {
    fn add_todo(&mut self, list: u64, title: &str) -> Result<u64, String> {
        let row = self
            .client
            .query_one(&self.add, &[&(list as i64), &title, &micros_now()])
            .map_err(err)?;
        Ok(row.get::<_, i64>(0) as u64)
    }

    fn set_done(&mut self, todo: u64, done: bool) -> Result<(), String> {
        one_row(
            self.client
                .execute(&self.set_done, &[&(todo as i64), &done])
                .map_err(err)?,
        )
    }

    fn rename_todo(&mut self, todo: u64, title: &str) -> Result<(), String> {
        one_row(
            self.client
                .execute(&self.rename, &[&(todo as i64), &title])
                .map_err(err)?,
        )
    }

    fn delete_todo(&mut self, todo: u64) -> Result<(), String> {
        one_row(
            self.client
                .execute(&self.delete, &[&(todo as i64)])
                .map_err(err)?,
        )
    }

    fn read_todo(&mut self, todo: u64) -> Result<Option<(bool, String)>, String> {
        let r = self
            .client
            .query_opt(&self.read, &[&(todo as i64)])
            .map_err(err)?;
        Ok(r.map(|r| (r.get(0), r.get(1))))
    }
}
