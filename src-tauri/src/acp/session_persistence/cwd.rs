//! Host-updated session `cwd` after ACP worktree relocation recovery (issue #1976).
//!
//! `SessionPersistence` is the sole writer of `SessionMetadata::cwd`. When an
//! ACP agent relocates a session into a git worktree mid-conversation and
//! `session/load` or `session/resume` recovers by retrying with the worktree
//! directory, [`SessionPersistence::update_session_cwd`] updates `metadata.json`
//! and `sessions.json` so subsequent restarts resume directly at the new cwd.

use super::*;

impl SessionPersistence {
    /// Update a persisted session's `cwd` after the host recovers from a
    /// directory-mismatch reopen error.
    ///
    /// Returns `Ok(false)` when `new_cwd` is empty, the session is unknown
    /// (for example ephemeral), or the stored `cwd` already equals the
    /// normalized path. When changed, writes `metadata.json` under the entry
    /// lock and persists `sessions.json` so the updated directory survives
    /// restarts.
    pub async fn update_session_cwd(&self, session_id: &str, new_cwd: &str) -> Result<bool> {
        let normalized = strip_verbatim_prefix(new_cwd.trim()).into_owned();
        if normalized.is_empty() {
            return Ok(false);
        }
        let Some(entry) = self.inner.catalog.lock().get(session_id).cloned() else {
            log::debug!(
                "[acp-history] cwd update skipped (unknown session) session={}",
                crate::logging::redact_session_id(session_id)
            );
            return Ok(false);
        };
        let changed = {
            // Hold the entry lock through the metadata file write so a
            // concurrent writer update cannot overwrite the new cwd.
            let mut metadata = entry.lock();
            if metadata.cwd == normalized {
                false
            } else {
                metadata.cwd = normalized;
                persist_metadata_at_root(&self.inner.root, &metadata)?;
                true
            }
        };
        if !changed {
            return Ok(false);
        }
        self.persist_index().await?;
        log::info!(
            "[acp-history] persisted updated cwd for session {}",
            crate::logging::redact_session_id(session_id)
        );
        Ok(true)
    }
}
