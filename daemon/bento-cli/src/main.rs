//! bento — CLI client for the bento-daemon. Talks the same line-delimited JSON
//! protocol over localhost TCP.

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use i18n::n_;

pub(crate) fn addr() -> String {
    bento_core::daemon_process::addr()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = commands::run(&args).await {
        eprintln!("bento: {error}");
        std::process::exit(1);
    }
}

mod attach;
mod commands;
mod i18n;
mod review_stream;
mod service;
mod tui;

pub(crate) fn current_dir_string() -> String {
    std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Prints raw text (as opposed to a JSON value) to stdout. A downstream
/// pipe closing early (`bento review pr diff N | head`) makes the next
/// write fail with a broken-pipe error — `println!` panics on that by
/// default, so write directly and exit quietly instead, matching how
/// well-behaved Unix text tools handle it.
pub(crate) fn print_text(s: &str) {
    use std::io::Write;
    if let Err(e) = write!(std::io::stdout(), "{s}") {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("bento: {e}");
        }
        std::process::exit(0);
    }
}

pub(crate) fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

/// The loose arguments from `from` onward. `with_value` says which options
/// consume the next one: without that list there's no way to know whether
/// `--force one.txt` is two things or one, and the value of a `--cwd` ended
/// up sneaking in as if it were a file.
pub(crate) fn positional<'a>(args: &'a [String], from: usize, with_value: &[&str]) -> Vec<&'a String> {
    let mut out = Vec::new();
    let mut index = from;
    while index < args.len() {
        let argument = &args[index];
        if !argument.starts_with("--") {
            out.push(argument);
            index += 1;
            continue;
        }
        index += if with_value.contains(&argument.as_str()) { 2 } else { 1 };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::positional;

    const VALUE_FLAGS: &[&str] = &["--cwd", "--base"];

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn an_option_takes_its_value_with_it() {
        // The bug this guards against: `--cwd /repo` left `/repo` as if it were
        // a file, and the command treated it as one.
        let args = args(&["tasks", "fixup", "--cwd", "/repo", "uno.txt"]);
        assert_eq!(positional(&args, 2, VALUE_FLAGS), vec!["uno.txt"]);
    }

    #[test]
    fn a_flag_without_a_value_does_not_eat_the_next_argument() {
        let args = args(&["tasks", "fixup", "--force", "uno.txt"]);
        assert_eq!(positional(&args, 2, VALUE_FLAGS), vec!["uno.txt"]);
    }

    #[test]
    fn several_loose_arguments_survive_the_options_around_them() {
        let args = args(&["tasks", "fixup", "--base", "main", "uno.txt", "dos.txt"]);
        assert_eq!(positional(&args, 2, VALUE_FLAGS), vec!["uno.txt", "dos.txt"]);
    }

    #[test]
    fn without_any_loose_argument_the_list_is_empty() {
        assert!(positional(&args(&["tasks", "fixup", "--cwd", "/repo"]), 2, VALUE_FLAGS).is_empty());
        assert!(positional(&args(&["tasks", "fixup"]), 2, VALUE_FLAGS).is_empty());
    }
}

/// Send one request and print the single response line.
pub(crate) async fn request(body: Value) -> std::io::Result<()> {
    let response = request_data(body).await?;
    println!("{response}");
    Ok(())
}

/// How a streaming request is had.
pub(crate) enum Streamed {
    /// A review launched in the daemon, which lists it everywhere, and
    /// followed here (`review.start`).
    Launched,
    /// A question, which streams on its own (`review.ask`).
    Asked,
}

/// Send a streaming request (`review.start`/`review.ask`): drain the shared
/// `review_stream` connection, printing content to stdout and progress/error
/// sentinels to stderr, until it signals `Done`.
pub(crate) async fn stream_review(body: Value, how: Streamed) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt as _;
    let (mut rx, _handle) = match how {
        Streamed::Launched => review_stream::spawn_started_review(body),
        Streamed::Asked => review_stream::spawn_review_stream(body),
    };
    let mut stdout = tokio::io::stdout();
    while let Some(event) = rx.recv().await {
        match event {
            review_stream::ReviewEvent::Content(text) => {
                let _ = stdout.write_all(text.as_bytes()).await;
                let _ = stdout.flush().await;
            }
            review_stream::ReviewEvent::Marker(marker) => eprintln!("{marker:?}"),
            // Already printed, chunk by chunk. This mode streams to a pipe:
            // the assembled document would be the same review twice.
            review_stream::ReviewEvent::Document(_) => {}
            review_stream::ReviewEvent::Done => break,
        }
    }
    println!();
    Ok(())
}

