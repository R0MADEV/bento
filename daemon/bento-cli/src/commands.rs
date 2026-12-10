//! El dispatch de subcomandos: qué hace `bento <algo>`. Cada rama traduce
//! argumentos a una petición al daemon; el transporte está en `main`.

use serde_json::{json, Value};

use crate::{attach, current_dir_string, flag, positional, print_help, print_text, request, request_data, stream_review, tui};
use crate::service::{daemon_install, daemon_restart, daemon_start, daemon_uninstall};
use crate::i18n::{t, tf};

mod agent;
mod docker;
mod notes;

pub(crate) async fn run(args: &[String]) -> std::io::Result<()> {
    match args.first().map(String::as_str) {
        None => tui::run().await,
        Some("daemon") => match args.get(1).map(String::as_str) {
            Some("status")    => request(json!({ "id": "1", "cmd": "daemon.status" })).await,
            Some("start")     => daemon_start().await,
            Some("restart")   => daemon_restart().await,
            Some("install")   => daemon_install(),
            Some("uninstall") => daemon_uninstall(),
            _ => { print_help(); Ok(()) }
        },
        Some("agent") => agent::run(args).await,
        Some("lang") => set_language(args.get(1)),

        Some("tasks") => match args.get(1).map(String::as_str) {
            // `bento tasks --cwd X` es listar con opciones, no un subcomando.
            None | Some("list") | Some("--cwd") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({ "id": "1", "cmd": "tasks.overview", "cwd": cwd })).await?;
                print_tasks(&data, &cwd);
                Ok(())
            }
            Some("new") => match args.get(2) {
                Some(name) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    request(new_task_request(&cwd, name)).await
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento tasks new <nombre>")); Ok(()) }
            },
            Some("rm") => match args.get(2) {
                Some(path) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let force = args.iter().any(|a| a == "--force");
                    request(delete_task_request(&cwd, path, force)).await
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento tasks rm <ruta> [--force]")); Ok(()) }
            },
            Some("commit") => match args.get(2) {
                Some(message) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let amend = args.iter().any(|a| a == "--amend");
                    request(json!({ "id": "1", "cmd": "tasks.commit", "cwd": cwd, "data": message, "force": amend })).await
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento tasks commit <mensaje> [--amend]")); Ok(()) }
            },
            Some("sync") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({ "id": "1", "cmd": "tasks.sync", "cwd": cwd })).await?;
                print_text(data.as_str().unwrap_or_default());
                Ok(())
            }
            Some("rebase") => match args.get(2).map(String::as_str) {
                Some("status") => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let data = request_data(json!({ "id": "1", "cmd": "tasks.rebase_status", "cwd": cwd })).await?;
                    print_rebase_status(&data);
                    Ok(())
                }
                Some("continue") => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let data = request_data(json!({ "id": "1", "cmd": "tasks.rebase_continue", "cwd": cwd })).await?;
                    print_text(data.as_str().unwrap_or_default());
                    Ok(())
                }
                Some("abort") => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    request(json!({ "id": "1", "cmd": "tasks.rebase_abort", "cwd": cwd })).await
                }
                Some(base) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    request(json!({ "id": "1", "cmd": "tasks.rebase", "cwd": cwd, "base": base })).await
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento tasks rebase <rama base>|status|continue|abort")); Ok(()) }
            },
            Some("backups") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({ "id": "1", "cmd": "tasks.backups", "cwd": cwd })).await?;
                print_backups(&data);
                Ok(())
            }
            Some("restore") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let mut body = json!({ "id": "1", "cmd": "tasks.restore", "cwd": cwd });
                if let Some(reference) = args.get(2).filter(|a| !a.starts_with("--")) {
                    body["data"] = json!(reference);
                }
                request(body).await
            }
            Some("status") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({ "id": "1", "cmd": "tasks.status", "cwd": cwd })).await?;
                print_status(&data);
                Ok(())
            }
            Some("diff") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let mut body = json!({ "id": "1", "cmd": "tasks.diff", "cwd": cwd });
                if let Some(base) = flag(args, "--base") {
                    body["base"] = json!(base);
                }
                let data = request_data(body).await?;
                print_text(data.as_str().unwrap_or_default());
                Ok(())
            }
            Some("log") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let limit = flag(args, "--limit").and_then(|v| v.parse::<u32>().ok()).unwrap_or(20);
                let data = request_data(json!({ "id": "1", "cmd": "tasks.log", "cwd": cwd, "limit": limit })).await?;
                print_log(&data);
                Ok(())
            }
            Some("fixup") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let base = flag(args, "--base").unwrap_or_else(|| "main".to_string());
                let mut body = json!({ "id": "1", "cmd": "tasks.fixup", "cwd": cwd, "base": base });
                let files = positional(args, 2, &["--cwd", "--base"]);
                if !files.is_empty() {
                    body["paths"] = json!(files);
                }
                let data = request_data(body).await?;
                print_fixup_targets(&data);
                Ok(())
            }
            Some("push") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let force = args.iter().any(|a| a == "--force");
                let data = request_data(json!({ "id": "1", "cmd": "tasks.push", "cwd": cwd, "force": force })).await?;
                print_text(data.as_str().unwrap_or_default());
                Ok(())
            }
            _ => { print_help(); Ok(()) }
        },

        Some("docker") => docker::run(args).await,


        Some("notes") => notes::run(args).await,

        Some("terminals") => request(json!({ "id": "1", "cmd": "terminals.list" })).await,
        Some("review") => match args.get(1).map(String::as_str) {
            Some("branches") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                request(json!({ "id": "1", "cmd": "review.branches", "cwd": cwd })).await
            }
            Some("prs") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                request(json!({ "id": "1", "cmd": "review.prs", "cwd": cwd })).await
            }
            Some("files") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let base = flag(args, "--base").unwrap_or_else(|| "main".to_string());
                request(json!({ "id": "1", "cmd": "review.files", "cwd": cwd, "base": base })).await
            }
            Some("file") => match args.get(2) {
                Some(path) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let base = flag(args, "--base").unwrap_or_else(|| "main".to_string());
                    let data = request_data(json!({ "id": "1", "cmd": "review.file", "cwd": cwd, "base": base, "path": path })).await?;
                    print_text(data.as_str().unwrap_or_default());
                    Ok(())
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento review file <ruta> [--cwd <dir>] [--base <ref>]")); Ok(()) }
            },
            Some("ask") => match args.get(2) {
                Some(question) => {
                    let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                    let base = flag(args, "--base").unwrap_or_else(|| "main".to_string());
                    let agent = flag(args, "--agent").unwrap_or_else(|| "claude".to_string());
                    stream_review(json!({
                        "id": "1", "cmd": "review.ask", "cwd": cwd, "base": base, "agent": agent, "question": question,
                    })).await
                }
                None => { eprintln!("{}", crate::i18n::t("uso: bento review ask <pregunta> [--cwd <dir>] [--base <ref>] [--agent claude|codex|opencode]")); Ok(()) }
            },
            Some("run") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let base = flag(args, "--base").unwrap_or_else(|| "main".to_string());
                let mut body = json!({
                    "id": "1", "cmd": "review.run", "cwd": cwd, "base": base,
                    "context": flag(args, "--context").unwrap_or_default(),
                    "agents": flag(args, "--agents").unwrap_or_default(),
                });
                if let Some(branch) = flag(args, "--branch") {
                    body["branch"] = json!(branch);
                }
                stream_review(body).await
            }
            Some("pr") => match args.get(2).map(String::as_str) {
                Some("diff") => match args.get(3).and_then(|s| s.parse::<u64>().ok()) {
                    Some(pr) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        let data = request_data(json!({ "id": "1", "cmd": "review.pr_diff", "cwd": cwd, "pr": pr })).await?;
                        print_text(data.as_str().unwrap_or_default());
                        Ok(())
                    }
                    None => { eprintln!("{}", crate::i18n::t("uso: bento review pr diff <número>")); Ok(()) }
                },
                Some("comments") => match args.get(3).and_then(|s| s.parse::<u64>().ok()) {
                    Some(pr) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        request(json!({ "id": "1", "cmd": "review.pr_comments", "cwd": cwd, "pr": pr })).await
                    }
                    None => { eprintln!("{}", crate::i18n::t("uso: bento review pr comments <número>")); Ok(()) }
                },
                Some("comment") => match (args.get(3).and_then(|s| s.parse::<u64>().ok()), args.get(4)) {
                    (Some(pr), Some(text)) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        request(json!({ "id": "1", "cmd": "review.pr_comment_add", "cwd": cwd, "pr": pr, "data": text })).await
                    }
                    _ => { eprintln!("{}", crate::i18n::t("uso: bento review pr comment <número> <texto>")); Ok(()) }
                },
                Some("comment-update") => match (
                    args.get(3).and_then(|s| s.parse::<u64>().ok()),
                    args.get(4).and_then(|s| s.parse::<u64>().ok()),
                    args.get(5),
                ) {
                    (Some(id), Some(pr), Some(text)) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        request(json!({ "id": "1", "cmd": "review.pr_comment_update", "cwd": cwd, "pr": pr, "comment_id": id, "data": text })).await
                    }
                    _ => { eprintln!("{}", crate::i18n::t("uso: bento review pr comment-update <id_comentario> <número_pr> <texto>")); Ok(()) }
                },
                Some("comment-delete") => match (
                    args.get(3).and_then(|s| s.parse::<u64>().ok()),
                    args.get(4).and_then(|s| s.parse::<u64>().ok()),
                ) {
                    (Some(id), Some(pr)) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        request(json!({ "id": "1", "cmd": "review.pr_comment_delete", "cwd": cwd, "pr": pr, "comment_id": id })).await
                    }
                    _ => { eprintln!("{}", crate::i18n::t("uso: bento review pr comment-delete <id_comentario> <número_pr>")); Ok(()) }
                },
                Some("submit") => match (args.get(3).and_then(|s| s.parse::<u64>().ok()), args.get(4)) {
                    (Some(pr), Some(event)) => {
                        let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                        let mut body = json!({ "id": "1", "cmd": "review.pr_submit", "cwd": cwd, "pr": pr, "event": event });
                        if let Some(text) = args.get(5) {
                            body["data"] = json!(text);
                        }
                        request(body).await
                    }
                    _ => { eprintln!("{}", crate::i18n::t("uso: bento review pr submit <número> <approve|request-changes|comment> [texto]")); Ok(()) }
                },
                _ => { print_help(); Ok(()) }
            },
            _ => { print_help(); Ok(()) }
        },
        Some("open") => {
            let mut body = json!({ "id": "1", "cmd": "terminal.open" });
            if let Some(cwd) = flag(args, "--cwd") {
                body["cwd"] = json!(cwd);
            }
            request(body).await
        }
        Some("attach") => match args.get(1) {
            Some(id) => attach::attach(id).await,
            None => {
                eprintln!("{}", crate::i18n::t("uso: bento attach <pty_id>"));
                Ok(())
            }
        },
        _ => {
            print_help();
            Ok(())
        }
    }
}

