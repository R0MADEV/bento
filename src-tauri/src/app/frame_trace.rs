//! The desktop's slow frames, written where they can be read afterwards.
//! Only while `~/.bento/trace-frames` exists: it measures, it isn't a feature.

use std::io::Write;
use std::path::PathBuf;

fn bento_dir() -> Option<PathBuf> {
    Some(bento_core::home_dir()?.join(".bento"))
}

/// Whether slow frames are being traced.
#[tauri::command(async)]
pub fn frame_trace_enabled() -> bool {
    bento_dir().is_some_and(|dir| dir.join("trace-frames").exists())
}

/// Appends traced lines to `~/.bento/frames.log`.
#[tauri::command(async)]
pub fn frame_trace_write(lines: Vec<String>) -> Result<(), String> {
    let dir = bento_dir().ok_or("no home")?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("frames.log"))
        .map_err(|e| e.to_string())?;
    for line in lines {
        writeln!(file, "{line}").map_err(|e| e.to_string())?;
    }
    Ok(())
}
