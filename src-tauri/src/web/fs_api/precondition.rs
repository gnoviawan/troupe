//! `expected` precondition of `POST /fs/write` and the `contentHash` of
//! `GET /fs/read`: a write that names the content it replaces (`{sha256}`) or
//! the absence of the file (`"absent"`) is refused with `PRECONDITION_FAILED`
//! when the file changed since it was read, and nothing is written.
//!
//! The check and the write run under one lock per path and the write is atomic
//! (temp file in the same directory + rename), so a reader never sees a torn
//! file and two checked writers of one path cannot both pass the same check.
//!
//! A symlink at the path is followed first, so the link's target is updated and
//! the link survives. A rename replaces the inode: hard links to the old file
//! keep the old content and a file's owner/ACLs are not carried over (its
//! permission bits are).

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use super::IpcBody;

/// Locks of paths with a checked write in flight; entries nobody holds are
/// pruned once the map grows past [`PRUNE_ABOVE`].
static PATH_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const PRUNE_ABOVE: usize = 256;

/// Lower-case hex sha256 of `bytes` (the `contentHash` of `/fs/read` and the
/// `sha256` of an `expected` precondition).
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// What a checked write requires of the file as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expected {
    /// The file does not exist (`"absent"`).
    Absent,
    /// The file's bytes hash to this sha256 hex (`{"sha256": "..."}`).
    Sha256(String),
}

impl<'de> Deserialize<'de> for Expected {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Marker(String),
            Hash { sha256: String },
        }
        match Wire::deserialize(deserializer)? {
            Wire::Marker(marker) if marker == "absent" => Ok(Self::Absent),
            Wire::Marker(other) => Err(serde::de::Error::custom(format!(
                "expected must be \"absent\" or {{\"sha256\": ...}}, got \"{other}\""
            ))),
            Wire::Hash { sha256 } if sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Ok(Self::Sha256(sha256.to_ascii_lowercase()))
            }
            Wire::Hash { .. } => Err(serde::de::Error::custom(
                "expected.sha256 must be 64 hex characters",
            )),
        }
    }
}

// Hand-written to match the `Deserialize` above: a derive would describe
// serde's externally tagged `"Absent"` / `{"Sha256": ...}` instead.
impl schemars::JsonSchema for Expected {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Expected".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "What a checked write requires of the file as it is now.",
            "oneOf": [
                { "const": "absent", "description": "The file does not exist." },
                {
                    "type": "object",
                    "required": ["sha256"],
                    "properties": {
                        "sha256": {
                            "type": "string",
                            "pattern": "^[0-9a-fA-F]{64}$",
                            "description": "The sha256 hex of the file's current bytes.",
                        },
                    },
                },
            ],
        })
    }
}

/// How a checked write ended.
#[derive(Debug, PartialEq, Eq)]
pub enum CheckedWrite {
    /// The content is on disk now (written, or already there: see
    /// `already_applied`).
    Written,
    /// The file no longer matches `expected`; nothing was written.
    Stale,
}

fn lock_for(path: &Path) -> Arc<Mutex<()>> {
    let mut locks = PATH_LOCKS.lock();
    if locks.len() > PRUNE_ABOVE {
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
    Arc::clone(locks.entry(path.to_path_buf()).or_default())
}

/// Write `content` to `path` if the file still matches `expected`.
///
/// `already_applied`: a resend of the same command (it carries a `commandId`)
/// finds the content it wrote already on disk and its `expected` no longer
/// matching; that is the first run's effect, not a conflict, so it answers
/// `Written` without touching the file.
pub fn write_checked(
    path: &Path,
    content: &[u8],
    expected: &Expected,
    already_applied: bool,
) -> io::Result<CheckedWrite> {
    write_checked_at(&resolve_symlink(path)?, content, expected, already_applied)
}

/// [`write_checked`] for a `path` that is already resolved: a link that
/// appears there later is replaced, not followed.
fn write_checked_at(
    path: &Path,
    content: &[u8],
    expected: &Expected,
    already_applied: bool,
) -> io::Result<CheckedWrite> {
    // Reading a named pipe waits for its other end.
    if fs::metadata(path).is_ok_and(|now| !now.is_file()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only a file can be written",
        ));
    }
    let lock = lock_for(path);
    let _held = lock.lock();
    let current = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let matches = match (expected, &current) {
        (Expected::Absent, None) => true,
        (Expected::Sha256(hash), Some(bytes)) => sha256_hex(bytes) == *hash,
        _ => false,
    };
    if !matches {
        return Ok(
            if already_applied && current.as_deref() == Some(content) {
                CheckedWrite::Written
            } else {
                CheckedWrite::Stale
            },
        );
    }
    write_atomic(path, content, current.is_some())?;
    Ok(CheckedWrite::Written)
}

