//! Delete and rename act on the entry a path names: on a link itself, never on what it leads to,
//! and never on top of another entry.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::resolve_request_path;

type Refused = (String, &'static str);

/// `path` with its folder resolved and its own name kept as it was sent, so a link at the end is
/// the link, and a rename that only changes the case of a name still has the new name.
pub(super) fn resolve_entry_path(path: &Path) -> Result<PathBuf, Refused> {
    let plain: PathBuf = path.components().collect();
    match (plain.parent(), plain.file_name()) {
        (Some(folder), Some(name)) if !folder.as_os_str().is_empty() => {
            let entry = resolve_request_path(folder)?.join(name);
            // Only the folder was checked so far, and the name may not exist yet.
            if crate::web::host_secrets::snapshot().covers(&entry) {
                tracing::warn!("[Security] a file route refused a host credential path");
                return Err((
                    "this path holds a host credential and is not served".to_string(),
                    "FORBIDDEN",
                ));
            }
            Ok(entry)
        }
        _ => resolve_request_path(path),
    }
}

/// The entry to delete or move. Only a link keeps its own name: any other entry is resolved
/// whole, so the checks for credentials and project roots see the name the disk has for it.
pub(super) fn resolve_existing_entry(path: &Path) -> Result<PathBuf, Refused> {
    let entry = resolve_entry_path(path)?;
    match fs::symlink_metadata(&entry) {
        Ok(found) if found.file_type().is_symlink() => Ok(entry),
        _ => resolve_request_path(path),
    }
}

/// Remove the entry at `path`. A folder with something in it needs `recursive`.
pub(super) fn remove(path: &Path, recursive: bool) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_symlink() {
        return remove_link(path, &kind);
    }
    match (kind.is_dir(), recursive) {
        (true, true) => fs::remove_dir_all(path),
        (true, false) => fs::remove_dir(path),
        (false, _) => fs::remove_file(path),
    }
}

#[cfg(windows)]
fn remove_link(path: &Path, kind: &fs::FileType) -> io::Result<()> {
    use std::os::windows::fs::FileTypeExt;
    if kind.is_symlink_dir() {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(not(windows))]
fn remove_link(path: &Path, _: &fs::FileType) -> io::Result<()> {
    fs::remove_file(path)
}

/// Move the entry `from` to `to`, unless something else is there. `fs::rename` would replace it
/// without a word. Between the check and the move is a short gap: a file made in it is replaced.
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::symlink_metadata(from)?;
    let free = from == to || fs::symlink_metadata(to).is_err() || is_another_spelling(from, to)?;
    if !free {
        let name = to.file_name().unwrap_or(to.as_os_str()).to_string_lossy();
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("\"{name}\" already exists"),
        ));
    }
    fs::rename(from, to)
}

/// Whether `to`, which can be opened, is only another spelling of `from`: on a disk that ignores
/// case, `A.txt` opens `a.txt`. The folder then lists the old name alone. Where both names are
/// listed they are two entries, also as two hard links of one file.
fn is_another_spelling(from: &Path, to: &Path) -> io::Result<bool> {
    let (Some(folder), Some(name)) = (to.parent(), to.file_name()) else {
        return Ok(false);
    };
    let folded = |path: &Path| path.to_string_lossy().to_lowercase();
    if from.parent() != Some(folder) || folded(from) != folded(to) {
        return Ok(false);
    }
    for entry in fs::read_dir(folder)? {
        if entry?.file_name() == name {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
