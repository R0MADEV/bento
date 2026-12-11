use super::*;


fn redis_cli(
    container: &str,
    host: &str,
    port: u16,
    db: &str,
    password: &str,
    args: &[&str],
) -> Result<String, String> {
    if db.is_empty() || !db.chars().all(|c| c.is_ascii_digit()) {
        return Err("parámetro inválido".into());
    }
    let mut op: Vec<String> = Vec::new();
    if !password.is_empty() {
        op.extend(["-a".into(), password.into(), "--no-auth-warning".into()]);
    }
    op.extend(["-n".into(), db.into()]);
    op.extend(args.iter().map(|s| s.to_string()));
    let refs: Vec<&str> = op.iter().map(String::as_str).collect();
    run_client(container, host, port, "redis-cli", &refs, &[])
}

pub fn db_docker_redis_dbs(
    container: String,
    host: String,
    port: u16,
    password: String,
) -> Result<Vec<String>, String> {
    // INFO keyspace lists only the logical DBs that hold keys (db0:keys=2,...).
    let out = redis_cli(
        &container,
        &host,
        port,
        "0",
        &password,
        &["INFO", "keyspace"],
    )?;
    let mut dbs = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("db") else { continue };
        let Some(idx) = rest.split(':').next() else { continue };
        let is_numeric = !idx.is_empty() && idx.chars().all(|c| c.is_ascii_digit());
        if !is_numeric {
            continue;
        }
        dbs.push(idx.to_string());
    }
    Ok(dbs)
}

pub fn db_docker_redis_keys(
    container: String,
    host: String,
    port: u16,
    db: String,
    password: String,
) -> Result<Vec<String>, String> {
    let out = redis_cli(&container, &host, port, &db, &password, &["--scan"])?;
    Ok(lines_of(out).into_iter().take(1000).collect())
}

/// One value as it can be shown. One that is not text keeps `redis-cli`'s
/// escapes, and is not to be written back from what is shown.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct RedisEntry {
    text: String,
    binary: bool,
}

#[derive(serde::Serialize)]
pub struct RedisValue {
    kind: String,
    /// The value as text; for a collection, one entry per line.
    value: String,
    /// Whether a string is not text ([`RedisEntry`]).
    binary: bool,
    /// A collection's values in order: a hash's fields and a zset's members
    /// each followed by theirs. Empty for what is not a collection.
    entries: Vec<RedisEntry>,
}

pub fn db_docker_redis_value(
    container: String,
    host: String,
    port: u16,
    db: String,
    key: String,
    password: String,
) -> Result<RedisValue, String> {
    let ask = |args: &[&str]| redis_cli(&container, &host, port, &db, &password, args);
    let kind = ask(&["TYPE", &key])?.trim().to_string();
    let collection: &[&str] = match kind.as_str() {
        "hash" => &["HGETALL", &key],
        "list" => &["LRANGE", &key, "0", "-1"],
        "set" => &["SMEMBERS", &key],
        "zset" => &["ZRANGE", &key, "0", "-1", "WITHSCORES"],
        "string" => {
            let RedisEntry { text, binary } = entry_of(&ask(&["--no-raw", "GET", &key])?);
            return Ok(RedisValue { kind, value: text, binary, entries: Vec::new() });
        }
        "stream" => return Ok(RedisValue { kind, value: ask(&["XRANGE", &key, "-", "+", "COUNT", "50"])?, binary: false, entries: Vec::new() }),
        _ => return Ok(RedisValue { kind, value: String::new(), binary: false, entries: Vec::new() }),
    };
    // Through a pipe `redis-cli` drops the numbers and the quotes, and then a
    // value with a newline cannot be told from two.
    let mut numbered = vec!["--no-raw"];
    numbered.extend(collection);
    let entries = entries_of(&ask(&numbered)?);
    let mut lines = Vec::new();
    for entry in &entries {
        lines.push(entry.text.as_str());
    }
    Ok(RedisValue { kind, value: lines.join("\n"), binary: false, entries })
}

/// Writes one field of a hash. Its own command and not a typed one
/// ([`db_docker_redis_command`]), which splits a value at its spaces.
#[allow(clippy::too_many_arguments)]
pub fn db_docker_redis_hset(
    container: String,
    host: String,
    port: u16,
    db: String,
    key: String,
    field: String,
    value: String,
    password: String,
) -> Result<(), String> {
    redis_cli(&container, &host, port, &db, &password, &["HSET", &key, &field, &value]).map(|_| ())
}

pub fn db_docker_redis_set(
    container: String,
    host: String,
    port: u16,
    db: String,
    key: String,
    value: String,
    password: String,
) -> Result<(), String> {
    redis_cli(
        &container,
        &host,
        port,
        &db,
        &password,
        &["SET", &key, &value],
    )
    .map(|_| ())
}

