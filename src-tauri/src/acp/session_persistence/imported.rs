//! Provenance of sessions imported from another client.

use super::*;

/// In the folder of a session whose import is not finished. The host died if a
/// start finds it: the chat is cut short, and a chat the store knows is never
/// offered for import again. So the start removes the chat.
const UNFINISHED_IMPORT_FILE: &str = "import-unfinished";

pub(super) fn mark_unfinished(dir: &Path) -> io::Result<()> {
    atomic_file::replace(&dir.join(UNFINISHED_IMPORT_FILE), b"1\n")
}

pub(super) fn is_unfinished(dir: &Path) -> bool {
    dir.join(UNFINISHED_IMPORT_FILE).exists()
}

/// Remove the folder of an unfinished import. The metadata goes first: a start
/// skips a folder without it, should this one stop halfway.
pub(super) fn discard_unfinished(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(METADATA_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    atomic_file::sync_directory(dir)?;
    fs::remove_dir_all(dir)?;
    log::info!("[acp-history] removed an import the last run did not finish");
    Ok(())
}

impl SessionPersistence {
    /// [`Self::register_imported_session`] for a history that is still to come:
    /// until [`Self::finish_import`], a start of the host discards the session.
    /// Returns `false`, and registers nothing, when the store has the session.
    pub async fn register_unfinished_import(
        &self,
        registration: SessionRegistration,
        created_at: u64,
        title: Option<String>,
    ) -> Result<bool> {
        self.register_imported(registration, created_at, title, true)
            .await
            .map(|(_, registered)| registered)
    }

    /// The whole history of an import is on disk: from now on the session is a
    /// chat like any other. The change is synced, or a power loss could bring
    /// the mark back and cost the user a chat they went on with.
    pub fn finish_import(&self, session_id: &str) -> Result<()> {
        let dir = self.session_dir(&self.metadata(session_id)?.storage_key)?;
        fs::remove_file(dir.join(UNFINISHED_IMPORT_FILE))?;
        atomic_file::sync_directory(&dir)?;
        Ok(())
    }

    /// Set the last activity of an imported session back to the time the
    /// original chat last ran. Writing the imported history stamps every record
    /// with the import time, which would sort the chat as brand new. A time that
    /// is not in the past leaves the stamp alone.
    pub async fn restore_last_activity(&self, session_id: &str, at: u64) -> Result<()> {
        let entry = self
            .inner
            .catalog
            .lock()
            .get(session_id)
            .cloned()
            .ok_or(SessionPersistenceError::SessionNotFound)?;
        let snapshot = {
            let mut metadata = entry.lock();
            if at == 0 || at >= metadata.last_activity_at {
                return Ok(());
            }
            metadata.last_activity_at = at;
            metadata.clone()
        };
        self.persist_metadata(&snapshot)?;
        self.persist_index().await
    }
}
