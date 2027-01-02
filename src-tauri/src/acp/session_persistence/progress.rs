//! Per-session cache of the newest context usage and plan, so a tail payload
//! whose window starts after those records still carries them. It works like
//! the controls cache (see `controls`): appends merge into the entry, the
//! first payload read of an unseeded one scans the log once, and the newer
//! seq wins.

use std::collections::hash_map::Entry;
use std::ops::ControlFlow;
use std::sync::LazyLock;

use memchr::memmem;

use super::session_cache::{LogDerived, SessionCache};
use super::*;
use crate::acp::session_payload::SessionProgress;

#[derive(Default)]
pub(super) struct CachedProgress {
    /// The log on disk has been merged in.
    seeded: bool,
    pub(super) newest: SessionProgress,
}

impl LogDerived for CachedProgress {
    const NAME: &'static str = "last_progress";
    type Scan = SessionProgress;
    type Value = SessionProgress;

    fn cache(inner: &Inner) -> &SessionCache<Self> {
        &inner.last_progress
    }

    fn scan(path: &Path, session_id: &str) -> io::Result<Self::Scan> {
        newest_progress(path, session_id)
    }

    fn known(&self) -> Option<Self::Value> {
        self.seeded.then(|| self.newest.clone())
    }

    fn seed(entry: Entry<'_, String, Self>, scanned: Self::Scan) -> Self::Value {
        let entry = entry.or_default();
        entry.newest.merge(scanned);
        entry.seeded = true;
        entry.newest.clone()
    }
}

impl SessionPersistence {
    /// The session's newest context usage and plan.
    pub(crate) async fn last_progress_async(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<SessionProgress> {
        let progress = self.read_through::<CachedProgress>(session_id).await?;
        if progress.usage.is_none() {
            return Ok(progress);
        }
        let metadata = self.metadata(session_id).ok();
        let namespace = metadata.and_then(|metadata| metadata.stable_agent_namespace);
        Ok(progress.saved_under(namespace.as_deref()))
    }
}

/// Log which values a payload restores: seqs and a count, never plan text.
pub(super) fn log_payload_progress(session_id: &str, progress: &SessionProgress) {
    let plan = progress.plan.as_ref();
    log::info!(
        "[acp-history] session_payload progress session_id={} usage_seq={:?} plan_seq={:?} \
         plan_entries={}",
        crate::logging::redact_session_id(session_id),
        progress.usage.as_ref().map(|usage| usage.seq),
        plan.map(|plan| plan.seq),
        plan.and_then(|plan| plan.entries.as_array())
            .map_or(0, Vec::len)
    );
}

static USAGE_NEEDLE: LazyLock<memmem::Finder<'static>> =
    LazyLock::new(|| memmem::Finder::new(b"\"type\":\"usage_update\""));
static PLAN_NEEDLE: LazyLock<memmem::Finder<'static>> =
    LazyLock::new(|| memmem::Finder::new(b"\"type\":\"plan_update\""));

static INFO_NEEDLE: LazyLock<memmem::Finder<'static>> =
    LazyLock::new(|| memmem::Finder::new(b"\"type\":\"session_info_update\""));
static GOAL_NEEDLE: LazyLock<memmem::Finder<'static>> =
    LazyLock::new(|| memmem::Finder::new(b"\"goal\":"));

/// The newest context usage and plan in the log at `path`: one backward pass
/// that stops once it has both. Only lines naming a type it still lacks are
/// parsed, so a chat with thousands of usage reports and no plan parses one.
fn newest_progress(path: &Path, session_id: &str) -> io::Result<SessionProgress> {
    let mut progress = SessionProgress::default();
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(progress),
        Err(error) => return Err(error),
    };
    let end = file.metadata()?.len();
    scan_lines_backward(&mut file, end, 0, |line, terminated| {
        let wanted = (progress.usage.is_none() && USAGE_NEEDLE.find(line).is_some())
            || (progress.plan.is_none() && PLAN_NEEDLE.find(line).is_some())
            || (progress.goal.is_none()
                && INFO_NEEDLE.find(line).is_some()
                && GOAL_NEEDLE.find(line).is_some());
        if !terminated || !wanted {
            return ControlFlow::Continue(());
        }
        let Ok(record) = serde_json::from_slice::<PersistedEventRecord>(line) else {
            return ControlFlow::Continue(());
        };
        if record.schema_version != SESSION_SCHEMA_VERSION || record.session_id != session_id {
            return ControlFlow::Continue(());
        }
        progress.merge(SessionProgress::of_record(&record));
        if progress.is_complete() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    Ok(progress)
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
