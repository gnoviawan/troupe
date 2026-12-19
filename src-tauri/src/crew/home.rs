//! A member's home folder, `<data dir>/crew/<member-id>/`: `ROLE.md` (the
//! source of truth for the role text) and `MEMORY.md`. A member who is let
//! go has the folder moved to `crew/.let-go/<id>-<epoch ms>/`; files are
//! never deleted.

use std::io;
use std::path::{Path, PathBuf};

use crate::acp::atomic_file;

pub const ROLE_FILE: &str = "ROLE.md";
pub const MEMORY_FILE: &str = "MEMORY.md";
/// Where let-go folders go, below the crew root.
pub const LET_GO_DIR: &str = ".let-go";

/// The crew root: `<data dir>/crew/`. Member ids are slugs (see
/// [`super::model::validate_slug`]), so a member folder never escapes it.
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
    pub fn home(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    /// Create the folder and its files when missing, then write `role` to
    /// ROLE.md when given. An existing MEMORY.md is never touched.
    pub fn ensure(&self, id: &str, role: Option<&str>) -> io::Result<()> {
        let home = self.home(id);
        std::fs::create_dir_all(&home)?;
        let role_path = home.join(ROLE_FILE);
        match role {
            Some(role) => atomic_file::replace(&role_path, role.as_bytes())?,
            None if !role_path.exists() => atomic_file::replace(&role_path, b"")?,
            None => {}
        }
        let memory_path = home.join(MEMORY_FILE);
        if !memory_path.exists() {
            atomic_file::replace(&memory_path, b"")?;
        }
        Ok(())
    }

    /// The member's ROLE.md text; empty when the file is missing or
    /// unreadable.
    #[must_use]
    pub fn read_role(&self, id: &str) -> String {
        let path = self.home(id).join(ROLE_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                log::warn!("[crew] could not read the role of {id}: {error}");
                String::new()
            }
        }
    }

    /// Move the member's folder to `.let-go/<id>-<at>/` and answer where it
    /// went; `None` when the member had no folder.
    pub fn let_go(&self, id: &str, at: u64) -> io::Result<Option<PathBuf>> {
        let home = self.home(id);
        if !home.exists() {
            return Ok(None);
        }
        let parked = self.root.join(LET_GO_DIR);
        std::fs::create_dir_all(&parked)?;
        let mut target = parked.join(format!("{id}-{at}"));
        let mut attempt = 1;
        while target.exists() {
            target = parked.join(format!("{id}-{at}-{attempt}"));
            attempt += 1;
        }
        std::fs::rename(&home, &target)?;
        Ok(Some(target))
    }

    /// Undo [`Self::let_go`] after the record could not be saved.
    pub fn restore(&self, id: &str, parked: &Path) -> io::Result<()> {
        std::fs::rename(parked, self.home(id))
    }
}
