//! `bento docker …`: containers and isolated dev environments.

use serde_json::{json, Value};

use crate::{current_dir_string, flag, positional, print_help, print_text, request, request_data};
use crate::i18n::{t, tf};

pub(crate) async fn run(args: &[String]) -> std::io::Result<()> {
    match args.get(1).map(String::as_str) {
        None | Some("ps") | Some("list") => {
            let data = request_data(json!({ "id": "1", "cmd": "docker.list" })).await?;
            print_containers(&data);
            Ok(())
        }
        Some("logs") => match log_container(args) {
            Some(container) => {
                let tail = flag(args, "--tail").and_then(|t| t.parse::<u32>().ok()).unwrap_or(200);
                let is_live = args.iter().any(|arg| arg == "-f" || arg == "--follow");
                if is_live {
                    return follow(container, tail).await;
                }
                let data = request_data(json!({ "id": "1", "cmd": "docker.logs", "data": container, "rows": tail })).await?;
                print_text(data.as_str().unwrap_or_default());
                Ok(())
            }
            None => { eprintln!("{}", crate::i18n::t("uso: bento docker logs <contenedor> [--tail <n>] [-f]")); Ok(()) }
        },
        Some(action @ ("start" | "stop" | "restart")) => match args.get(2) {
            Some(container) => request(json!({ "id": "1", "cmd": format!("docker.{action}"), "data": container })).await,
            None => { eprintln!("{}", crate::i18n::tf("uso: bento docker {action} <contenedor>", &[("action", &action)])); Ok(()) }
        },

        // Isolates the worktree's docker-compose.yml (its own subnet, names and
        // ports) so its stack can coexist with the main repo's.
        Some("isolate") => {
            let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
            let data = request_data(json!({ "id": "1", "cmd": "docker.isolate", "cwd": cwd })).await?;
            print_isolate(&data);
            Ok(())
        }

        // Starts the worktree's stack, as the desktop's ▶ does.
        Some("up") => {
            let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
            request_data(json!({ "id": "1", "cmd": "docker.up", "cwd": cwd })).await?;
            println!("{}", t("stack arrancado"));
            Ok(())
        }

        Some("devcontainers") => {
            let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
            let data = request_data(json!({ "id": "1", "cmd": "docker.devcontainers", "cwd": cwd })).await?;
            let dirs = data.as_array().map(Vec::as_slice).unwrap_or_default();
            if dirs.is_empty() {
                println!("{}", t("(sin devcontainers)"));
            }
            for dir in dirs {
                println!("{}", dir.as_str().unwrap_or_default());
            }
            Ok(())
        }

        Some("prepare") => {
            let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
            let body = json!({
                "id": "1",
                "cmd": "docker.devcontainer_isolate",
                "cwd": cwd,
                "data": flag(args, "--project").unwrap_or_default(),
                "recipes_dir": flag(args, "--recipes"),
                "path": flag(args, "--devcontainer"),
                "force": args.iter().any(|arg| arg == "--allow-tracked"),
            });
            let data = request_data(body).await?;
            print_isolate(&data);
            print_recipe(&data);
            Ok(())
        }

        Some("urls") => {
            let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
            let data = request_data(json!({
                "id": "1", "cmd": "docker.devcontainer_urls",
                "cwd": cwd, "path": flag(args, "--devcontainer"),
            })).await?;
            print_urls(&data);
            Ok(())
        }

        Some("recipe") => match args.get(2).map(String::as_str) {
            Some("status") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({
                    "id": "1", "cmd": "docker.recipe_status",
                    "cwd": cwd, "path": flag(args, "--devcontainer"),
                })).await?;
                if data.is_null() {
                    println!("{}", t("(sin receta aplicada)"));
                    return Ok(());
                }
                print_recipe_result(&data);
                Ok(())
            }
            Some("preview") => {
                let cwd = flag(args, "--cwd").unwrap_or_else(current_dir_string);
                let data = request_data(json!({
                    "id": "1", "cmd": "docker.recipe_preview", "cwd": cwd,
                    "data": flag(args, "--project").unwrap_or_default(),
                    "recipes_dir": flag(args, "--recipes"),
                })).await?;
                print_preview(&data);
                Ok(())
            }
            _ => { eprintln!("{}", crate::i18n::t("uso: bento docker recipe status|preview [--project <clave>] [--recipes <dir>]")); Ok(()) }
        },

        _ => { print_help(); Ok(()) }
    }
}

