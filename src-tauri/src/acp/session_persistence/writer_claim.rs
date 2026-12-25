//! Which agent may finalize a session writer, how a reopen claims one and
//! gives it back when it fails, and how a writer that failed is healed: it
//! saves what the disk refused, or a fresh writer that passed a durability
//! probe replaces it.

use super::*;

/// What a reopen did to the session writer, so a reopen that then fails can
/// give back exactly what it took ([`SessionPersistence::release_claim`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriterClaim {
    /// This reopen installed a fresh writer that passed the probe.
    Installed,
    /// A writer was already installed and stays; `previous` owned it. It is
    /// healthy, or the disk still refuses what it has to save.
    Claimed { previous: Option<String> },
}

impl SessionPersistence {
    /// [`Self::reopen_writer`] on behalf of agent `owner`.
    ///
    /// A healthy installed writer is claimed for `owner`, so the late
    /// teardown of the agent that held it leaves it in place (see
    /// [`Self::finalize_session_for`]). So is a failed one that still cannot
    /// flush, because it can hold records that no disk has: a caller that
    /// needs a healthy writer checks for one after this. Any other failed
    /// writer is retired first (its failure is retained) and replaced. A new
    /// writer must pass the durability probe, the index write: when it passes,
    /// a retained failure stops refusing; when it fails, the new writer is
    /// retired again so nothing broken stays installed.
    pub async fn reopen_writer_for(
        &self,
        session_id: &str,
        owner: Option<&str>,
    ) -> Result<WriterClaim> {
        let _guard = self.inner.registration_lock.lock().await;
        self.reopen_writer_locked(session_id, owner).await
    }

    /// [`Self::reopen_writer_for`] with the registration lock held.
    pub(super) async fn reopen_writer_locked(
        &self,
        session_id: &str,
        owner: Option<&str>,
    ) -> Result<WriterClaim> {
        if let Ok(runtime) = self.runtime(session_id) {
            let failed = || runtime.unhealthy.lock().is_some();
            let refused = failed()
                && !matches!(
                    self.flush_writer(&runtime, session_id).await,
                    Ok(()) | Err(SessionPersistenceError::WriterStopped)
                );
            if refused || !failed() {
                let previous = runtime.owner.lock().clone();
                if let Some(owner) = owner {
                    *runtime.owner.lock() = Some(owner.to_string());
                    runtime.teardown_skipped.store(false, Ordering::Release);
                }
                return Ok(WriterClaim::Claimed { previous });
            }
            log::info!(
                "[acp-history] session {} writer failed earlier; replacing it on reopen",
                crate::logging::redact_session_id(session_id)
            );
            let _ = self
                .finalize_locked(session_id, &runtime, PersistedSessionStatus::Error)
                .await;
        }
        // A finalized session keeps its catalog entry; a deleted one surfaces
        // SessionNotFound. The reopened writer accepts new durable events.
        let mut metadata = self.metadata(session_id)?;
        metadata.status = PersistedSessionStatus::Active;
        metadata.last_activity_at = now_millis();
        self.install_runtime(metadata)?;
        let runtime = self.runtime(session_id)?;
        *runtime.owner.lock() = owner.map(str::to_string);
        // The index refresh shows the reactivated status and doubles as the
        // durability probe.
        match self.persist_index().await {
            Ok(()) => {
                self.inner.finalized_unhealthy.lock().remove(session_id);
                Ok(WriterClaim::Installed)
            }
            Err(error) => {
                log::warn!(
                    "[acp-history] session {} reopened writer failed its durability probe",
                    crate::logging::redact_session_id(session_id)
                );
                super::writer::latch_unhealthy(&runtime.unhealthy, &error);
                let _ = self
                    .finalize_locked(session_id, &runtime, PersistedSessionStatus::Error)
                    .await;
                Err(error)
            }
        }
    }

    /// Before `agent` takes a turn: replace the chat's writer when it failed
    /// and the disk takes writes again. While it takes none, the failed writer
    /// stays, because it can hold records that no disk has. The writer of
    /// another agent that holds the chat stays too.
    pub(crate) async fn heal_writer_before_turn(&self, session_id: &str, agent: &str) {
        let failed = || {
            matches!(
                self.ensure_writer_healthy(session_id),
                Err(SessionPersistenceError::PersistenceUnhealthy(_))
            )
        };
        if !failed() {
            return;
        }
        let _guard = self.inner.registration_lock.lock().await;
        // The chat may have closed, or another agent may have reopened it, before the lock.
        let closed = self.runtime(session_id).is_err()
            && self
                .metadata(session_id)
                .is_ok_and(|chat| chat.status == PersistedSessionStatus::Closed);
        if closed
            || !failed()
            || self.held_by_another(session_id, agent)
            || self.persist_index().await.is_err()
        {
            return;
        }
        if let Err(error) = self.reopen_writer_locked(session_id, Some(agent)).await {
            log::warn!(
                "[acp-history] session {} still has no healthy writer before a turn: {error}",
                crate::logging::redact_session_id(session_id)
            );
        }
    }

