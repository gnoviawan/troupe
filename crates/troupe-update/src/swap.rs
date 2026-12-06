//! Atomic binary swap with rollback: `<bin>.new` -> fsync -> current to `<bin>.old` -> `.new`
//! to current.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

/// Sibling path: `<binary>.new` / `<binary>.old` (ASCII suffix append).
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", path.to_string_lossy()))
}

/// Atomically replace `binary_path` with `new_bytes`, keeping the previous
/// binary at `<binary>.old` for rollback. Writes `<binary>.new`, fsyncs, then
/// renames current → `.old` and `.new` → current; if the second rename fails
/// the `.old` is restored so the deployment is never left without a binary.
/// On Unix the new binary is made executable.
pub fn atomic_swap(binary_path: &Path, new_bytes: &[u8]) -> Result<PathBuf> {
    let new_path = sibling(binary_path, ".new");
    let old_path = sibling(binary_path, ".old");
    // Capture the running binary's mode before renaming it away so the promoted
    // file inherits the operator's chosen permissions (not a hardcoded 0o755).
    let prev_mode = preserved_mode(binary_path);

    {
        let mut file = std::fs::File::create(&new_path)
            .with_context(|| format!("failed to create {}", new_path.display()))?;
        use std::io::Write;
        file.write_all(new_bytes)
            .with_context(|| format!("failed to write {}", new_path.display()))?;
        // Durability: the downloaded bytes must reach disk before the rename.
        file.sync_all()
            .with_context(|| format!("failed to fsync {}", new_path.display()))?;
    }

    // Drop a stale `.old` from a prior (aborted) swap so the rename below lands.
    if old_path.exists() {
        std::fs::remove_file(&old_path)
            .with_context(|| format!("remove stale {}", old_path.display()))?;
    }

    // Preserve the running binary for rollback before promoting the new one.
    if binary_path.exists() {
        std::fs::rename(binary_path, &old_path).with_context(|| {
            format!("rename {} -> {}", binary_path.display(), old_path.display())
        })?;
    }

    // Promote `.new` → current. If this fails, restore `.old` so a binary always
    // exists at `binary_path` (never brick the deployment mid-swap). If the
    // restore ALSO fails, the deployment has no binary — surface that
    // double-failure loudly instead of silently swallowing it.
    if let Err(e) = std::fs::rename(&new_path, binary_path) {
        match std::fs::rename(&old_path, binary_path) {
            Ok(()) => {}
            Err(restore_err) => {
                eprintln!(
                    "troupe-server self-update: CRITICAL — promote {} -> {} failed ({e}) \
                     AND restore {} -> {} also failed ({restore_err}); \
                     no binary at {} — recover the `.old` file manually",
                    new_path.display(),
                    binary_path.display(),
                    old_path.display(),
                    binary_path.display(),
                    binary_path.display()
                );
            }
        }
        return Err(e).with_context(|| {
            format!("rename {} -> {}", new_path.display(), binary_path.display())
        });
    }

    make_executable(binary_path, prev_mode)?;
    Ok(old_path)
}

/// Restore the previous binary from `<binary>.old` (manual rollback path).
pub fn restore_previous(binary_path: &Path, old_path: &Path) -> Result<()> {
    if !old_path.exists() {
        bail!("no previous binary at {} to restore", old_path.display());
    }
    let prev_mode = preserved_mode(old_path);
    std::fs::rename(old_path, binary_path).with_context(|| {
        format!(
            "restore {} -> {}",
            old_path.display(),
            binary_path.display()
        )
    })?;
    make_executable(binary_path, prev_mode)?;
    Ok(())
}

/// What `replace_file` did at a path, so a rollback can undo exactly that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Swapped {
    /// A file was there; it now sits at `backup` (`<path>.old`).
    Replaced { backup: PathBuf },
    /// Nothing was there; the file is new.
    Created,
}

/// The file name for messages; never the folder, which can carry a user name.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned())
}

/// `atomic_swap` for a client that redacts paths (Rune's own updater): the same `.new` ->
/// fsync -> `.old` -> promote order, but every message names only the file, nothing is printed,
/// and the result says whether a file was replaced or created so `rollback` can undo it.
pub fn replace_file(path: &Path, new_bytes: &[u8]) -> Result<Swapped> {
    replace_file_with(path, new_bytes, set_mode)
}