/// The container named, wherever its options go: `logs -f web` as `logs web -f`.
fn log_container(args: &[String]) -> Option<&String> {
    positional(args, 2, &["--tail"]).into_iter().find(|arg| !arg.starts_with('-'))
}

/// Prints a container's log as it is written, until it stops or Ctrl+C.
async fn follow(container: &str, tail: u32) -> std::io::Result<()> {
    let (tx, mut lines) = tokio::sync::mpsc::channel(256);
    let _follow = bento_docker::log_follow::container(container, tail, bento_docker::log_follow::one_by_one(move |line| tx.blocking_send(line).is_ok())).map_err(std::io::Error::other)?;
    while let Some(line) = lines.recv().await {
        print_text(&format!("{}\n", line.text));
    }
    Ok(())
}

fn print_containers(data: &Value) {
    let containers = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if containers.is_empty() {
        println!("{}", t("(sin contenedores)"));
        return;
    }
    for container in containers {
        let field = |key: &str| container.get(key).and_then(Value::as_str).unwrap_or("");
        let mark = if field("state") == "running" { "●" } else { "○" };
        println!(
            "{mark} {:<26} {:<26} {:<22} {}",
            field("name"), field("image"), field("status"), field("project"),
        );
    }
}

fn print_isolate(data: &Value) {
    match data.get("subnet").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(subnet) => println!("{}", tf("subred: {subnet}", &[("subnet", &subnet)])),
        None => println!("{}", t("subred: (la asigna Docker)")),
    }
    print_urls(data.get("urls").unwrap_or(&Value::Null));
}

fn print_urls(data: &Value) {
    let urls = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if urls.is_empty() {
        println!("{}", t("(sin puertos publicados)"));
        return;
    }
    for entry in urls {
        let field = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("");
        println!("{:<20} {}", field("service"), field("url"));
    }
}

fn print_recipe(data: &Value) {
    let Some(recipe) = data.get("recipe").filter(|value| !value.is_null()) else {
        return;
    };
    print_recipe_result(recipe);
}

fn print_recipe_result(recipe: &Value) {
    let list = |key: &str| {
        recipe.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
            .iter().filter_map(Value::as_str).collect::<Vec<_>>()
    };
    println!("{}", tf("receta: {key}", &[("key", &recipe.get("projectKey").and_then(Value::as_str).unwrap_or("?"))]));
    for (label, key) in [("aplicado", "applied"), ("omitido", "skipped"), ("error", "errors")] {
        for entry in list(key) {
            println!("  {label}: {entry}");
        }
    }
}

fn print_preview(data: &Value) {
    let exists = data.get("recipeExists").and_then(Value::as_bool).unwrap_or(false);
    let dir = data.get("recipeDir").and_then(Value::as_str).unwrap_or(t("(sin directorio)"));
    let found = if exists { t("receta encontrada: {dir}") } else { t("receta ausente: {dir}") };
    println!("{}", found.replace("{dir}", dir));
    for file in data.get("files").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
        let field = |key: &str| file.get(key).and_then(Value::as_str).unwrap_or("");
        let tracked = if file.get("tracked").and_then(Value::as_bool).unwrap_or(false) { t(" (versionado)") } else { "" };
        println!("  {:<10} {}{tracked}", field("action"), field("path"));
    }
    for warning in data.get("warnings").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
        let field = |key: &str| text_field(warning, key);
        let said = format!("{} {}{}", field("kind"), field("path"), field("message"));
        let said = said.trim();
        println!("{}", tf("  aviso: {warning}", &[("warning", &said)]));
    }
}

// A text field of a JSON answer; empty when it has none.
fn text_field<'a>(value: &'a Value, key: &str) -> &'a str {
    let Some(found) = value.get(key) else { return "" };
    found.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_container_is_found_wherever_the_options_go() {
        for typed in ["docker logs web", "docker logs -f web", "docker logs --tail 5 web -f", "docker logs web --follow"] {
            let args: Vec<String> = typed.split(' ').map(String::from).collect();
            assert_eq!(log_container(&args).map(String::as_str), Some("web"), "{typed}");
        }
        assert_eq!(log_container(&["docker".into(), "logs".into(), "-f".into()]), None);
    }
}
