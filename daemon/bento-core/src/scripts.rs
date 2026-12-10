//! The scripts in the folders a user points at, and the line that runs each:
//! found and worded here, not in the app that lists them.

use std::fs;
use std::io::Read;
use std::path::Path;

/// Each script extension and the interpreter that runs it.
const INTERPRETERS: [(&str, &str); 8] = [
    ("sh", "bash"), ("bash", "bash"), ("zsh", "zsh"), ("fish", "fish"),
    ("py", "python3"), ("js", "node"), ("rb", "ruby"), ("pl", "perl"),
];
const SKIP_DIRS: [&str; 6] = ["node_modules", "target", "dist", "build", "vendor", ".next"];
const DEPTH: usize = 5;

/// A script found, with the command line that runs it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ScriptFile {
    pub name: String,
    pub path: String,
    /// The folder it was found under (one of those asked about).
    pub dir: String,
    pub command: String,
}

/// The scripts under `dirs`, five folders deep, skipping hidden and build folders.
pub fn list(dirs: &[String]) -> Vec<ScriptFile> {
    let mut found = Vec::new();
    for dir in dirs {
        let path = Path::new(dir);
        if !path.is_dir() {
            continue;
        }
        walk(path, dir, DEPTH, &mut found);
    }
    found
}

fn walk(dir: &Path, base: &str, depth: usize, found: &mut Vec<ScriptFile>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            let is_skipped = name.starts_with('.') || SKIP_DIRS.contains(&name.as_str());
            if !is_skipped {
                walk(&path, base, depth - 1, found);
            }
            continue;
        }
        if !is_script(&path) {
            continue;
        }
        let path = path.to_string_lossy().to_string();
        found.push(ScriptFile { command: command_line(&path), name, path, dir: base.to_string() });
    }
}

fn is_script(path: &Path) -> bool {
    if interpreter_of(&path.to_string_lossy()).is_some() {
        return true;
    }
    // Extensionless but executable with a shebang: a real script, not a binary.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(meta) = path.metadata() else { return false };
        let is_executable = meta.is_file() && meta.permissions().mode() & 0o111 != 0;
        return is_executable && starts_with_shebang(path);
    }
    #[allow(unreachable_code)]
    false
}

fn starts_with_shebang(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else { return false };
    let mut head = [0u8; 2];
    file.read_exact(&mut head).is_ok() && &head == b"#!"
}

fn interpreter_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_lowercase();
    for (known, interpreter) in INTERPRETERS {
        if known == ext {
            return Some(interpreter);
        }
    }
    None
}

/// `text` as one shell word, whatever it holds.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The line that runs the script at `path`: its interpreter by extension, the
/// path quoted so no character in it runs as code.
pub fn command_line(path: &str) -> String {
    let quoted = shell_quote(path);
    match interpreter_of(path) {
        Some(interpreter) => format!("{interpreter} {quoted}"),
        None => quoted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_script_runs_with_its_interpreter() {
        assert_eq!(command_line("/x/deploy.sh"), "bash '/x/deploy.sh'");
        assert_eq!(command_line("/x/seed.py"), "python3 '/x/seed.py'");
        assert_eq!(command_line("/x/env.fish"), "fish '/x/env.fish'");
        assert_eq!(command_line("/x/report.pl"), "perl '/x/report.pl'");
        assert_eq!(command_line("/x/run"), "'/x/run'", "no extension: it runs itself");
    }

    #[test]
    fn no_character_in_a_path_runs_as_code() {
        assert_eq!(command_line(r#"/x/it's $HOME `id` "q".sh"#), r#"bash '/x/it'\''s $HOME `id` "q".sh'"#);
    }

    #[test]
    fn scripts_are_found_but_not_in_hidden_or_build_folders() {
        let dir = std::env::temp_dir().join(format!("bento-scripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["node_modules", ".git", "tools"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in ["a.sh", "node_modules/b.sh", ".git/c.sh", "tools/d.py", "readme.md"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let root = dir.to_string_lossy().to_string();

        let mut names = Vec::new();
        for script in list(std::slice::from_ref(&root)) {
            assert_eq!(script.dir, root);
            names.push(script.name);
        }
        names.sort();
        assert_eq!(names, ["a.sh", "d.py"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