/// How long a single request may take before the caller gives up. The panel
/// awaits these on its event loop, so an answer that never comes freezes the
/// whole TUI — no redraw, no keys. Generous enough for the slow ones (the
/// `review.*` commands shell out to `git` and `gh`) and finite, which is the
/// point.
const REQUEST_TIMEOUT_SECS: u64 = 20;

fn request_timeout() -> std::time::Duration {
    let secs = std::env::var("BENTO_REQUEST_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(REQUEST_TIMEOUT_SECS);
    std::time::Duration::from_secs(secs)
}

/// Send one request and return the `data` field of the response.
pub(crate) async fn request_data(body: Value) -> std::io::Result<Value> {
    tokio::time::timeout(request_timeout(), request_data_inner(body))
        .await
        .unwrap_or_else(|_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "el daemon no respondió a tiempo",
            ))
        })
}

async fn request_data_inner(body: Value) -> std::io::Result<Value> {
    let mut stream = bento_core::wire::connect(addr()).await?;
    stream.write_all(&bento_core::wire::framed(&body.to_string())).await?;
    let (read_half, _write) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();
    if let Some(line) = lines.next_line().await? {
        let v: Value = serde_json::from_str(&line)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        if v.get("ok").and_then(Value::as_bool) == Some(false) {
            let msg = v.get("error").and_then(Value::as_str).unwrap_or("daemon error");
            return Err(std::io::Error::other(msg));
        }
        return Ok(v.get("data").cloned().unwrap_or(Value::Null));
    }
    Ok(Value::Null)
}

/// Every command as typed, with what it does in the user's language.
const HELP: &[(&str, &str)] = &[
    ("bento", n_("abre el panel de terminales (sin argumentos)")),
    ("bento lang es|en", n_("cambia el idioma de Bento (escritorio y CLI)")),
    ("bento daemon status", n_("estado del daemon")),
    ("bento daemon start", n_("arranca el daemon en segundo plano")),
    ("bento daemon restart", n_("lo para y lo arranca otra vez (tras recompilar)")),
    ("bento daemon install", n_("registra el daemon para que arranque al iniciar sesión")),
    ("bento daemon uninstall", n_("quita el arranque al iniciar sesión")),
    ("bento terminals", n_("lista las terminales abiertas")),
    ("bento open [--cwd <dir>]", n_("abre una terminal nueva")),
    ("bento attach <pty_id>", n_("se conecta a una terminal (stdin/stdout)")),
    ("bento docker", n_("lista los contenedores (en marcha y parados)")),
    ("bento docker logs <name> [--tail <n>] [-f]", n_("lee los logs de un contenedor; con -f los sigue en vivo")),
    ("bento docker start|stop|restart <name>", n_("arranca, para o reinicia un contenedor")),
    ("bento docker isolate [--cwd <dir>]", n_("da al compose del worktree su propia subred y puertos")),
    ("bento docker up [--cwd <dir>]", n_("arranca el stack del worktree, como ▶ en el escritorio")),
    ("bento docker devcontainers [--cwd <dir>]", n_("lista los .devcontainer de un worktree")),
    ("bento docker prepare [--cwd <dir>] [--project <key>] [--recipes <dir>] [--devcontainer <dir>] [--allow-tracked]", n_("aísla un devcontainer y aplica la receta del proyecto")),
    ("bento docker urls [--cwd <dir>] [--devcontainer <dir>]", n_("puertos publicados de un devcontainer preparado")),
    ("bento docker recipe status|preview [--cwd <dir>] [--project <key>] [--recipes <dir>]", n_("estado o vista previa de la receta del proyecto")),
    ("bento notes", n_("lista las notas de ~/.config/bento/notes")),
    ("bento notes read <name.md>", n_("muestra una nota")),
    ("bento notes write <name.md> < file", n_("guarda una nota (el texto por stdin)")),
    ("bento notes rm <name.md>", n_("elimina una nota")),
    ("bento rules [--cwd <dir>]", n_("lista las reglas globales y las del proyecto, con las que usan sus tareas y su review")),
    ("bento rules show <name> [--global]", n_("muestra una regla")),
    ("bento rules edit <name> [--global]", n_("edita una regla en $EDITOR (la crea si no existe)")),
    ("bento rules write <name> [--global] < file", n_("guarda una regla (el texto por stdin)")),
    ("bento rules rm <name> [--global]", n_("elimina una regla")),
    ("bento rules use|drop <name> --for task|review", n_("elige o quita una regla del proyecto para sus tareas o su review")),
    ("bento rules apply [--cwd <dir>]", n_("vuelve a escribir las reglas en las tareas abiertas del proyecto")),
    ("bento agent sessions [--cwd <dir>] [--config-dir <dir>]", n_("sesiones de agentes que puedes retomar aquí")),
    ("bento agent resume <agent> <id> [--config-dir <dir>] [--attach]", n_("reabre una de ellas en una terminal")),
    ("bento tasks", n_("lista las tareas (worktrees) con su estado")),
    ("bento tasks new <name>", n_("crea una tarea en su propio worktree")),
    ("bento tasks rm <path> [--force]", n_("elimina una tarea")),
    ("bento tasks commit <msg> [--amend]", n_("añade todo al índice y hace commit")),
    ("bento tasks rebase <base>|status|continue|abort", n_("rebase sobre origin/<base> (hace antes una copia)")),
    ("bento tasks backups", n_("lista las copias automáticas del historial")),
    ("bento tasks restore [<ref>]", n_("cambia HEAD por una copia (necesita el worktree limpio)")),
    ("bento tasks sync", n_("fetch y rebase sobre el upstream")),
    ("bento tasks push [--force]", n_("publica la rama (force usa --force-with-lease)")),
    ("bento tasks status", n_("lo que hay sin commitear, con el porcelain debajo")),
    ("bento tasks diff [--base <ref>]", n_("el diff sin commitear, o todo desde <ref>")),
    ("bento tasks log [--limit n]", n_("el historial de la rama")),
    ("bento tasks fixup [--base <ref>] [<file>…]", n_("a cuál de tus commits pertenece el cambio sin commitear")),
    ("bento review branches [--cwd <dir>]", n_("lista las ramas recientes (por defecto: cwd)")),
    ("bento review prs [--cwd <dir>]", n_("lista los PRs abiertos (necesita gh)")),
    ("bento review files [--cwd <dir>] [--base <ref>]", n_("ficheros cambiados respecto a la base (por defecto: main)")),
    ("bento review file <path> [--cwd <dir>] [--base <ref>]", n_("el diff de un fichero respecto a la base")),
    ("bento review pr diff <number> [--cwd <dir>]", n_("el diff de un PR (necesita gh)")),
    ("bento review pr comments <number> [--cwd <dir>]", n_("comentarios y reviews de un PR (necesita gh)")),
    ("bento review pr comment <number> <text>", n_("añade un comentario al PR (necesita gh)")),
    ("bento review pr comment-update <comment_id> <number> <text>", n_("edita un comentario (necesita gh)")),
    ("bento review pr comment-delete <comment_id> <number>", n_("elimina un comentario (necesita gh)")),
    ("bento review pr submit <number> <approve|request-changes|comment> [text]", n_("envía una review (necesita gh)")),
    ("bento review ask <question> [--cwd <dir>] [--base <ref>] [--agent <name>]", n_("pregunta sobre una review guardada (lanza un agente de IA real)")),
    ("bento review run [--cwd <dir>] [--base <ref>] [--branch <ref>] [--context <text>] [--agents claude,codex,opencode]", n_("lanza una review de código con IA completa (lanza agentes reales)")),
];

