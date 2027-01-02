//! Move a private `skills` directory of an Account into the shared one on
//! Unix. Codex creates `skills/.system` in every home, so Accounts made
//! before Troupe created the shared `skills` directory have a private copy.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::links::{ensure_real_dir_under, free_migrating_name, recently_modified, same_content};

const SKILLS: &str = "skills";
/// Cache of the skills built into Codex. Codex writes it again when it is
/// missing.
const SYSTEM: &str = ".system";
const IN_USE_WINDOW: Duration = Duration::from_secs(30);

/// Replace the private `account/skills` with a link to `shared`.
///
/// Each top-level entry moves whole, so file modes and symlinks survive and
/// two versions of one skill never mix. An entry identical to the shared one
/// is dropped. A different entry with a taken name stays in
/// `account/skills.private-backup`. Returns `true` when the link is in place.
pub(super) fn migrate(shared: &Path, account: &Path) -> bool {
    match try_migrate(shared, account) {
        Ok(done) => done,
        Err(error) => {
            log::warn!(
                "[codex-accounts] could not migrate private skills ({:?}); no user file was deleted",
                error.kind()
            );
            false
        }
    }
}

/// Finish a migration that a stopped process left half done. Call it once
/// `account/skills` is a link.
pub(super) fn finish_interrupted(shared: &Path, account: &Path) {
    let Ok(entries) = fs::read_dir(account) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != "skills.migrating" && !name.starts_with("skills.migrating-") {
            continue;
        }
        let aside = entry.path();
        if ensure_real_dir_under(&aside, account).is_err() {
            continue;
        }
        log::info!("[codex-accounts] finishing an interrupted skills migration");
        match move_entries(&aside, shared, &account.join(SKILLS), &mut Vec::new()) {
            Ok(()) => remove_leftover(&aside, account),
            Err(error) => log::warn!(
                "[codex-accounts] could not finish the skills migration ({:?})",
                error.kind()
            ),
        }
    }
}

fn try_migrate(shared: &Path, account: &Path) -> io::Result<bool> {
    let private = account.join(SKILLS);
    ensure_real_dir_under(&private, account)?;
    if fs::canonicalize(&private)? == fs::canonicalize(shared)? {
        return Ok(false);
    }
    for name in user_entries(&private)? {
        let entry = private.join(&name);
        let meta = fs::symlink_metadata(&entry)?;
        let recent = if meta.is_dir() {
            recently_modified(&entry, IN_USE_WINDOW)
        } else {
            meta.is_file()
                && meta
                    .modified()?
                    .elapsed()
                    .map_or(true, |age| age < IN_USE_WINDOW)
        };
        if recent {
            log::warn!(
                "[codex-accounts] private skills changed just now; skipping the migration this time"
            );
            return Ok(false);
        }
    }

    let aside = free_migrating_name(account, SKILLS)
        .ok_or_else(|| io::Error::other("no free temporary name"))?;
    log::info!("[codex-accounts] migrating private skills into the shared directory");
    // Set the directory aside first, so nothing new lands in it while its
    // entries move.
    fs::rename(&private, &aside)?;
    if let Err(error) = symlink(shared, &private) {
        restore(&aside, &private);
        return Err(error);
    }

    let mut moved = Vec::new();
    if let Err(error) = move_entries(&aside, shared, &private, &mut moved) {
        for name in &moved {
            if let Err(undo) = fs::rename(shared.join(name), aside.join(name)) {
                log::error!(
                    "[codex-accounts] could not move a skill back ({:?}); it stays in the shared directory",
                    undo.kind()
                );
            }
        }
        let _ = fs::remove_file(&private);
        restore(&aside, &private);
        return Err(error);
    }
    remove_leftover(&aside, account);
    log::info!(
        "[codex-accounts] migrated private skills to a shared link ({} moved)",
        moved.len()
    );
    Ok(true)
}

/// Delete what is left: the system cache and copies of shared entries.
fn remove_leftover(aside: &Path, account: &Path) {
    let removed = ensure_real_dir_under(aside, account).and_then(|()| fs::remove_dir_all(aside));
    if let Err(error) = removed {
        log::warn!(
            "[codex-accounts] linked skills, but could not delete the leftover cache ({:?})",
            error.kind()
        );
    }
}