pub fn db_docker_redis_ttl(
    container: String,
    host: String,
    port: u16,
    db: String,
    key: String,
    password: String,
) -> Result<i64, String> {
    redis_cli(&container, &host, port, &db, &password, &["TTL", &key])
        .map(|s| s.trim().parse::<i64>().unwrap_or(-2))
}

// Runs a free-form redis-cli command against the `db` database (dev tool).
pub fn db_docker_redis_command(
    container: String,
    host: String,
    port: u16,
    db: String,
    command: String,
    password: String,
) -> Result<String, String> {
    let args: Vec<&str> = command.split_whitespace().collect();
    if args.is_empty() {
        return Err("comando vacío".into());
    }
    redis_cli(&container, &host, port, &db, &password, &args)
}

/// The values of a `redis-cli --no-raw` reply: one numbered, quoted line each.
fn entries_of(reply: &str) -> Vec<RedisEntry> {
    let mut entries = Vec::new();
    for line in reply.lines() {
        let Some((number, value)) = line.trim().split_once(") ") else { continue };
        let is_numbered = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
        if !is_numbered {
            continue;
        }
        entries.push(entry_of(value));
    }
    entries
}

/// The bytes of a value before `redis-cli` escaped it: bytes and not text, as
/// every one of a letter outside ASCII is escaped on its own.
fn unescaped(escaped: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(escaped.len());
    let mut rest = escaped.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte != b'\\' {
            bytes.push(byte);
            rest = after;
            continue;
        }
        let (byte, used) = escaped_byte(after);
        bytes.push(byte);
        rest = &after[used..];
    }
    bytes
}

/// The byte an escape stands for, read after its backslash, and how long it is.
fn escaped_byte(after: &[u8]) -> (u8, usize) {
    let Some(&code) = after.first() else { return (b'\\', 0) };
    let hex = after.get(1..3).and_then(|digits| std::str::from_utf8(digits).ok());
    let in_hex = hex.and_then(|digits| u8::from_str_radix(digits, 16).ok());
    match (code, in_hex) {
        (b'x', Some(byte)) => (byte, 3),
        (b'n', _) => (b'\n', 1),
        (b'r', _) => (b'\r', 1),
        (b't', _) => (b'\t', 1),
        (b'a', _) => (0x07, 1),
        (b'b', _) => (0x08, 1),
        _ => (code, 1),
    }
}

/// One value of a `--no-raw` reply; anything not quoted (a number) as it is.
fn entry_of(value: &str) -> RedisEntry {
    let value = value.trim();
    let quoted = value.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
    let Some(escaped) = quoted else { return RedisEntry { text: value.to_string(), binary: false } };
    match String::from_utf8(unescaped(escaped)) {
        Ok(text) if is_text(&text) => RedisEntry { text, binary: false },
        _ => RedisEntry { text: escaped.to_string(), binary: true },
    }
}

/// Line breaks and tabs are typed; any other control character is data.
fn is_text(value: &str) -> bool {
    !value.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> RedisEntry {
        RedisEntry { text: value.into(), binary: false }
    }

    #[test]
    fn a_collection_s_reply_is_read_value_by_value() {
        let reply = " 1) \"campo\"\n 2) \"uno dos\"\n10) \"\"\n";
        assert_eq!(entries_of(reply), [text("campo"), text("uno dos"), text("")]);
        assert!(entries_of("(empty array)\n").is_empty());
    }

    /// What `redis-cli` really answered for a value with each of them in it.
    #[test]
    fn what_redis_cli_escapes_comes_back_as_it_was() {
        assert_eq!(entries_of(r#"1) "a\n\xc3\xb1 \"q\" \\ x""#), [text("a\nñ \"q\" \\ x")]);
        assert_eq!(entries_of(r#"1) "\t\r\\n""#), [text("\t\r\\n")], "an escaped backslash before an n is not a newline");
        assert_eq!(entry_of("\"hola\\n\"\n"), text("hola\n"), "a string's own newline, not the one redis-cli ends with");
    }

    /// LiveKit keeps its nodes as protobuf. Read as text it loses bytes, and
    /// written back it would be another value: it stays as redis-cli shows it.
    #[test]
    fn what_is_not_text_is_marked_and_keeps_every_byte() {
        let node = entry_of(r#""\n\x0fND_sN3\x18\x0e\"\x8b\x01""#);
        assert_eq!(node, RedisEntry { text: r#"\n\x0fND_sN3\x18\x0e\"\x8b\x01"#.into(), binary: true });
        assert!(entry_of(r#""\x0fabc""#).binary, "valid as UTF-8, but nobody typed it");
    }
}