/// Commands shorter than this sit in a column; longer ones go on their own line.
const HELP_COLUMN: usize = 26;

pub(crate) fn print_help() {
    eprintln!("{}", i18n::t("bento — controla terminales a través del bento-daemon"));
    eprintln!();
    eprintln!("{}", i18n::t("USO:"));
    for (command, does) in HELP {
        let does = i18n::t(does);
        if command.chars().count() < HELP_COLUMN {
            eprintln!("  {command:<HELP_COLUMN$} {does}");
            continue;
        }
        eprintln!("  {command}");
        eprintln!("  {:<HELP_COLUMN$} {does}", "");
    }
    eprintln!();
    eprintln!("{}", i18n::t("env: BENTO_DAEMON_ADDR (por defecto 127.0.0.1:7877)"));
}

#[cfg(test)]
mod request_tests {
    use super::*;

    /// A daemon that accepts the connection and then never answers — exactly
    /// what a hung `gh` call behind `review.prs` looks like from here.
    #[tokio::test]
    async fn a_daemon_that_never_answers_times_out_instead_of_hanging_forever() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            // Held open, silent, for longer than the timeout under test.
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            drop(socket);
        });
        std::env::set_var("BENTO_DAEMON_ADDR", addr.to_string());
        std::env::set_var("BENTO_REQUEST_TIMEOUT_SECS", "1");

        let started = std::time::Instant::now();
        let result = request_data(serde_json::json!({ "id": "1", "cmd": "review.prs" })).await;

        assert!(result.is_err(), "una espera infinita congela el panel entero");
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "tardó demasiado en rendirse");
    }
}