fn restore(aside: &Path, private: &Path) {
    if let Err(error) = fs::rename(aside, private) {
        log::error!(
            "[codex-accounts] could not restore private skills ({:?}); they are in skills.migrating",
            error.kind()
        );
    }
}

fn user_entries(dir: &Path) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        if name != SYSTEM {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn move_entries(
    aside: &Path,
    shared: &Path,
    private: &Path,
    moved: &mut Vec<OsString>,
) -> io::Result<()> {
    let mut backup: Option<PathBuf> = None;
    let mut kept = Vec::new();
    let result = (|| {
        for name in user_entries(aside)? {
            let from = aside.join(&name);
            let to = shared.join(&name);
            match fs::symlink_metadata(&to) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::rename(&from, &to)?;
                    moved.push(name.clone());
                    rebase_links(&to, &private.join(&name), &to)?;
                }
                Err(error) => return Err(error),
                Ok(_) if same_entry(&from, &to)? => {}
                Ok(_) => {
                    let dir = match &backup {
                        Some(dir) => dir.clone(),
                        None => {
                            let dir = free_backup(aside)?;
                            fs::create_dir(&dir)?;
                            backup = Some(dir.clone());
                            dir
                        }
                    };
                    fs::rename(&from, dir.join(&name))?;
                    kept.push(name);
                }
            }
        }
        Ok(())
    })();
    if let Some(dir) = &backup {
        if result.is_err() {
            for name in &kept {
                let _ = fs::rename(dir.join(name), aside.join(name));
            }
            let _ = fs::remove_dir(dir);
        } else {
            log::warn!(
                "[codex-accounts] {} private skill(s) differ from the shared ones; kept in a skills.private-backup directory of the account",
                kept.len()
            );
        }
    }
    result
}

fn free_backup(aside: &Path) -> io::Result<PathBuf> {
    (1..=100)
        .map(|n| {
            aside.with_file_name(if n == 1 {
                format!("{SKILLS}.private-backup")
            } else {
                format!("{SKILLS}.private-backup-{n}")
            })
        })
        .find(|path| fs::symlink_metadata(path).is_err())
        .ok_or_else(|| io::Error::other("no free backup name"))
}

/// Rewrite relative symlinks under `path` that point outside `top`, so they
/// name the same target as they did from `original`.
fn rebase_links(path: &Path, original: &Path, top: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            rebase_links(&entry.path(), &original.join(entry.file_name()), top)?;
        }
    } else if meta.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        if target.is_relative() {
            let (Some(now), Some(before)) = (path.parent(), original.parent()) else {
                return Ok(());
            };
            if !normalize(&now.join(&target)).starts_with(normalize(top)) {
                let absolute = normalize(&before.join(&target));
                let temp = path.with_file_name(format!(".relink-{}", uuid::Uuid::new_v4()));
                symlink(absolute, &temp)?;
                if let Err(error) = fs::rename(&temp, path) {
                    let _ = fs::remove_file(&temp);
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}

/// Resolve `.` and `..` without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Whether two entries hold the same files and links.
fn same_entry(a: &Path, b: &Path) -> io::Result<bool> {
    let (left, right) = (fs::symlink_metadata(a)?, fs::symlink_metadata(b)?);
    if left.file_type() != right.file_type() {
        return Ok(false);
    }
    if left.file_type().is_symlink() {
        return Ok(fs::read_link(a)? == fs::read_link(b)?);
    }
    if left.is_file() {
        return same_content(a, b);
    }
    if !left.is_dir() {
        return Ok(false);
    }
    let names = |dir: &Path| -> io::Result<Vec<OsString>> {
        let mut names = fs::read_dir(dir)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    };
    let children = names(a)?;
    if children != names(b)? {
        return Ok(false);
    }
    for child in children {
        if !same_entry(&a.join(&child), &b.join(&child))? {
            return Ok(false);
        }
    }
    Ok(true)
}