// ── IPC helpers ───────────────────────────────────────────────────────────────



/// Una tarea por línea: rama, qué lleva sin commitear y cómo va respecto a su
/// upstream. Lo que quieres ver de un vistazo antes de entrar en ninguna.
/// `bento lang es|en`: the language every client speaks from now on, the
/// desktop as well (`bento_core::locale`).
fn set_language(code: Option<&String>) -> std::io::Result<()> {
    let Some(locale) = code.and_then(|code| bento_core::locale::Locale::parse(code)) else {
        eprintln!("{}", t("uso: bento lang es|en"));
        return Ok(());
    };
    bento_core::locale::save(locale).map_err(std::io::Error::other)?;
    // Said in the language just chosen.
    println!("{}", crate::i18n::t_in(locale, crate::i18n::n_("✓ Idioma: español")));
    Ok(())
}

/// A task named `name` in the repo at `repo`, made as every client makes it
/// (`tasks.new`: the core's naming, its stack isolated with it).
fn new_task_request(repo: &str, name: &str) -> Value {
    json!({ "id": "1", "cmd": "tasks.new", "cwd": repo, "data": name })
}

/// The task at `path` deleted as every client deletes it (`tasks.delete`:
/// its stack stopped, the branch it is on and its terminals gone).
fn delete_task_request(repo: &str, path: &str, force: bool) -> Value {
    json!({ "id": "1", "cmd": "tasks.delete", "cwd": repo, "path": path, "force": force })
}

