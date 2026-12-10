//! The columns of a table, or a collection's fields, for whoever offers them:
//! the panel's tree and the assistant that writes queries. The panel built
//! these statements itself, and escaped Mongo's JavaScript as if it were SQL.

use super::*;
use crate::query::{quote_value, Engine};

/// `name (type)` for a SQL table, the first document's fields for a Mongo
/// collection, nothing for Redis.
#[allow(clippy::too_many_arguments)]
pub fn list(engine: Engine, container: String, host: String, port: u16, db: String, table: String, user: String, password: String) -> Result<Vec<String>, String> {
    let data = match engine {
        Engine::Redis => return Ok(Vec::new()),
        Engine::Mongodb => return mongo::eval(&container, &host, port, &user, &password, &fields_script(&db, &table)).map(lines_of),
        Engine::Postgres => postgres::db_docker_pg_query(container, host, port, db, pg_query(&table), user, password)?,
        Engine::Mysql => {
            let sql = mysql_query(&db, &table);
            mysql::db_docker_mysql_query(container, host, port, db, sql, user, password)?
        }
    };
    let mut columns = Vec::new();
    for row in data.rows {
        let [name, kind, ..] = row.as_slice() else { continue };
        columns.push(format!("{name} ({kind})"));
    }
    Ok(columns)
}

/// `table` may carry its schema (`sales.orders`); without one it is `public`'s.
fn pg_query(table: &str) -> String {
    let (before, name) = table.rsplit_once('.').unwrap_or(("public", table));
    let schema = before.rsplit('.').next().unwrap_or(before);
    let (schema, name) = (quote_value(Engine::Postgres, schema), quote_value(Engine::Postgres, name));
    format!("SELECT column_name, data_type FROM information_schema.columns WHERE table_schema={schema} AND table_name={name} ORDER BY ordinal_position")
}

fn mysql_query(db: &str, table: &str) -> String {
    let (db, table) = (quote_value(Engine::Mysql, db), quote_value(Engine::Mysql, table));
    format!("SELECT COLUMN_NAME, DATA_TYPE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA={db} AND TABLE_NAME={table} ORDER BY ORDINAL_POSITION")
}

fn fields_script(db: &str, collection: &str) -> String {
    let (db, collection) = (mongo::mongo_escape(db), mongo::mongo_escape(collection));
    format!("Object.keys(db.getSiblingDB('{db}').getCollection('{collection}').findOne()||{{}}).join('\\n')")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_postgres_table_is_looked_up_in_its_schema_or_in_public() {
        assert_eq!(
            pg_query("sales.orders"),
            "SELECT column_name, data_type FROM information_schema.columns WHERE table_schema='sales' AND table_name='orders' ORDER BY ordinal_position"
        );
        assert!(pg_query("it's").contains("table_schema='public' AND table_name='it''s'"));
    }

    #[test]
    fn a_mysql_table_is_looked_up_in_its_database_escaped_as_mysql_does() {
        assert_eq!(
            mysql_query("app", r"a\'b"),
            r"SELECT COLUMN_NAME, DATA_TYPE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA='app' AND TABLE_NAME='a\\\'b' ORDER BY ORDINAL_POSITION"
        );
    }

    /// JavaScript has no doubled quote: `'a''b'` is a syntax error.
    #[test]
    fn a_mongo_name_is_escaped_as_javascript() {
        assert_eq!(
            fields_script("a'b", r"c\d"),
            r"Object.keys(db.getSiblingDB('a\'b').getCollection('c\\d').findOne()||{}).join('\n')"
        );
    }
}
