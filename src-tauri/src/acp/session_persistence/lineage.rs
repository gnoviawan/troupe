//! What a chat's record keeps beside its metadata for the session extensions
//! (`manager::session_ext`): whether its agent got Troupe's contract, and the
//! place and title a chat takes over from the one it comes from.

use super::*;

/// In the folder of a session whose agent got the whole contract.
const CONTRACT_FILE: &str = "contract-delivered";

impl SessionPersistence {
    fn contract_file(&self, session_id: &str) -> Result<PathBuf> {
        let dir = self.session_dir(&self.metadata(session_id)?.storage_key)?;
        Ok(dir.join(CONTRACT_FILE))
    }

    /// Whether the agent of the session ever got the whole contract.
    pub(crate) fn contract_delivered(&self, session_id: &str) -> bool {
        self.contract_file(session_id)
            .is_ok_and(|file| file.exists())
    }

    /// A lost mark only costs one more copy of the contract, so it is not synced.
    pub(crate) fn note_contract_delivered(&self, session_id: &str) -> Result<()> {
        fs::write(self.contract_file(session_id)?, b"1\n")?;
        Ok(())
    }

    /// Give the chat `session_id`, made from `source`, the quick-chat folder,
    /// the MCP servers and the title of `source`. `title` replaces that title
    /// and is kept against the agent's own.
    pub(crate) async fn inherit_from(
        &self,
        session_id: &str,
        source: &SessionMetadata,
        title: Option<String>,
    ) -> Result<()> {
        let registration = self.inner.registration_lock.lock().await;
        let entry = self
            .inner
            .catalog
            .lock()
            .get(session_id)
            .cloned()
            .ok_or(SessionPersistenceError::SessionNotFound)?;
        let before = {
            let mut metadata = entry.lock();
            let before = metadata.clone();
            if source.kind == SessionKind::Quick && source.quick_chat_id.is_some() {
                metadata.kind = SessionKind::Quick;
                metadata.quick_chat_id.clone_from(&source.quick_chat_id);
            }
            if metadata.mcp_server_ids.is_none() {
                metadata.mcp_server_ids.clone_from(&source.mcp_server_ids);
            }
            match title {
                Some(title) => {
                    metadata.title = Some(title);
                    metadata.title_source = Some(TitleSource::BackgroundGenerated);
                }
                None if source.title.is_some() => {
                    metadata.title.clone_from(&source.title);
                    metadata.title_source.clone_from(&source.title_source);
                }
                None => {}
            }
            before
        };
        let written = match self.runtime(session_id) {
            Ok(runtime) => {
                let (tx, rx) = oneshot::channel();
                self.send_command(&runtime, session_id, WriterCommand::PersistMetadata)
                    .and_then(|()| {
                        self.send_command(&runtime, session_id, WriterCommand::Flush(tx))
                    })
                    .is_ok()
                    && matches!(rx.await, Ok(Ok(())))
            }
            Err(_) => false,
        };
        if !written {
            if let Some(error) = self.persist_mark_inline(session_id, &entry) {
                let mut metadata = entry.lock();
                metadata.kind = before.kind;
                metadata.quick_chat_id = before.quick_chat_id;
                metadata.mcp_server_ids = before.mcp_server_ids;
                metadata.title = before.title;
                metadata.title_source = before.title_source;
                return Err(error);
            }
        }
        drop(registration);
        if let Err(error) = self.persist_index().await {
            log::warn!("[acp-history] index refresh after inheriting failed: {error}");
        }
        Ok(())
    }
}