/// What the rail shows for each task, in plain lines (`tui::tasks::plain_listing`).
fn print_tasks(data: &Value, repo: &str) {
    let lines = crate::tui::tasks::plain_listing(data, repo);
    if lines.is_empty() {
        println!("{}", t("(sin tareas)"));
        return;
    }
    for line in lines {
        println!("{line}");
    }
}

/// Lo que hay sin commitear, con el porcelain debajo: el recuento dice cuánto
/// falta y las líneas dicen exactamente qué.
fn print_status(data: &Value) {
    let count = |key: &str| data.get(key).and_then(Value::as_u64).unwrap_or(0);
    if count("total") == 0 {
        println!("{}", t("limpio"));
        return;
    }
    let counts: [(&str, &dyn std::fmt::Display); 3] = [("staged", &count("staged")), ("unstaged", &count("unstaged")), ("untracked", &count("untracked"))];
    println!("{}", tf("{staged} en el índice, {unstaged} sin stagear, {untracked} sin trackear", &counts));
    print_text(data.get("raw").and_then(Value::as_str).unwrap_or_default());
}

/// Un commit por línea: el corto, el asunto y quién lo hizo.
fn print_log(data: &Value) {
    let commits = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if commits.is_empty() {
        println!("{}", t("(sin commits)"));
        return;
    }
    for commit in commits {
        let field = |key: &str| commit.get(key).and_then(Value::as_str).unwrap_or("");
        println!("{:<10} {:<60} {}", field("short"), field("subject"), field("author"));
    }
}