/// `replace_file` with the mode setter passed in, so a test can make it fail.
pub(crate) fn replace_file_with(
    path: &Path,
    new_bytes: &[u8],
    set_mode: impl Fn(&Path, Option<u32>) -> std::io::Result<()>,
) -> Result<Swapped> {
    let name = file_label(path);
    let new_path = sibling(path, ".new");
    let old_path = sibling(path, ".old");
    let prev_mode = preserved_mode(path);

    let written = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::create(&new_path)?;
        file.write_all(new_bytes)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new_path);
        return Err(anyhow!(e).context(format!("cannot write the new {name}")));
    }

    if old_path.exists() {
        if let Err(e) = std::fs::remove_file(&old_path) {
            let _ = std::fs::remove_file(&new_path);
            return Err(anyhow!(e).context(format!("cannot remove an earlier {name}.old")));
        }
    }

    let existed = path.exists();
    if existed {
        if let Err(e) = std::fs::rename(path, &old_path) {
            let _ = std::fs::remove_file(&new_path);
            return Err(anyhow!(e).context(format!("cannot move {name} aside")));
        }
    }

    if let Err(e) = std::fs::rename(&new_path, path) {
        let _ = std::fs::remove_file(&new_path);
        if existed {
            if let Err(restore) = std::fs::rename(&old_path, path) {
                bail!(
                    "CRITICAL: cannot put {name} in place ({e}) or put the previous one back \
                     ({restore}); recover {name}.old by hand"
                );
            }
        }
        return Err(anyhow!(e).context(format!("cannot put the new {name} in place")));
    }

    let swapped = if existed {
        Swapped::Replaced { backup: old_path }
    } else {
        Swapped::Created
    };
    // The new file is in place but unusable: undo this file before reporting, since the
    // caller only rolls back replacements that succeeded.
    if let Err(e) = set_mode(path, prev_mode) {
        if let Err(undo) = rollback(path, &swapped) {
            bail!("CRITICAL: cannot make {name} executable ({e}) or undo it ({undo:#}); reinstall {name}");
        }
        return Err(anyhow!(e).context(format!("cannot make {name} executable")));
    }
    Ok(swapped)
}

/// Undoes one `replace_file`: a created file is deleted; a replaced one has the new file
/// removed first (Windows will not rename over an existing file) and its backup renamed back.
/// Every failure is returned, naming only the file.
pub fn rollback(path: &Path, swapped: &Swapped) -> Result<()> {
    let name = file_label(path);
    let remove_new = || match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(anyhow!(e).context(format!("cannot remove the new {name}")))
        }
        _ => Ok(()),
    };
    match swapped {
        Swapped::Created => remove_new(),
        Swapped::Replaced { backup } => {
            if !backup.exists() {
                bail!("the previous {name} is gone");
            }
            let prev_mode = preserved_mode(backup);
            remove_new()?;
            std::fs::rename(backup, path)
                .map_err(|e| anyhow!(e).context(format!("cannot put the previous {name} back")))?;
            set_mode(path, prev_mode).with_context(|| format!("cannot make {name} executable"))
        }
    }
}

/// `make_executable` without the path in its error.
#[cfg(unix)]
fn set_mode(path: &Path, prev_mode: Option<u32>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = prev_mode.unwrap_or(0o755);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o100))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _prev_mode: Option<u32>) -> std::io::Result<()> {
    Ok(())
}

/// Capture a file's current Unix mode (for preserving the replaced binary's
/// permissions across the atomic swap). `None` on non-Unix or when the file is
/// absent.
#[cfg(unix)]
fn preserved_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn preserved_mode(_path: &Path) -> Option<u32> {
    None
}

/// Apply `prev_mode` (the replaced binary's mode) to `path`, ensuring the
/// owner-execute bit is set. Don't hardcode 0o755 — an operator may have chosen
/// a different mode (e.g. restrict group/other) that should survive the swap;
/// only the execute bit is added on top.
#[cfg(unix)]
pub fn make_executable(path: &Path, prev_mode: Option<u32>) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = prev_mode.unwrap_or(0o755);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o100))
        .with_context(|| format!("set executable perms on {}", path.display()))
}

#[cfg(not(unix))]
pub fn make_executable(_path: &Path, _prev_mode: Option<u32>) -> Result<()> {
    Ok(())
}
