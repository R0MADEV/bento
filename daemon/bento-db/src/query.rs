//! The SQL the panel shows and runs: how each name is quoted on each engine,
//! the sample and relationship queries, the JOIN path between tables and the
//! safety LIMIT. It used to live in TypeScript, with its own quoting rules: two
//! implementations of the same escaping is exactly what we don't want to
//! have.

use serde::{Deserialize, Serialize};

use crate::ForeignKey;

/// At most how many rows a SELECT without its own bound returns.
pub const DEFAULT_ROW_LIMIT: u32 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Mysql,
    Postgres,
    Mongodb,
    Redis,
}

impl Engine {
    pub fn from_kind(kind: &str) -> Result<Engine, String> {
        match kind {
            "mysql" | "mariadb" => Ok(Engine::Mysql),
            "postgres" => Ok(Engine::Postgres),
            "mongodb" => Ok(Engine::Mongodb),
            "redis" => Ok(Engine::Redis),
            other => Err(format!("motor desconocido: {other}")),
        }
    }

    fn is_pg(self) -> bool {
        self == Engine::Postgres
    }
}

/// Names come from the engine's own catalog, but they end up concatenated into
/// a statement: if any carries a quote or a semicolon, the query is not
/// built.
fn check(name: &str) -> Result<(), String> {
    let is_safe = !name.is_empty()
        && name.len() <= 128
        && !name.contains(['`', '\'', '"', '\\', '\n', '\r', ';']);
    if is_safe {
        return Ok(());
    }
    Err(format!("nombre inválido: {name}"))
}

/// A column, quoted the way each engine writes it.
pub fn ident(engine: Engine, name: &str) -> Result<String, String> {
    check(name)?;
    Ok(match engine.is_pg() {
        true => format!("\"{name}\""),
        false => format!("`{name}`"),
    })
}

/// A table. Postgres quotes each part separately so the dot stays outside the
/// quotes (`"schema"."table"`, never `"schema.table"`).
pub fn table_ident(engine: Engine, name: &str) -> Result<String, String> {
    check(name)?;
    if !engine.is_pg() {
        return Ok(format!("`{name}`"));
    }
    Ok(name
        .split('.')
        .map(|part| format!("\"{part}\""))
        .collect::<Vec<_>>()
        .join("."))
}

/// The table as the engine addresses it: MySQL qualifies it with the database,
/// Postgres with its own schema if the name carries one.
pub fn qualified_table(engine: Engine, db: &str, table: &str) -> Result<String, String> {
    if engine.is_pg() {
        return table_ident(engine, table);
    }
    check(db)?;
    check(table)?;
    Ok(format!("`{db}`.`{table}`"))
}

