//! SQLite in the same process (rusqlite with SQLite compiled in).
//!
//! Settings (ADR 0016): WAL, `synchronous = FULL` (durable like Mesa's
//! synchronous commit), a page cache of 64 MiB, so the whole data set fits
//! as it does in LMDB's memory map; one connection per client, statements
//! prepared once and cached.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, params};

use crate::{Backend, LIMIT, Page, Row};

/// The schema: the table `todos` of `todo.mesa` with its index `by_list`.
/// IDs are stored bit for bit as signed 64-bit integers. `created` is
/// strictly increasing (concept, section 3.4), so ordering by it alone is
/// the order of the index.
const SCHEMA: &str = "
CREATE TABLE todos (
  id       INTEGER PRIMARY KEY,
  list_id  INTEGER NOT NULL,
  title    TEXT    NOT NULL,
  done     INTEGER NOT NULL,
  priority INTEGER NOT NULL,
  due      INTEGER,
  created  INTEGER NOT NULL
);
-- As Mesa's `by_list` with `include(title, priority, due)` (ADR 0020).
-- SQLite has no INCLUDE: the fields follow as key columns, which does not
-- change the order (`created` is unique); `id` is the rowid, in every
-- index. `open_todos` uses it as a covering index.
CREATE INDEX todos_by_list ON todos (list_id, done, created, title, priority, due);
";

pub const GET_TODO: &str =
    "SELECT id, title, done, priority, due, created FROM todos WHERE id = ?1";
/// One row more than the limit, as Mesa reads one more to set `truncated`.
pub const OPEN_TODOS: &str = "SELECT id, title, done, priority, due, created FROM todos \
     WHERE list_id = ?1 AND done = 0 ORDER BY created LIMIT 501";

const PRAGMAS: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
PRAGMA cache_size = -65536;
";

fn err(e: rusqlite::Error) -> String {
    format!("SQLite: {e}")
}

/// Creates the database at `path` with `rows` (list and row) in the order
/// of creation.
pub fn create(path: &Path, rows: &[(u64, Row)]) -> Result<(), String> {
    let mut conn = Connection::open(path).map_err(err)?;
    conn.execute_batch(PRAGMAS).map_err(err)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    {
        let mut insert = tx
            .prepare(
                "INSERT INTO todos (id, list_id, title, done, priority, due, created) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .map_err(err)?;
        for (list, r) in rows {
            insert
                .execute(params![
                    r.id as i64,
                    *list as i64,
                    r.title,
                    r.done,
                    r.priority,
                    r.due,
                    r.created
                ])
                .map_err(err)?;
        }
    }
    tx.commit().map_err(err)?;
    conn.execute_batch("ANALYZE; PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(err)
}

/// All rows with their list, in the order of creation: the source for
/// PostgreSQL.
pub fn all_rows(path: &Path) -> Result<Vec<(u64, Row)>, String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(err)?;
    let mut stmt = conn
        .prepare(
            "SELECT list_id, id, title, done, priority, due, created FROM todos ORDER BY created",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)? as u64,
                Row {
                    id: r.get::<_, i64>(1)? as u64,
                    title: r.get(2)?,
                    done: r.get(3)?,
                    priority: r.get(4)?,
                    due: r.get(5)?,
                    created: r.get(6)?,
                },
            ))
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The version of the SQLite compiled in.
pub fn version() -> String {
    rusqlite::version().to_string()
}

/// One connection.
pub struct Sqlite(Connection);

impl Sqlite {
    pub fn open(path: &Path) -> Result<Sqlite, String> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(err)?;
        conn.execute_batch(PRAGMAS).map_err(err)?;
        // Prepared once; later calls take them from the cache.
        conn.prepare_cached(GET_TODO).map_err(err)?;
        conn.prepare_cached(OPEN_TODOS).map_err(err)?;
        Ok(Sqlite(conn))
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get::<_, i64>(0)? as u64,
        title: r.get(1)?,
        done: r.get(2)?,
        priority: r.get(3)?,
        due: r.get(4)?,
        created: r.get(5)?,
    })
}

impl Backend for Sqlite {
    fn get_todo(&mut self, id: u64) -> Result<Option<Row>, String> {
        let mut stmt = self.0.prepare_cached(GET_TODO).map_err(err)?;
        let mut rows = stmt.query([id as i64]).map_err(err)?;
        match rows.next().map_err(err)? {
            Some(r) => row(r).map(Some).map_err(err),
            None => Ok(None),
        }
    }

    fn open_todos(&mut self, list: u64) -> Result<Page, String> {
        let mut stmt = self.0.prepare_cached(OPEN_TODOS).map_err(err)?;
        let mut rows: Vec<Row> = stmt
            .query_map([list as i64], row)
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        let truncated = rows.len() > LIMIT;
        rows.truncate(LIMIT);
        Ok(Page { rows, truncated })
    }
}