    /// Give back what a failed reopen took (`claim`, by `agent`; `None` for a
    /// host probe with no agent yet). A writer it installed is finalized. A
    /// writer it claimed goes back to its previous owner, or is finalized
    /// when that owner's teardown already passed it by. A writer another
    /// agent claimed since is left alone. The catalog then never shows the
    /// chat active with no agent holding its writer.
    pub async fn release_claim(&self, session_id: &str, agent: Option<&str>, claim: WriterClaim) {
        self.release_claim_as(session_id, agent, claim, PersistedSessionStatus::Closed)
            .await;
    }

    /// [`Self::release_claim`] with the status a finalized writer leaves: a
    /// record made for a crashed chat must not turn the crash into a close.
    pub async fn release_claim_as(
        &self,
        session_id: &str,
        agent: Option<&str>,
        claim: WriterClaim,
        status: PersistedSessionStatus,
    ) {
        let _guard = self.inner.registration_lock.lock().await;
        let Ok(runtime) = self.runtime(session_id) else {
            return;
        };
        if runtime.owner.lock().as_deref() != agent {
            return;
        }
        if let WriterClaim::Claimed { previous } = claim {
            if !runtime.teardown_skipped.load(Ordering::Acquire) {
                *runtime.owner.lock() = previous;
                return;
            }
        }
        log::info!(
            "[acp-history] session {} reopen failed; closing the writer it took",
            crate::logging::redact_session_id(session_id)
        );
        if let Err(error) = self.finalize_locked(session_id, &runtime, status).await {
            log::warn!(
                "[acp-history] session {} closing a released writer failed: {error}",
                crate::logging::redact_session_id(session_id)
            );
        }
    }

    /// Whether an agent other than `agent` reopened the chat and still holds
    /// it: `agent` has only a copy left. The claim ends with the holder, whose
    /// own close or teardown finalizes the writer.
    pub(crate) fn held_by_another(&self, session_id: &str, agent: &str) -> bool {
        self.runtime(session_id).is_ok_and(|runtime| {
            let owner = runtime.owner.lock();
            owner.as_deref().is_some_and(|owner| owner != agent)
        })
    }

    /// [`Self::finalize_session`] from the teardown of agent `stopping`.
    /// Serialized with reopen: a writer another agent claimed since is left
    /// installed (`Ok`), so a late teardown cannot drop a recovered chat's
    /// writer. `None` finalizes whoever owns it.
    pub async fn finalize_session_for(
        &self,
        session_id: &str,
        status: PersistedSessionStatus,
        stopping: Option<&str>,
    ) -> Result<()> {
        let _registration = self.inner.registration_lock.lock().await;
        let runtime = self.runtime(session_id)?;
        if let Some(stopping) = stopping {
            let owner = runtime.owner.lock().clone();
            if owner.as_deref().is_some_and(|owner| owner != stopping) {
                runtime.teardown_skipped.store(true, Ordering::Release);
                log::info!(
                    "[acp-history] session {} writer was reopened by another agent; teardown leaves it",
                    crate::logging::redact_session_id(session_id)
                );
                return Ok(());
            }
        }
        self.finalize_locked(session_id, &runtime, status).await
    }

    /// Finalize `runtime`, the writer installed for `session_id`. The caller
    /// holds `registration_lock`. Finalize is terminal even when the
    /// durability boundary fails: the writer is always removed. Catalog
    /// metadata stays for read-only listing and replay. Only a writer that
    /// turned unhealthy keeps refusing host sends; a one-off finalize error
    /// does not.
    pub(super) async fn finalize_locked(
        &self,
        session_id: &str,
        runtime: &SessionRuntime,
        status: PersistedSessionStatus,
    ) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        let result =
            match self.send_command(runtime, session_id, WriterCommand::Finalize(status, tx)) {
                Ok(()) => rx
                    .await
                    .unwrap_or(Err(SessionPersistenceError::WriterStopped)),
                Err(error) => Err(error),
            };
        if let Some(message) = runtime.unhealthy.lock().clone() {
            self.inner
                .finalized_unhealthy
                .lock()
                .insert(session_id.to_string(), message);
        }
        self.inner.sessions.lock().remove(session_id);
        result?;
        self.persist_index().await
    }
}
