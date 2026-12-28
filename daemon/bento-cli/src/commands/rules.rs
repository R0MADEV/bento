//! `bento rules …`: the rules Bento writes into every task's and review's
//! worktree for its agents. What they are and which a project uses is the
//! daemon's (`rules.*`, `bento_review::rules`); this only asks and prints.
//! A rule is the project's of the folder it runs in, or `--global`: the
//! user's own, given to every project.

use serde_json::{json, Value};

use crate::i18n::{t, tf};
use crate::{current_dir_string, flag, positional, print_text, request, request_data};

const WITH_VALUE: [&str; 2] = ["--cwd", "--for"];

/// The scope of a command: `None` is the global rules.
fn scope(args: &[String]) -> Option<String> {
    let is_global = args.iter().any(|arg| arg == "--global");
    (!is_global).then(|| flag(args, "--cwd").unwrap_or_else(current_dir_string))
}

fn command(cmd: &str, args: &[String]) -> Value {
    let mut req = json!({ "id": "1", "cmd": cmd });
    if let Some(project) = scope(args) {
        req["cwd"] = json!(project);
    }
    req
}

fn usage(text: &str) -> std::io::Result<()> {
    eprintln!("{text}");
    Ok(())
}

pub(crate) async fn run(args: &[String]) -> std::io::Result<()> {
    let names = positional(args, 2, &WITH_VALUE);
    let name = names.first().map(|name| name.as_str());
    match (args.get(1).map(String::as_str), name) {
        (None | Some("list") | Some("ls"), _) => list(args).await,

        (Some("show") | Some("cat"), Some(name)) => {
            let mut req = command("rules.get", args);
            req["title"] = json!(name);
            print_text(request_data(req).await?.as_str().unwrap_or_default());
            Ok(())
        }
        (Some("show") | Some("cat"), None) => usage(t("uso: bento rules show <nombre> [--global]")),

        // The text arrives on stdin: a rule is long text, not an argument.
        (Some("write"), Some(name)) => {
            let mut content = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut content)?;
            save(args, name, &content).await
        }
        (Some("write"), None) => usage(t("uso: bento rules write <nombre> [--global] < fichero")),

        (Some("edit"), Some(name)) => edit(args, name).await,
        (Some("edit"), None) => usage(t("uso: bento rules edit <nombre> [--global]")),

        (Some("rm") | Some("delete"), Some(name)) => {
            let mut req = command("rules.delete", args);
            req["title"] = json!(name);
            request(req).await
        }
        (Some("rm") | Some("delete"), None) => usage(t("uso: bento rules rm <nombre> [--global]")),

        (Some("use"), Some(name)) => choose(args, name, true).await,
        (Some("drop"), Some(name)) => choose(args, name, false).await,
        (Some("use") | Some("drop"), None) => usage(t("uso: bento rules use|drop <nombre> --for task|review")),

        (Some("apply"), _) => apply(args).await,

        _ => { crate::print_help(); Ok(()) }
    }
}

/// The global rules, and the project's own with what its tasks and reviews use.
async fn list(args: &[String]) -> std::io::Result<()> {
    let project = flag(args, "--cwd").unwrap_or_else(current_dir_string);
    let view = request_data(json!({ "id": "1", "cmd": "rules.overview", "cwd": project })).await?;
    let names = |key: &str| -> Vec<String> {
        view[key].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|name| name.as_str().map(str::to_string)).collect()
    };
    let position = |kind: &str, name: &str| -> String {
        let choices = view[kind].as_array().map(Vec::as_slice).unwrap_or_default();
        let chosen = choices.iter().find(|choice| choice["name"] == name).and_then(|choice| choice["position"].as_u64());
        chosen.map(|at| at.to_string()).unwrap_or_else(|| "-".into())
    };

    println!("{}", t("Globales (todos los proyectos)"));
    let global = names("global");
    if global.is_empty() {
        println!("  {}", t("(sin reglas globales)"));
    }
    for name in global {
        println!("  {name}");
    }

    // From a task's worktree it is its project's: the daemon says which.
    let shown = view["current"].as_str().unwrap_or(&project);
    println!("\n{}", tf("Proyecto {path}", &[("path", &shown)]));
    let own = names("project");
    if own.is_empty() {
        println!("  {}", t("(sin reglas propias)"));
        return Ok(());
    }
    println!("  {:<40} {:>6} {:>6}", "", t("tareas"), t("review"));
    for name in own {
        println!("  {name:<40} {:>6} {:>6}", position("task", &name), position("review", &name));
    }
    Ok(())
}

async fn save(args: &[String], name: &str, content: &str) -> std::io::Result<()> {
    let mut req = command("rules.save", args);
    req["title"] = json!(name);
    req["data"] = json!(content);
    request(req).await
}

/// Opens the rule (empty if new) in `$EDITOR` and saves what is left on exit.
async fn edit(args: &[String], name: &str) -> std::io::Result<()> {
    let mut get = command("rules.get", args);
    get["title"] = json!(name);
    let current = request_data(get).await.ok().and_then(|text| text.as_str().map(str::to_string)).unwrap_or_default();
    let file = std::env::temp_dir().join(format!("bento-rule-{}-{name}.md", std::process::id()));
    std::fs::write(&file, &current)?;
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".into());
    let status = std::process::Command::new(&editor).arg(&file).status()?;
    let edited = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    if !status.success() {
        return usage(t("el editor terminó con error: la regla no se ha guardado"));
    }
    let edited = edited?;
    if edited == current {
        return Ok(());
    }
    save(args, name, &edited).await
}

async fn choose(args: &[String], name: &str, chosen: bool) -> std::io::Result<()> {
    let Some(kind) = flag(args, "--for").filter(|kind| kind == "task" || kind == "review") else {
        return usage(t("uso: bento rules use|drop <nombre> --for task|review"));
    };
    let project = flag(args, "--cwd").unwrap_or_else(current_dir_string);
    let choice = json!({ "kind": kind, "name": name, "chosen": chosen }).to_string();
    request(json!({ "id": "1", "cmd": "rules.choose", "cwd": project, "data": choice })).await
}

/// Writes the project's task rules again into its open tasks.
async fn apply(args: &[String]) -> std::io::Result<()> {
    let project = flag(args, "--cwd").unwrap_or_else(current_dir_string);
    let rows = request_data(json!({ "id": "1", "cmd": "rules.applyOpen", "cwd": project })).await?;
    for row in rows.as_array().map(Vec::as_slice).unwrap_or_default() {
        let path = row["path"].as_str().unwrap_or_default();
        match row["error"].as_str() {
            Some(error) => println!("{path}: {error}"),
            None if row["applied"]["codexOverLimit"] == true => println!("{path}: {}", t("escritas; pasan de 32 KiB para Codex")),
            None => println!("{path}: {}", t("escritas")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn a_rule_is_the_projects_of_cwd_unless_global() {
        let project = command("rules.get", &args(&["rules", "show", "ivoz", "--cwd", "/code/ivoz"]));
        assert_eq!(project["cwd"], "/code/ivoz");

        let global = command("rules.get", &args(&["rules", "show", "agents", "--global"]));
        assert!(global.get("cwd").is_none(), "no cwd is the global rules: {global}");
    }

    #[test]
    fn the_name_is_found_past_flags_that_take_a_value() {
        let given = args(&["rules", "use", "--for", "review", "ivoz-additions"]);
        assert_eq!(positional(&given, 2, &WITH_VALUE), vec!["ivoz-additions"]);
    }
}