/// A write without `expected`: same symlink resolution, per-path lock and
/// atomic replace as [`write_checked`], so it cannot land between a checked
/// writer's hash check and its rename and be lost.
pub fn write_unchecked(path: &Path, content: &[u8]) -> io::Result<()> {
    write_unchecked_at(&resolve_symlink(path)?, content)
}

/// [`write_unchecked`] for a `path` that is already resolved, as in
/// [`write_checked_at`].
fn write_unchecked_at(path: &Path, content: &[u8]) -> io::Result<()> {
    let lock = lock_for(path);
    let _held = lock.lock();
    write_atomic(path, content, path.exists())
}

/// The file a write to `path` must update: the symlink's target when `path` is
/// a link (dangling links resolve to where the last one points), else `path`
/// itself. Links that go in a circle, or too many of them, are an error.
pub(super) fn resolve_symlink(path: &Path) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Ok(path.to_path_buf());
    }
    if let Ok(target) = fs::canonicalize(path) {
        return Ok(target);
    }
    let mut last = path.to_path_buf();
    // As many links as the Linux kernel follows.
    for _ in 0..40 {
        let Ok(target) = fs::read_link(&last) else {
            return Ok(last);
        };
        // An absolute target replaces the folder it is joined to.
        last = last.parent().map_or(target.clone(), |dir| dir.join(&target));
    }
    if last.is_symlink() {
        return Err(io::Error::other("too many links, or links in a circle"));
    }
    Ok(last)
}

/// Copy the file `from` and its permissions to `to`, under the same lock and
/// atomic replace as the writes. `to` is replaced, never opened: a link that
/// appears there after the caller's checks is not followed, and a copy of a
/// file onto itself does not empty it.
pub(super) fn copy_replacing(from: &Path, to: &Path) -> io::Result<()> {
    // Before it is opened: opening a named pipe waits for its other end.
    if !fs::metadata(from)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only a file can be copied",
        ));
    }
    // Before the source is read: a write to the same file must not land in
    // between and be undone.
    let lock = lock_for(to);
    let _held = lock.lock();
    let mut source = fs::File::open(from)?;
    let permissions = source.metadata()?.permissions();
    replace_atomic(to, Some(permissions), |file| {
        io::copy(&mut source, file).map(|_| ())
    })
}

/// Replace `path` with `content`. An existing file keeps its permissions.
fn write_atomic(path: &Path, content: &[u8], keep_permissions: bool) -> io::Result<()> {
    let existing = if keep_permissions {
        fs::metadata(path).ok().map(|metadata| metadata.permissions())
    } else {
        None
    };
    replace_atomic(path, existing, |file| file.write_all(content))
}

/// Temp file next to `path` that `fill` writes, then rename over it. It gets
/// `permissions`, or those of a new file.
fn replace_atomic(
    path: &Path,
    permissions: Option<fs::Permissions>,
    fill: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    if path.file_name().is_none() {
        let error = "path has no file name";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, error));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    // Without the file's own name, which may be as long as a name can be.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(".termul-{}-{nanos}-{next}.tmp", std::process::id());
    let temp = match parent {
        Some(dir) => dir.join(&temp_name),
        None => PathBuf::from(&temp_name),
    };
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        // The temp file is born with the destination's mode (never wider, the
        // umask can only narrow it), so no moment holds the new content under a
        // wider mode; a new file gets the same 0o666-minus-umask `fs::write` does.
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            options.mode(permissions.as_ref().map_or(0o666, |p| p.mode() & 0o7777));
        }
        let mut file = options.open(&temp)?;
        fill(&mut file)?;
        // Exact bits (and non-unix attributes) after the umask-narrowed create,
        // on the open file: its name could lead elsewhere by now.
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// The effect of `POST /fs/write`: a plain write without `expected`, a checked
/// one with it. `has_command_id`: the request is a resend candidate (see
/// [`write_checked`]). `path` is the destination the caller checked, with its
/// links resolved.
pub async fn write_effect(
    path: PathBuf,
    content: String,
    expected: Option<Expected>,
    has_command_id: bool,
) -> IpcBody<()> {
    let result = tokio::task::spawn_blocking(move || match expected {
        None => write_unchecked_at(&path, content.as_bytes()).map(|()| CheckedWrite::Written),
        Some(expected) => write_checked_at(&path, content.as_bytes(), &expected, has_command_id),
    })
    .await;
    match result {
        Ok(Ok(CheckedWrite::Written)) => IpcBody::ok(()),
        Ok(Ok(CheckedWrite::Stale)) => IpcBody::err(
            "the file changed since it was read; nothing was written",
            crate::web::command_ledger::PRECONDITION_FAILED_CODE,
        ),
        Ok(Err(e)) => IpcBody::err(format!("{e}"), "WRITE_ERROR"),
        Err(e) => IpcBody::err(format!("write task failed: {e}"), "WRITE_ERROR"),
    }
}

#[cfg(test)]
#[path = "precondition_tests.rs"]
mod tests;
