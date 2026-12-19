//! A member's home folder, `<data dir>/crew/<member-id>/`: `ROLE.md` (the
//! source of truth for the role text) and `MEMORY.md`. A member who is let
//! go has the folder moved to `crew/.let-go/<id>-<epoch ms>/`; files are
//! never deleted.
//!
//! Every path here is built from a [`MemberId`], which only exists for an id
//! that passed the slug check, so a member folder never escapes the root.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::model::{MemberId, MAX_PARKED_NAME_BYTES, MAX_ROLE_BYTES};
use crate::acp::atomic_file;

pub const ROLE_FILE: &str = "ROLE.md";
pub const MEMORY_FILE: &str = "MEMORY.md";
/// Where let-go folders go, below the crew root.
pub const LET_GO_DIR: &str = ".let-go";

/// A member's ROLE.md as a view carries it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleText {
    pub text: String,
    /// The file is longer than [`MAX_ROLE_BYTES`]; `text` is its start.
    pub truncated: bool,
}

/// The crew root: `<data dir>/crew/`.
#[derive(Debug, Clone)]
pub struct CrewHomes {
    root: PathBuf,
}

impl CrewHomes {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The member's home folder.
    #[must_use]
    pub fn home_dir(&self, id: &MemberId) -> PathBuf {
        self.root.join(id.as_str())
    }

    /// A let-go folder below `.let-go/`, by its checked name (see
    /// [`is_parked_name`]).
    #[must_use]
    pub fn parked_dir(&self, name: &str) -> PathBuf {
        self.root.join(LET_GO_DIR).join(name)
    }

    /// Create the folder and its files when missing, then write `role` to
    /// ROLE.md when given. ROLE.md is replaced through a temp file and a
    /// rename. A pre-rename failure keeps the old role; a sync failure can
    /// leave the new role visible. An existing MEMORY.md
    /// is never touched. Returns whether ROLE.md was replaced.
    pub fn ensure(
        &self,
        id: &MemberId,
        role: Option<&str>,
    ) -> Result<bool, atomic_file::ReplaceError> {
        let home = self.home_dir(id);
        std::fs::create_dir_all(&home)?;
        let memory_path = home.join(MEMORY_FILE);
        if !memory_path.exists() {
            atomic_file::replace(&memory_path, b"")?;
        }
        let role_path = home.join(ROLE_FILE);
        match role {
            Some(role) => atomic_file::replace_tracked(&role_path, role.as_bytes())?,
            None if !role_path.try_exists()? => atomic_file::replace_tracked(&role_path, b"")?,
            None => return Ok(false),
        }
        Ok(true)
    }

    /// The member's ROLE.md, read up to [`MAX_ROLE_BYTES`]; empty when the
    /// file is missing or unreadable.
    #[must_use]
    pub fn read_role(&self, id: &MemberId) -> RoleText {
        let path = self.home_dir(id).join(ROLE_FILE);
        match read_capped(&path) {
            Ok(role) => role,
            Err(error) if error.kind() == io::ErrorKind::NotFound => RoleText::default(),
            Err(error) => {
                log::warn!("[crew] could not read the role of {id}: {error}");
                RoleText::default()
            }
        }
    }

    /// A free name below `.let-go/` for the member's folder, or `None`
    /// when the member has no folder to move.
    pub fn plan_let_go(&self, id: &MemberId, at: u64) -> io::Result<Option<String>> {
        if !self.home_dir(id).try_exists()? {
            return Ok(None);
        }
        let mut name = format!("{id}-{at}");
        let mut attempt = 1_u64;
        while self.parked_dir(&name).try_exists()? {
            name = format!("{id}-{at}-{attempt}");
            attempt = attempt
                .checked_add(1)
                .ok_or_else(|| io::Error::other("no free parked name"))?;
        }
        if !is_parked_name(id, &name) {
            return Err(io::Error::other("parked name exceeds the limit"));
        }
        Ok(Some(name))
    }

    /// Move the member's folder to `.let-go/<name>` and make the move
    /// durable (both parent folders are synced on Unix).
    pub fn park(&self, id: &MemberId, name: &str) -> io::Result<()> {
        let parked_root = self.root.join(LET_GO_DIR);
        std::fs::create_dir_all(&parked_root)?;
        std::fs::rename(self.home_dir(id), self.parked_dir(name))?;
        self.sync_parked()
    }
    /// Retry both durability barriers even when the rename already landed.
    pub fn sync_parked(&self) -> io::Result<()> {
        atomic_file::sync_directory(&self.root)?;
        atomic_file::sync_directory(&self.root.join(LET_GO_DIR))
    }
}

/// Whether `name` is a let-go folder name this build makes for `id`:
/// `<id>-<digits>` with an optional `-<digits>` suffix.
#[must_use]
pub fn is_parked_name(id: &MemberId, name: &str) -> bool {
    name.len() <= MAX_PARKED_NAME_BYTES
        && name
            .strip_prefix(id.as_str())
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|stamp| {
                let mut parts = stamp.split('-');
                let numeric =
                    |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
                parts.next().is_some_and(numeric)
                    && parts.next().is_none_or(numeric)
                    && parts.next().is_none()
            })
}

fn read_capped(path: &Path) -> io::Result<RoleText> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_ROLE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > MAX_ROLE_BYTES;
    if truncated {
        bytes.truncate(MAX_ROLE_BYTES);
        // The cut may split a character: keep the whole ones before it.
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() {
                bytes.truncate(error.valid_up_to());
            }
        }
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(RoleText { text, truncated })
}
