//! The database panel's commands. Detection and all the work with the
//! clients (mysql, psql, mongosh, redis-cli) live in `bento_db`, shared
//! by the desktop and whoever needs it later.

pub(crate) mod query;

pub(crate) mod mongo;
pub(crate) mod mysql;
pub(crate) mod postgres;
pub(crate) mod redis;

#[tauri::command]
pub fn db_inspect_env(container: String) -> Vec<String> {
    bento_db::db_inspect_env(container)
}

#[tauri::command]
pub fn db_check_ports(ports: Vec<u16>) -> Vec<u16> {
    bento_db::db_check_ports(ports)
}

/// A table's columns or a collection's fields (`bento_db::columns`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn db_columns(kind: String, container: String, host: String, port: u16, db: String, table: String, user: String, password: String) -> Result<Vec<String>, String> {
    let engine = bento_db::query::Engine::from_kind(&kind)?;
    bento_db::columns::list(engine, container, host, port, db, table, user, password)
}
