//! Shared atomic persistence helpers for local JSON documents.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) enum AtomicWriteError {
    CreateDir,
    Write,
    Replace,
}

/// Atomically replaces `path` via a per-process temp file in the same
/// directory, `sync_all`, and rename. A failure removes the temp file and
/// leaves the previous document intact.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AtomicWriteError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| AtomicWriteError::CreateDir)?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| AtomicWriteError::Write)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err(AtomicWriteError::Write);
    }
    std::fs::rename(&temp, path).map_err(|_| {
        let _ = std::fs::remove_file(&temp);
        AtomicWriteError::Replace
    })
}

/// Moves a corrupt file aside to `<stem>.corrupt-<millis>.json` using the
/// same unused-name primitive as the profile lease.
pub(crate) fn backup_corrupt(path: &Path, stem: &str) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let backup = path.with_file_name(format!("{stem}.corrupt-{stamp}.json"));
    crate::preview_profile::move_to_unused(path, &backup)
        .ok()
        .map(|_| backup)
}
