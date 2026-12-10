//! Los respaldos automáticos: antes de cualquier operación que reescribe
//! historia, git guarda dónde estaba HEAD. Es lo que convierte un rebase mal
//! salido en un susto en vez de en una pérdida.
//!
//! Un respaldo es una ref (`refs/bento/backups/<rama>`), no una copia: restaurar
//! es mover una ref, y por eso también es reversible.

use serde::Serialize;

use crate::vcs::{current_branch, git_cmd, resolve_git_dir};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub available: bool,
    pub different: Option<bool>,
    pub hash: Option<String>,
    pub short: Option<String>,
    pub subject: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub reference: String,
    pub hash: String,
    pub short: String,
    pub subject: String,
    // u64 en TypeScript sería bigint, y esto es una fecha en milisegundos:
    // number es lo que espera `new Date(...)`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at: u64,
}

pub fn backup_ref_for(path: &str) -> Result<String, String> {
    Ok(format!("refs/bento/backups/{}", current_branch(path)?))
}

pub fn create_history_backup(path: &str) -> Result<String, String> {
    let backup_ref = backup_ref_for(path)?;
    git_cmd(path, &["update-ref", &backup_ref, "HEAD"])?;
    let branch = current_branch(path)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    let history_ref = format!("refs/bento/history/{branch}/{stamp}");
    git_cmd(path, &["update-ref", &history_ref, "HEAD"])?;

    // Keep the history bounded per branch.
    let prefix = format!("refs/bento/history/{branch}");
    if let Ok(refs) = git_cmd(
        path,
        &[
            "for-each-ref",
            "--sort=-refname",
            "--format=%(refname)",
            &prefix,
        ],
    ) {
        for old_ref in refs.lines().skip(20) {
            let _ = git_cmd(path, &["update-ref", "-d", old_ref]);
        }
    }
    Ok(backup_ref)
}


/// El último respaldo automático de la rama, y si difiere de donde estás.
pub fn status(cwd: &str) -> Result<BackupStatus, String> {
    let backup_ref = backup_ref_for(cwd)?;
    let hash = match git_cmd(cwd, &["rev-parse", "--verify", &backup_ref]) {
        Ok(value) => value.trim().to_string(),
        Err(_) => {
            return Ok(BackupStatus {
                available: false,
                different: None,
                hash: None,
                short: None,
                subject: None,
            })
        }
    };
    let head = git_cmd(cwd, &["rev-parse", "HEAD"])?
        .trim()
        .to_string();
    let subject = git_cmd(cwd, &["log", "-1", "--format=%s", &backup_ref])?
        .trim()
        .to_string();
    Ok(BackupStatus {
        available: true,
        different: Some(hash != head),
        short: Some(hash.chars().take(7).collect()),
        hash: Some(hash),
        subject: Some(subject),
    })
}

/// El historial acotado de respaldos, del más reciente al más viejo.
pub fn list(cwd: &str) -> Result<Vec<BackupEntry>, String> {
    let branch = current_branch(cwd)?;
    let prefix = format!("refs/bento/history/{branch}");
    let raw = git_cmd(
        cwd,
        &[
            "for-each-ref",
            "--sort=-refname",
            "--format=%(refname)\x1f%(objectname)\x1f%(objectname:short)\x1f%(subject)",
            &prefix,
        ],
    )?;
    let mut entries = Vec::new();
    for line in raw.lines() {
        let Some(entry) = backup_entry(line) else { continue };
        entries.push(entry);
    }
    Ok(entries)
}

/// One `for-each-ref` line; none when a field is missing or the ref does not
/// end in its creation time.
fn backup_entry(line: &str) -> Option<BackupEntry> {
    let mut parts = line.split('\x1f');
    let reference = parts.next()?.to_string();
    let hash = parts.next()?.to_string();
    let short = parts.next()?.to_string();
    let subject = parts.next().unwrap_or_default().to_string();
    let created_at = reference.rsplit('/').next()?.parse::<u64>().ok()?;
    Some(BackupEntry {
        reference,
        hash,
        short,
        subject,
        created_at,
    })
}

/// Qué cambiaría si restauraras ese respaldo.
pub fn diff(cwd: &str, target: &str) -> Result<String, String> {
    let branch = current_branch(cwd)?;
    let prefix = format!("refs/bento/history/{branch}/");
    if !target.starts_with(&prefix) {
        return Err("invalid backup reference".into());
    }
    git_cmd(cwd, &["diff", "--no-ext-diff", target, "HEAD"])
}

/// Cambia HEAD por el respaldo. Exige un worktree limpio para que no se pueda
/// perder trabajo sin commitear, y guarda el estado que deja como una entrada
/// más del historial: restaurar también se puede deshacer.
pub fn restore(cwd: &str, target: Option<String>) -> Result<(), String> {
    if !git_cmd(cwd, &["status", "--porcelain"])?
        .trim()
        .is_empty()
    {
        return Err("cannot restore backup with uncommitted changes".into());
    }
    if resolve_git_dir(cwd).join("rebase-merge").exists() {
        return Err("cannot restore backup during an active rebase".into());
    }
    let backup_ref = backup_ref_for(cwd)?;
    let branch = current_branch(cwd)?;
    let history_prefix = format!("refs/bento/history/{branch}/");
    let target_ref = target.unwrap_or_else(|| backup_ref.clone());
    if target_ref != backup_ref && !target_ref.starts_with(&history_prefix) {
        return Err("invalid backup reference".into());
    }
    let target_hash = git_cmd(cwd, &["rev-parse", "--verify", &target_ref])?
        .trim()
        .to_string();
    let current = git_cmd(cwd, &["rev-parse", "HEAD"])?
        .trim()
        .to_string();
    // Preserve the state being left as another history entry.
    create_history_backup(cwd)?;
    git_cmd(cwd, &["update-ref", &backup_ref, &current])?;
    git_cmd(cwd, &["reset", "--hard", &target_hash]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn history_backup_points_to_pre_operation_head() {
        let repo = repo("backup");
        commit_file(&repo.0, "one\n", "first");
        let original = run(&repo.0, &["rev-parse", "HEAD"]);
        let backup_ref = create_history_backup(repo.0.to_str().unwrap()).unwrap();
        commit_file(&repo.0, "two\n", "second");
        let saved = run(&repo.0, &["rev-parse", &backup_ref]);
        assert_eq!(saved.trim(), original.trim());
        let history = run(
            &repo.0,
            &["for-each-ref", "--format=%(refname)", "refs/bento/history"],
        );
        assert_eq!(history.lines().count(), 1);
    }
}
