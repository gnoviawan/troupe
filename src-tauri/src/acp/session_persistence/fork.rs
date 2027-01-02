//! Registers the fork of a chat with its whole history at once.

use super::*;

const SUFFIX: &str = " (fork)";
const NOT_IN_FORK: &str = "This sub-agent was still running when the chat was forked.";

/// The title of a fork of a chat named `title`.
fn fork_title(title: &str) -> String {
    let base = title.trim().trim_end_matches(SUFFIX).trim_end();
    let room = MAX_ALIAS_CHARS - SUFFIX.len();
    let base: String = base.chars().take(room).collect();
    format!("{}{SUFFIX}", base.trim_end())
}

impl SessionPersistence {
    /// Add `session_id`, a closed chat in the place of `source` with its
    /// agent, model and MCP servers, whose log is `records`. The log is
    /// written before the metadata, so nobody sees half a chat.
    pub(crate) async fn register_fork(
        &self,
        source: &SessionMetadata,
        session_id: &str,
        command_id: Option<String>,
        mut records: Vec<PersistedEventRecord>,
    ) -> Result<SessionMetadata> {
        let now = now_millis();
        let counts = fold_counts(&mut records);
        let title = source
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
            .map(fork_title);
        let mut metadata = SessionMetadata {
            schema_version: SESSION_SCHEMA_VERSION,
            storage_key: Uuid::new_v4().to_string(),
            session_id: session_id.to_string(),
            stable_agent_namespace: source.stable_agent_namespace.clone(),
            runtime_agent_id: None,
            project_id: stamped_project_id(source.project_id.clone()),
            cwd: source.cwd.clone(),
            // Protected, or the agent's own title would replace it.
            title_source: title.as_ref().map(|_| match source.title_source {
                Some(TitleSource::LocalAlias) => TitleSource::LocalAlias,
                _ => TitleSource::BackgroundGenerated,
            }),
            title,
            created_at: now,
            last_activity_at: now,
            status: PersistedSessionStatus::Closed,
            message_count: 0,
            tool_count: 0,
            last_seq: records.last().map_or(0, |record| record.seq),
            fold_open_role: None,
            fold_counted: true,
            discovered: false,
            worktree_path: source.worktree_path.clone(),
            worktree_branch: source.worktree_branch.clone(),
            model_id: source.model_id.clone(),
            model_name: source.model_name.clone(),
            // The source made the worktree and keeps the right to rename it.
            worktree_branch_source: None,
            worktree_launch_branch: None,
            command_id: command_id.filter(|id| !id.is_empty()),
            log_epoch: Some(mint_log_epoch()),
            head_ahead_of_durable: false,
            sweep_checkpoint: None,
            open_work_checkpoint: None,
            continued_from: None,
            kind: source.kind,
            quick_chat_id: source.quick_chat_id.clone(),
            started_by: None,
            mcp_server_ids: source.mcp_server_ids.clone(),
        };
        metadata.adopt_fold_counts(counts);
        let dir = self.session_dir(&metadata.storage_key)?;
        let root = self.inner.root.clone();
        let written = tokio::task::spawn_blocking({
            let dir = dir.clone();
            move || write_fork(&root, &dir, metadata, &records, now)
        })
        .await
        .map_err(|error| SessionPersistenceError::PersistenceUnhealthy(error.to_string()))
        .and_then(|written| written);
        let metadata = match written {
            Ok(metadata) => metadata,
            Err(error) => {
                let _ = fs::remove_dir_all(&dir);
                return Err(error);
            }
        };
        let _guard = self.inner.registration_lock.lock().await;
        if self.inner.catalog.lock().contains_key(session_id) {
            let _ = fs::remove_dir_all(&dir);
            return Err(SessionPersistenceError::Io(io::Error::other(
                "the forked session is already known",
            )));
        }
        self.install_catalog_entry(metadata.clone());
        if let Err(error) = self.persist_index().await {
            self.remove_catalog_entry(session_id);
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        log::info!(
            "[acp-history] forked session registered storage_key={} session_id={}",
            metadata.storage_key,
            crate::logging::redact_session_id(session_id)
        );
        Ok(metadata)
    }
}

fn write_fork(
    root: &Path,
    dir: &Path,
    mut metadata: SessionMetadata,
    records: &[PersistedEventRecord],
    now: u64,
) -> Result<SessionMetadata> {
    let (mut messages, mut tools) = (Vec::new(), Vec::new());
    for record in records {
        let log = if is_tool_log_record(&record.type_, &record.payload) {
            &mut tools
        } else {
            &mut messages
        };
        serde_json::to_writer(&mut *log, record)?;
        log.push(b'\n');
    }
    fs::create_dir_all(dir)?;
    atomic_file::replace(&dir.join(MESSAGES_FILE), &messages)?;
    atomic_file::replace(&dir.join(TOOL_CALLS_FILE), &tools)?;
    // Work the source had not ended does not go on in the fork.
    open_work::end_open_work(root, &mut metadata, now, NOT_IN_FORK);
    let shared = Arc::new(Mutex::new(metadata));
    sync_session_files(root, &shared)?;
    let metadata = shared.lock().clone();
    Ok(metadata)
}

#[cfg(test)]
#[path = "fork_tests.rs"]
mod tests;
