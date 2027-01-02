//! Why Codex refuses to reopen a session. The reason is in `data.reason`,
//! which `acp_err_wire_string` drops, so it is read before that.

use super::super::import_load::ReopenLimit;
use super::*;
use crate::logging::redact_session_id;

use troupe_protocol::ws::{
    ACP_MODEL_PROVIDER_MISMATCH, ACP_MODEL_PROVIDER_UNAVAILABLE, ACP_THREAD_ACTIVE_WRITER,
};

/// The tags, which are also the `/ws` error codes.
const TAGS: [&str; 3] = [
    ACP_THREAD_ACTIVE_WRITER,
    ACP_MODEL_PROVIDER_MISMATCH,
    ACP_MODEL_PROVIDER_UNAVAILABLE,
];

/// Codex lets go of a thread a moment after its session closed.
#[cfg(not(test))]
const BUSY_BACKOFF: [Duration; 4] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_millis(1000),
    Duration::from_millis(2000),
];
#[cfg(test)]
const BUSY_BACKOFF: [Duration; 4] = [
    Duration::from_millis(10),
    Duration::from_millis(20),
    Duration::from_millis(40),
    Duration::from_millis(80),
];

pub(super) fn reason(error: &agent_client_protocol::Error) -> Option<&str> {
    error.data.as_ref()?.get("reason")?.as_str()
}

fn tag_of(error: &agent_client_protocol::Error) -> Option<&'static str> {
    match reason(error)? {
        "thread_active_writer" => Some(ACP_THREAD_ACTIVE_WRITER),
        "model_provider_mismatch" => Some(ACP_MODEL_PROVIDER_MISMATCH),
        "model_provider_not_configured" | "model_provider_policy_conflict" => {
            Some(ACP_MODEL_PROVIDER_UNAVAILABLE)
        }
        _ => None,
    }
}

/// `acp_err_wire_string` for a reopen, tagged with the reason Codex gave.
pub(in super::super) fn reopen_error(error: agent_client_protocol::Error) -> String {
    let Some(tag) = tag_of(&error) else {
        return acp_err_wire_string(error);
    };
    let message = events::AcpErrorDetail::from(&error).client_message();
    let message = message
        .strip_prefix("Invalid request: ")
        .unwrap_or(&message)
        .trim();
    log::warn!("[acp-sessions] the agent refused the session: {tag}");
    format!("{tag}: {message}")
}

/// The `/ws` code and the message of an error [`reopen_error`] tagged.
pub(crate) fn tagged_reopen_error(error: &str) -> Option<(&'static str, &str)> {
    TAGS.into_iter().find_map(|tag| {
        let message = error.strip_prefix(tag)?.strip_prefix(": ")?;
        Some((tag, message))
    })
}

/// Whether a `session/load` after this failed `session/resume` would only
/// fail the same way.
pub(crate) fn is_final_refusal(error: &str) -> bool {
    tagged_reopen_error(error).is_some()
}

/// The first answer of a reopen, asked for again while another client still
/// holds the thread.
pub(in super::super) async fn retry_busy_thread<F, Fut, T>(
    first: Result<Result<T, agent_client_protocol::Error>, Duration>,
    limit: ReopenLimit<'_>,
    req: &ReopenRequest<'_>,
    send: &mut F,
) -> Result<Result<T, agent_client_protocol::Error>, Duration>
where
    F: FnMut(String, Vec<PathBuf>) -> Fut,
    Fut: Future<Output = Result<T, agent_client_protocol::Error>>,
{
    let mut answer = first;
    for (attempt, wait) in BUSY_BACKOFF.into_iter().enumerate() {
        let busy =
            matches!(&answer, Ok(Err(error)) if reason(error) == Some("thread_active_writer"));
        if !busy {
            break;
        }
        log::info!(
            "[acp-sessions] session {} {} found another writer; retry {} in {wait:?}",
            redact_session_id(req.session_id),
            req.op,
            attempt + 1
        );
        tokio::time::sleep(wait).await;
        answer = limit
            .run(send(
                req.cwd.to_string(),
                req.additional_directories.to_vec(),
            ))
            .await;
    }
    answer
}