/// Los commits a los que pega el cambio que tienes sin commitear, el más
/// probable primero, y por qué: qué ficheros comparten, a quién apunta el blame
/// y cuánto sale cada uno en el historial de esos ficheros.
fn print_fixup_targets(data: &Value) {
    let targets = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if targets.is_empty() {
        println!("{}", t("(sin commits propios donde integrarlo)"));
        return;
    }
    for target in targets {
        let entry = target.get("entry");
        let field = |key: &str| entry.and_then(|e| e.get(key)).and_then(Value::as_str).unwrap_or("");
        let count = |key: &str| target.get(key).and_then(Value::as_u64).unwrap_or(0);
        let overlap = target.get("overlap").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let mut why = Vec::new();
        if !overlap.is_empty() {
            why.push(tf("{count} en común", &[("count", &overlap.len())]));
        }
        if count("blame") > 0 {
            why.push(format!("blame {}", count("blame")));
        }
        if count("history") > 0 {
            why.push(tf("historial {count}", &[("count", &count("history"))]));
        }
        let why = match why.is_empty() {
            true => "—".to_string(),
            false => why.join(" · "),
        };
        println!("{:<10} {:<52} {why}", field("short"), field("subject"));
    }
}

/// Dónde se ha quedado un rebase: el commit, cuántos van y qué está en
/// conflicto. Es lo primero que quieres saber cuando git para.
fn print_rebase_status(data: &Value) {
    if data.get("active").and_then(Value::as_bool) != Some(true) {
        println!("{}", t("(sin rebase en curso)"));
        return;
    }
    let field = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("");
    let num = |key: &str| data.get(key).and_then(Value::as_u64);
    match (num("current"), num("total")) {
        (Some(current), Some(total)) => println!("{}", tf("rebase {current}/{total} sobre {branch}", &[("current", &current.to_string()), ("total", &total.to_string()), ("branch", &field("branch").to_string())])),
        _ => println!("{}", tf("rebase en curso sobre {branch}", &[("branch", &field("branch"))])),
    }
    println!("{}", tf("parado en {commit} {subject}", &[("commit", &field("short")), ("subject", &field("subject"))]));
    let conflicts = data.get("conflicts").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    if conflicts.is_empty() {
        println!("{}", t("sin conflictos — `bento tasks rebase continue` para seguir"));
        return;
    }
    println!("{}", t("en conflicto:"));
    for file in conflicts {
        println!("  {}", file.as_str().unwrap_or(""));
    }
}

/// Los respaldos automáticos de la rama, del más reciente al más viejo.
fn print_backups(data: &Value) {
    let entries = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if entries.is_empty() {
        println!("{}", t("(sin respaldos)"));
        return;
    }
    for entry in entries {
        let field = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("");
        println!("{:<10} {:<52} {}", field("short"), field("subject"), field("reference"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `bento tasks new|rm` make and delete a task as every client does: the
    /// daemon's `tasks.new` (its name rules, its stack isolated) and
    /// `tasks.delete` (stack stopped, branch and terminals gone).
    #[test]
    fn tasks_are_made_and_deleted_as_in_every_client() {
        let made = new_task_request("/r/deitu", "login");
        assert_eq!(made["cmd"], "tasks.new");
        assert_eq!((made["cwd"].as_str(), made["data"].as_str()), (Some("/r/deitu"), Some("login")));

        let deleted = delete_task_request("/r/deitu", "/r/deitu-login", true);
        assert_eq!(deleted["cmd"], "tasks.delete");
        assert_eq!((deleted["path"].as_str(), deleted["force"].as_bool()), (Some("/r/deitu-login"), Some(true)));
    }
}
