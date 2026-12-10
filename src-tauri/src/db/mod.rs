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
