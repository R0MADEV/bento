//! The database panel's commands. Detection and all the work with the
//! clients (mysql, psql, mongosh, redis-cli) live in `bento_db`, shared
//! by the desktop and whoever needs it later.

use bento_db::detect::{Access, Kind, Server};

pub(crate) mod query;

pub(crate) mod mongo;
pub(crate) mod mysql;
pub(crate) mod postgres;
pub(crate) mod redis;

/// The database servers there are, in Docker and on this machine. Off the
/// window's thread: it waits for docker and for each port.
#[tauri::command(async)]
pub fn db_servers() -> Vec<Server> {
    bento_db::detect::servers()
}

/// How to enter one of them.
#[tauri::command(async)]
pub fn db_access(kind: Kind, container: String) -> Access {
    bento_db::detect::access(kind, &container)
}

/// A table's columns or a collection's fields (`bento_db::columns`).
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn db_columns(kind: String, container: String, host: String, port: u16, db: String, table: String, user: String, password: String) -> Result<Vec<String>, String> {
    let engine = bento_db::query::Engine::from_kind(&kind)?;
    bento_db::columns::list(engine, container, host, port, db, table, user, password)
}