/// A literal. Postgres doubles the single quote; MySQL escapes with a backslash,
/// and the backslash before the quote so the quote stays escaped.
pub fn quote_value(engine: Engine, value: &str) -> String {
    if engine.is_pg() {
        return format!("'{}'", value.replace('\'', "''"));
    }
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The query the editor is filled with when a table is clicked.
pub fn example_query(engine: Engine, name: &str) -> Result<String, String> {
    check(name)?;
    Ok(match engine {
        Engine::Mongodb => format!("db.{name}.find().limit(20).toArray()"),
        Engine::Redis => format!("GET {name}"),
        _ => format!("SELECT * FROM {} LIMIT 100", table_ident(engine, name)?),
    })
}

/// A table with everything hanging off its foreign keys.
pub fn relation_query(
    engine: Engine,
    table: &str,
    foreign_keys: &[ForeignKey],
) -> Result<String, String> {
    check(table)?;
    if engine == Engine::Mongodb {
        let mut stages = Vec::new();
        for fk in foreign_keys {
            check(&fk.ref_table)?;
            check(&fk.column)?;
            stages.push(format!(
                "  {{ $lookup: {{ from: \"{}\", localField: \"{}\", foreignField: \"_id\", as: \"{}\" }} }}",
                fk.ref_table, fk.column, fk.ref_table
            ));
        }
        return Ok(format!(
            "db.{table}.aggregate([\n{},\n  {{ $limit: 20 }}\n]).toArray()",
            stages.join(",\n")
        ));
    }
    let mut joins = Vec::new();
    for (index, fk) in foreign_keys.iter().enumerate() {
        joins.push(format!(
            "JOIN {} r{} ON base.{} = r{}.{}",
            table_ident(engine, &fk.ref_table)?,
            index + 1,
            ident(engine, &fk.column)?,
            index + 1,
            ident(engine, &fk.ref_column)?,
        ));
    }
    Ok(format!(
        "SELECT * FROM {} base\n{}\nLIMIT 100",
        table_ident(engine, table)?,
        joins.join("\n")
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinStep {
    pub from: String,
    pub from_col: String,
    pub to: String,
    pub to_col: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinPlan {
    pub base: String,
    pub steps: Vec<JoinStep>,
}

/// The JOIN connecting some tables, with whatever intermediate ones it takes.
/// `None` when there is no path between them.
pub fn join_query(
    engine: Engine,
    tables: &[String],
    relations: &[ForeignKey],
) -> Result<Option<String>, String> {
    let Some(plan) = join_path(tables, relations) else {
        return Ok(None);
    };
    let mut sql = format!("SELECT * FROM {} t0", table_ident(engine, &plan.base)?);
    let mut aliases = vec![(plan.base.clone(), "t0".to_string())];
    for (index, step) in plan.steps.iter().enumerate() {
        let alias = format!("t{}", index + 1);
        let from_alias = aliases
            .iter()
            .find(|(table, _)| table == &step.from)
            .map(|(_, alias)| alias.clone())
            .unwrap_or_default();
        sql.push_str(&format!(
            "\nJOIN {} {alias} ON {from_alias}.{} = {alias}.{}",
            table_ident(engine, &step.to)?,
            ident(engine, &step.from_col)?,
            ident(engine, &step.to_col)?,
        ));
        aliases.push((step.to.clone(), alias));
    }
    Ok(Some(format!("{sql}\nLIMIT 100")))
}

/// An edge of the relationship graph: joins two tables by their columns, and is
/// walked in both directions.
struct Edge<'a> {
    a: &'a str,
    a_col: &'a str,
    b: &'a str,
    b_col: &'a str,
}

impl Edge<'_> {
    fn step(&self, from: &str, to: &str) -> JoinStep {
        let forward = from == self.a;
        JoinStep {
            from: from.to_string(),
            from_col: if forward { self.a_col } else { self.b_col }.to_string(),
            to: to.to_string(),
            to_col: if forward { self.b_col } else { self.a_col }.to_string(),
        }
    }
}

/// Deterministic JOIN builder: given some tables and the database's foreign
/// keys, it finds a tree connecting them, through intermediate tables if needed.
/// Pure graph, no AI: it always gives the same result.
pub fn join_path(tables: &[String], relations: &[ForeignKey]) -> Option<JoinPlan> {
    let mut targets: Vec<&str> = Vec::new();
    for table in tables {
        let is_new_target = !table.is_empty() && !targets.contains(&table.as_str());
        if !is_new_target {
            continue;
        }
        targets.push(table);
    }
    let base = (*targets.first()?).to_string();
    let edges: Vec<Edge> = relations
        .iter()
        .map(|fk| Edge {
            a: &fk.table,
            a_col: &fk.column,
            b: &fk.ref_table,
            b_col: &fk.ref_column,
        })
        .collect();

    let mut connected: Vec<String> = vec![base.clone()];
    let mut steps: Vec<JoinStep> = Vec::new();
    for target in targets.iter().skip(1) {
        if connected.iter().any(|table| table == target) {
            continue;
        }
        let path = shortest_path(&edges, &connected, target)?;
        for (edge, from, to) in path {
            if connected.iter().any(|table| table == &to) {
                continue;
            }
            steps.push(edges[edge].step(&from, &to));
            connected.push(to);
        }
    }
    Some(JoinPlan { base, steps })
}

/// BFS from everything already connected to `target`: returns the edges of the
/// shortest path, each one with the direction it is walked in.
fn shortest_path(
    edges: &[Edge],
    connected: &[String],
    target: &str,
) -> Option<Vec<(usize, String, String)>> {
    let mut queue: Vec<String> = connected.to_vec();
    let mut visited: Vec<String> = connected.to_vec();
    // node → (previous node, edge it was reached through)
    let mut previous: Vec<(String, String, usize)> = Vec::new();

    let mut head = 0;
    while head < queue.len() {
        let node = queue[head].clone();
        head += 1;
        if node == target {
            break;
        }
        for (index, edge) in edges.iter().enumerate() {
            let next = match (edge.a == node, edge.b == node) {
                (true, _) => edge.b,
                (_, true) => edge.a,
                _ => continue,
            };
            if visited.iter().any(|seen| seen == next) {
                continue;
            }
            visited.push(next.to_string());
            previous.push((next.to_string(), node.clone(), index));
            queue.push(next.to_string());
        }
    }

    let found = |node: &str| {
        previous
            .iter()
            .find(|(to, _, _)| to == node)
            .map(|(_, from, edge)| (from.clone(), *edge))
    };
    found(target)?;
    let mut path = Vec::new();
    let mut current = target.to_string();
    while let Some((from, edge)) = found(&current) {
        path.insert(0, (edge, from.clone(), current.clone()));
        current = from;
    }
    Some(path)
}

/// What actually has to run, already adapted to the engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreparedQuery {
    /// The final statement, with whatever prefix or quoting the engine asks for.
    pub sql: String,
    /// The query without the trailing semicolon, to paginate from.
    pub base: String,
    /// Whether we added the LIMIT ourselves (then "load more" can be offered); if
    /// it already had one, no.
    pub limited: bool,
}

/// Prepares what is going to run: adds a safety LIMIT if it is an unbounded
/// SELECT, then adapts it to the engine.
///
/// Unbounded, a wide JOIN (`SELECT *` over many tables) makes the engine
/// materialize a huge result: it blows the machine's RAM and the WebView with
/// it. This is a development database browser, not a reporting
/// tool.
pub fn prepare(engine: Engine, sql: &str, names: &[String], limit: u32) -> PreparedQuery {
    let base = sql.trim().trim_end_matches(';').trim_end().to_string();
    let lower = base.to_lowercase();
    let is_select = starts_with_word(&lower, "select") || starts_with_word(&lower, "with");
    let limited = is_select && !has_row_limit(&lower);
    let limited_sql = match limited {
        true => format!("{base}\nLIMIT {limit}"),
        false => base.clone(),
    };
    PreparedQuery {
        sql: for_engine(engine, &limited_sql, names),
        base,
        limited,
    }
}

/// Postgres respects uppercase only if the name is quoted; MySQL gets stuck
/// planning wide JOINs, and with `optimizer_search_depth=1` it plans greedily
/// right away (Postgres doesn't suffer from this).
fn for_engine(engine: Engine, sql: &str, names: &[String]) -> String {
    match engine {
        Engine::Postgres => pg_fix_idents(sql, names),
        Engine::Mysql => format!("SET SESSION optimizer_search_depth=1; {sql}"),
        _ => sql.to_string(),
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_with_word(lower: &str, word: &str) -> bool {
    lower.starts_with(word) && !lower[word.len()..].starts_with(is_word_char)
}

/// `LIMIT` as a standalone word followed by a number: `limit_reached` doesn't
/// count, and neither does `LIMIT` without a number.
fn has_row_limit(lower: &str) -> bool {
    for (index, _) in lower.match_indices("limit") {
        let before_is_word = lower[..index].chars().next_back().is_some_and(is_word_char);
        let rest = &lower[index + "limit".len()..];
        let digit_follows = rest
            .trim_start_matches([' ', '\t', '\n', '\r'])
            .starts_with(|c: char| c.is_ascii_digit());
        let separated = rest.len() != rest.trim_start_matches([' ', '\t', '\n', '\r']).len();
        let is_row_limit = !before_is_word && separated && digit_follows;
        if is_row_limit {
            return true;
        }
    }
    false
}

/// Postgres safety net: quotes the known names that have uppercase and come
/// unquoted (Postgres would lowercase them and fail). It covers what the AI
/// leaves unquoted.
pub fn pg_fix_idents(sql: &str, names: &[String]) -> String {
    let mut out = sql.to_string();
    // Quoted as one piece by mistake: "schema.table" → "schema"."table".
    for full in names {
        if !full.contains('.') {
            continue;
        }
        out = out.replace(&format!("\"{full}\""), &quote_parts(full));
    }
    for full in names {
        let table = full.rsplit('.').next().unwrap_or(full);
        // Everything else is only at risk because of uppercase.
        if !table.chars().any(char::is_uppercase) {
            continue;
        }
        out = replace_bare(&out, full, &quote_parts(full));
        out = replace_bare(&out, table, &format!("\"{table}\""));
    }
    out
}

fn quote_parts(name: &str) -> String {
    name.split('.')
        .map(|part| format!("\"{part}\""))
        .collect::<Vec<_>>()
        .join(".")
}

/// Replaces `needle` only where it stands alone: not stuck to a word, not
/// already quoted, not part of a qualified name.
fn replace_bare(haystack: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(haystack.len());
    let mut rest = haystack;
    while let Some(index) = rest.find(needle) {
        let before = rest[..index].chars().next_back();
        let after = rest[index + needle.len()..].chars().next();
        let bare = !before.is_some_and(|c| c == '"' || c == '.' || is_word_char(c))
            && !after.is_some_and(|c| c == '"' || is_word_char(c));
        out.push_str(&rest[..index]);
        out.push_str(if bare { replacement } else { needle });
        rest = &rest[index + needle.len()..];
    }
    out.push_str(rest);
    out
}

/// The INSERT of a new row. `None` in a value is NULL, not the string
/// "NULL".
pub fn insert_statement(
    engine: Engine,
    db: &str,
    table: &str,
    values: &[(String, Option<String>)],
) -> Result<String, String> {
    if values.is_empty() {
        return Err("no hay ningún valor que insertar".into());
    }
    let columns = values
        .iter()
        .map(|(column, _)| ident(engine, column))
        .collect::<Result<Vec<_>, String>>()?;
    let mut literals: Vec<String> = Vec::new();
    for (_, value) in values {
        let literal = match value {
            Some(value) => quote_value(engine, value),
            None => "NULL".to_string(),
        };
        literals.push(literal);
    }
    Ok(format!(
        "INSERT INTO {} ({}) VALUES ({})",
        qualified_table(engine, db, table)?,
        columns.join(", "),
        literals.join(", ")
    ))
}

/// The UPDATE that empties a cell. `wheres` identifies the row.
pub fn set_null_statement(
    engine: Engine,
    db: &str,
    table: &str,
    column: &str,
    wheres: &[(String, String)],
) -> Result<String, String> {
    if wheres.is_empty() {
        return Err("sin WHERE no se actualiza una fila suelta".into());
    }
    let mut conditions = Vec::new();
    for (col, value) in wheres {
        conditions.push(format!("{} = {}", ident(engine, col)?, quote_value(engine, value)));
    }
    Ok(format!(
        "UPDATE {} SET {} = NULL WHERE {}",
        qualified_table(engine, db, table)?,
        ident(engine, column)?,
        conditions.join(" AND ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fk(table: &str, column: &str, ref_table: &str, ref_column: &str) -> ForeignKey {
        ForeignKey {
            table: table.into(),
            column: column.into(),
            ref_table: ref_table.into(),
            ref_column: ref_column.into(),
        }
    }

    #[test]
    fn each_engine_quotes_names_its_own_way() {
        assert_eq!(ident(Engine::Mysql, "name").unwrap(), "`name`");
        assert_eq!(ident(Engine::from_kind("mariadb").unwrap(), "name").unwrap(), "`name`");
        assert_eq!(ident(Engine::Postgres, "name").unwrap(), "\"name\"");
        // The table does split on the dot: the dot stays outside the quotes.
        assert_eq!(table_ident(Engine::Postgres, "sales.orders").unwrap(), "\"sales\".\"orders\"");
        assert_eq!(qualified_table(Engine::Mysql, "app", "users").unwrap(), "`app`.`users`");
        assert_eq!(qualified_table(Engine::Postgres, "app", "sales.orders").unwrap(), "\"sales\".\"orders\"");
        assert_eq!(qualified_table(Engine::Postgres, "app", "users").unwrap(), "\"users\"");
    }

    #[test]
    fn a_name_that_could_break_out_of_the_quotes_is_refused() {
        assert!(ident(Engine::Mysql, "id`, (SELECT 1)").is_err());
        assert!(table_ident(Engine::Postgres, "users\"; DROP TABLE x--").is_err());
        assert!(qualified_table(Engine::Mysql, "app", "").is_err());
        assert!(example_query(Engine::Mongodb, "users'; db.dropDatabase()").is_err());
    }

    #[test]
    fn literals_are_escaped_the_way_each_engine_expects() {
        assert_eq!(quote_value(Engine::Postgres, "O'Brien"), "'O''Brien'");
        assert_eq!(quote_value(Engine::Mysql, "O'Brien"), "'O\\'Brien'");
        assert_eq!(quote_value(Engine::Mysql, "back\\slash"), "'back\\\\slash'");
        // The backslash is escaped before the quote, or the quote would no longer be.
        assert_eq!(quote_value(Engine::Mysql, "a\\'b"), "'a\\\\\\'b'");
    }

    #[test]
    fn the_example_query_speaks_the_engines_language() {
        assert!(example_query(Engine::Mongodb, "users").unwrap().contains("find()"));
        assert_eq!(example_query(Engine::Redis, "session").unwrap(), "GET session");
        assert_eq!(
            example_query(Engine::Mysql, "users").unwrap(),
            "SELECT * FROM `users` LIMIT 100"
        );
    }

    #[test]
    fn the_relation_query_joins_every_foreign_key() {
        let relations = [fk("orders", "user_id", "users", "id")];
        let sql = relation_query(Engine::Mysql, "orders", &relations).unwrap();
        assert!(sql.contains("JOIN `users` r1 ON base.`user_id` = r1.`id`"), "{sql}");
        let mongo = relation_query(Engine::Mongodb, "orders", &relations).unwrap();
        assert!(mongo.contains("$lookup"), "{mongo}");
    }

    #[test]
    fn joining_two_tables_uses_the_relation_between_them() {
        let relations = [fk("orders", "user_id", "users", "id")];
        let sql = join_query(Engine::Mysql, &["orders".into(), "users".into()], &relations)
            .unwrap()
            .unwrap();
        assert!(sql.contains("SELECT * FROM `orders` t0"), "{sql}");
        assert!(sql.contains("JOIN `users` t1 ON t0.`user_id` = t1.`id`"), "{sql}");
    }

    #[test]
    fn tables_that_only_connect_through_a_third_one_go_through_it() {
        // orders → users and orders → items: asking for users+items pulls in orders.
        let relations = [
            fk("orders", "user_id", "users", "id"),
            fk("orders", "item_id", "items", "id"),
        ];
        let plan = join_path(&["users".into(), "items".into()], &relations).unwrap();
        assert_eq!(plan.base, "users");
        let visited: Vec<&str> = plan.steps.iter().map(|step| step.to.as_str()).collect();
        assert_eq!(visited, vec!["orders", "items"]);
    }

    #[test]
    fn tables_with_nothing_between_them_have_no_plan() {
        assert!(join_path(&["a".into(), "b".into()], &[]).is_none());
        assert!(join_path(&[], &[]).is_none());
        // A single table needs no JOIN.
        assert_eq!(join_path(&["a".into()], &[]).unwrap().steps.len(), 0);
    }

    #[test]
    fn a_select_without_a_limit_gets_one_and_says_so() {
        let prepared = prepare(Engine::Mongodb, "SELECT * FROM users", &[], 200);
        assert_eq!(prepared.sql, "SELECT * FROM users\nLIMIT 200");
        assert_eq!(prepared.base, "SELECT * FROM users");
        assert!(prepared.limited);

        for already_limited in ["SELECT * FROM users LIMIT 10", "select * from users limit 5"] {
            let prepared = prepare(Engine::Mongodb, already_limited, &[], 200);
            assert_eq!(prepared.sql, already_limited);
            assert!(!prepared.limited);
        }
        // Trailing semicolon dropped, and the LIMIT after the ORDER BY.
        assert_eq!(
            prepare(Engine::Mongodb, "SELECT * FROM users;", &[], 200).sql,
            "SELECT * FROM users\nLIMIT 200"
        );
        assert_eq!(
            prepare(Engine::Mongodb, "SELECT * FROM t ORDER BY id", &[], 50).sql,
            "SELECT * FROM t ORDER BY id\nLIMIT 50"
        );
        assert!(prepare(Engine::Mongodb, "WITH x AS (SELECT 1) SELECT * FROM x", &[], 200).limited);
    }

    #[test]
    fn what_is_not_a_select_is_left_alone() {
        for statement in ["UPDATE users SET a = 1", "SHOW TABLES", "EXPLAIN SELECT 1"] {
            let prepared = prepare(Engine::Mongodb, statement, &[], 200);
            assert_eq!(prepared.sql, statement);
            assert!(!prepared.limited);
        }
        // `limit_reached` is not a LIMIT, and neither is `LIMIT` without a number.
        assert!(prepare(Engine::Mongodb, "SELECT limit_reached FROM t", &[], 200).limited);
    }

    #[test]
    fn each_engine_gets_the_prefix_or_the_quoting_it_needs() {
        let mysql = prepare(Engine::Mysql, "SELECT 1", &[], 200);
        assert!(mysql.sql.starts_with("SET SESSION optimizer_search_depth=1; "), "{}", mysql.sql);
        let names = ["public.Client".to_string()];
        let pg = prepare(Engine::Postgres, "SELECT * FROM Client", &names, 200);
        assert!(pg.sql.contains("\"Client\""), "{}", pg.sql);
    }

    #[test]
    fn postgres_only_quotes_the_names_it_was_told_about() {
        let names = ["public.Client".to_string()];
        assert_eq!(pg_fix_idents("SELECT * FROM users", &["users".into()]), "SELECT * FROM users");
        assert_eq!(
            pg_fix_idents("SELECT * FROM \"public.client\"", &["public.client".into()]),
            "SELECT * FROM \"public\".\"client\""
        );
        assert_eq!(pg_fix_idents("SELECT * FROM Client", &names), "SELECT * FROM \"Client\"");
        assert_eq!(
            pg_fix_idents("SELECT * FROM public.Client", &names),
            "SELECT * FROM \"public\".\"Client\""
        );
        // Already quoted, or unknown: left alone.
        assert_eq!(pg_fix_idents("SELECT * FROM \"Client\"", &names), "SELECT * FROM \"Client\"");
        assert_eq!(pg_fix_idents("SELECT * FROM Unknown", &names), "SELECT * FROM Unknown");
    }

    #[test]
    fn writing_a_row_quotes_every_name_and_every_value() {
        let values = [
            ("name".to_string(), Some("O'Brien".to_string())),
            ("note".to_string(), None),
        ];
        assert_eq!(
            insert_statement(Engine::Mysql, "app", "users", &values).unwrap(),
            "INSERT INTO `app`.`users` (`name`, `note`) VALUES ('O\\'Brien', NULL)"
        );
        assert_eq!(
            set_null_statement(Engine::Postgres, "app", "users", "note", &[("id".into(), "7".into())]).unwrap(),
            "UPDATE \"users\" SET \"note\" = NULL WHERE \"id\" = '7'"
        );
    }

    #[test]
    fn a_write_without_values_or_without_a_where_is_refused() {
        assert!(insert_statement(Engine::Mysql, "app", "users", &[]).is_err());
        // Without a WHERE, the UPDATE would empty the whole column.
        assert!(set_null_statement(Engine::Mysql, "app", "users", "note", &[]).is_err());
    }
}
