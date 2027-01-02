use std::collections::HashSet;
use std::path::Path;

use super::import_load::ReopenLimit;
use super::*;

use crate::acp::legacy_models::{resolve_models, WithLegacyModels};

/// Maximum number of `session/list` pages scanned while looking up a session's
/// relocated worktree directory after a cwd-mismatch error.
const MAX_LIST_SESSIONS_PAGES: usize = 10;

/// Maximum characters of a missing worktree path echoed in the user-facing
/// error message.
const MAX_MISSING_PATH_DISPLAY_CHARS: usize = 240;

/// Option snapshot returned by a successful `session/load` or `session/resume`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionReopenOutcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<agent_client_protocol::v1::schema::SessionModeState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<SessionModelState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Vec<SessionConfigOption>>,
    /// The driver answered without the agent because the agent already holds
    /// the session live (`answer_reopen_of_held_session`). Host-only.
    #[serde(skip)]
    pub answered_by_host: bool,
    /// When reopen recovered from a directory-mismatch error (issue #1976),
    /// carries the validated directory that succeeded so callers can persist
    /// it and update the launch recipe. Host-only.
    #[serde(skip)]
    pub recovered_cwd: Option<String>,
}

/// Keep what the agent reports of the session from here on.
pub(super) fn follow_reopened(
    state: &Mutex<DriverState>,
    session_id: &str,
    outcome: &SessionReopenOutcome,
) {
    let controls =
        ReportedControls::opened(outcome.modes.as_ref(), outcome.config_options.as_deref());
    let mut state = state.lock();
    state.mode_switches().follow(session_id, controls);
}

/// Whether a reopen outcome means the agent took the reopen's MCP list. A
/// reopen the host answered left the agent on its earlier plan token.
pub(super) fn reached_agent(outcome: &Result<SessionReopenOutcome, String>) -> bool {
    matches!(outcome, Ok(outcome) if !outcome.answered_by_host)
}

/// Convert a reopen response into the outcome plus whether its model list is
/// legacy-only (`set_model` uses the legacy request, issue #822).
pub(super) trait IntoSessionReopenOutcome {
    fn into_session_reopen_outcome(self) -> (SessionReopenOutcome, bool);
}

fn reopen_outcome(
    modes: Option<agent_client_protocol::v1::schema::SessionModeState>,
    config_options: Option<Vec<SessionConfigOption>>,
    legacy: Option<SessionModelState>,
) -> (SessionReopenOutcome, bool) {
    let resolved = resolve_models(config_options.as_deref(), legacy);
    (
        SessionReopenOutcome {
            modes,
            models: resolved.models,
            config_options,
            answered_by_host: false,
            recovered_cwd: None,
        },
        resolved.legacy_only,
    )
}

impl IntoSessionReopenOutcome for LoadSessionResponse {
    fn into_session_reopen_outcome(self) -> (SessionReopenOutcome, bool) {
        reopen_outcome(self.modes, self.config_options, None)
    }
}

impl IntoSessionReopenOutcome for ResumeSessionResponse {
    fn into_session_reopen_outcome(self) -> (SessionReopenOutcome, bool) {
        reopen_outcome(self.modes, self.config_options, None)
    }
}

impl IntoSessionReopenOutcome for WithLegacyModels<LoadSessionResponse> {
    fn into_session_reopen_outcome(self) -> (SessionReopenOutcome, bool) {
        reopen_outcome(
            self.response.modes,
            self.response.config_options,
            self.legacy,
        )
    }
}

impl IntoSessionReopenOutcome for WithLegacyModels<ResumeSessionResponse> {
    fn into_session_reopen_outcome(self) -> (SessionReopenOutcome, bool) {
        reopen_outcome(
            self.response.modes,
            self.response.config_options,
            self.legacy,
        )
    }
}

/// Stable prefix tagging an agent-side `ErrorCode::AUTH_REQUIRED` (-32000)
/// failure at the manager's `Err(String)` boundary (the
/// `ACP_TURN_IN_PROGRESS` convention). `agent_client_protocol::Error`'s
/// `Display` drops the JSON-RPC code, so without the tag the WS taxonomy and
/// the desktop renderer cannot distinguish "authenticate first" from a
/// generic failure. The renderer prefix-matches this string (stories 5/6).
pub const ACP_AUTH_REQUIRED_PREFIX: &str = "ACP_AUTH_REQUIRED";

/// Stable prefix tagging an agent-side `ErrorCode::RESOURCE_NOT_FOUND` (-32002)
/// failure, the agent's answer to a reopen of a session it does not have
/// (issue #1303: a Claude account that never saw the transcript).
pub const ACP_RESOURCE_NOT_FOUND_PREFIX: &str = "ACP_RESOURCE_NOT_FOUND";

/// Wire-string for an agent error crossing the manager's `Err(String)`
/// boundary: `ErrorCode::AUTH_REQUIRED` gets the [`ACP_AUTH_REQUIRED_PREFIX`]
/// tag, `ErrorCode::RESOURCE_NOT_FOUND` the [`ACP_RESOURCE_NOT_FOUND_PREFIX`]
/// tag, a recognized provider failure gets its `ACP_PROVIDER_*` tag
/// ([`tag_provider_error`](crate::acp::provider_errors::tag_provider_error));
/// every other error carries its client-safe message. The message never
/// includes the error's raw `data`.
pub(super) fn acp_err_wire_string(error: agent_client_protocol::Error) -> String {
    let detail = events::AcpErrorDetail::from(&error);
    match error.code {
        agent_client_protocol::ErrorCode::AUTH_REQUIRED => {
            format!("{ACP_AUTH_REQUIRED_PREFIX}: {}", detail.client_message())
        }
        agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND => {
            format!(
                "{ACP_RESOURCE_NOT_FOUND_PREFIX}: {}",
                detail.client_message()
            )
        }
        _ => crate::acp::provider_errors::tag_provider_error(&detail),
    }
}

/// Whether an agent's refusal to reopen `session_id` says that it does not have
/// that session. Not every agent answers `ErrorCode::RESOURCE_NOT_FOUND`: some send
/// `InvalidParams` or `InternalError` and say it in the message or in `data`. The
/// words must name this session or be nothing else, so that a missing file or
/// model is not taken for a missing session.
fn says_session_is_lost(error: &agent_client_protocol::Error, session_id: &str) -> bool {
    use agent_client_protocol::ErrorCode;
    match error.code {
        ErrorCode::RESOURCE_NOT_FOUND => return true,
        ErrorCode::AUTH_REQUIRED => return false,
        _ => {}
    }
    let id = session_id.to_ascii_lowercase();
    if id.is_empty() {
        return false;
    }
    let named = [
        format!("session not found: {id}"),
        format!("session {id} not found"),
        format!("session '{id}' not found"),
        format!("session \"{id}\" not found"),
        format!("invalid session identifier \"{id}\""),
    ];
    let data = extract_error_data_text(error.data.as_ref());
    let says_so = |text: &str| {
        let text = text.to_ascii_lowercase();
        named.iter().any(|words| text.contains(words))
            || matches!(
                text.trim().trim_end_matches('.'),
                "session not found" | "no previous sessions found for this project"
            )
    };
    says_so(&error.message) || data.as_deref().is_some_and(says_so)
}

/// `reopen_error` for a refused `session/load` or `session/resume`: a session
/// the agent does not have gets the [`ACP_RESOURCE_NOT_FOUND_PREFIX`] tag
/// whatever code the agent sent.
fn reopen_err_wire_string(error: agent_client_protocol::Error, session_id: &str) -> String {
    if says_session_is_lost(&error, session_id) {
        let detail = events::AcpErrorDetail::from(&error);
        return format!(
            "{ACP_RESOURCE_NOT_FOUND_PREFIX}: {}",
            detail.client_message()
        );
    }
    super::session_ext::reopen_error(error)
}

/// Give back the session writer a failed `session/load` or `session/resume`
/// on `agent` claimed, so a chat whose reopen failed never keeps an `Active`
/// writer that no agent holds.
pub(super) async fn release_failed_claim(
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
    agent: &str,
    claim: Option<crate::acp::session_persistence::WriterClaim>,
) {
    if let (Some(persistence), Some(claim)) = (persistence, claim) {
        persistence
            .release_claim(session_id, Some(agent), claim)
            .await;
    }
}

/// Answer a `session/load` or `session/resume` of a session this driver
/// already holds live, without sending it to the agent. Returns whether it
/// answered.
///
/// The agent's session is already set up, and the client reads history from
/// the persisted log. claude-acp rebuilds a live session when any reopen input
/// differs from the one it was created with (MCP servers, extra directories),
/// and the rebuild kills the background shells and subagents the session
/// started. Reopening the PWA on an idle-looking chat did this. The caller has
/// already refused the reopen when a prompt turn is running.
pub(super) fn answer_reopen_of_held_session(
    req_state: &Mutex<DriverState>,
    session_id: &str,
    op: &str,
    slot: &ReplySlot<SessionReopenOutcome>,
) -> bool {
    if req_state.lock().session_root(session_id).is_none() {
        return false;
    }
    log::info!(
        "[acp] session {} {op} answered by the host: the agent already holds it live",
        crate::logging::redact_session_id(session_id)
    );
    send_reply(
        slot,
        Ok(SessionReopenOutcome {
            modes: None,
            models: None,
            config_options: None,
            answered_by_host: true,
            recovered_cwd: None,
        }),
    );
    true
}

/// Parameters shared by a `session/load` or `session/resume` reopen attempt
/// and its optional single-retry worktree cwd-mismatch recovery (issue #1976).
pub(super) struct ReopenRequest<'a> {
    pub op: &'a str,
    pub session_id: &'a str,
    pub cwd: &'a str,
    pub additional_directories: &'a [PathBuf],
    pub supports_session_list: bool,
}

/// Parsed directory-mismatch signal extracted from a raw ACP JSON-RPC error
/// before [`acp_err_wire_string`] discards `error.data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CwdMismatch {
    pub hinted_directory: Option<String>,
}

/// Classification of a candidate directory discovered after a cwd-mismatch
/// error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RecoveredCwdDecision {
    /// Validated directory in the same git repository as the failed `cwd`.
    Valid(String),
    /// The discovered directory no longer exists on disk (deleted worktree).
    MissingOnDisk(String),
    /// Rejected by a security or scope boundary; caller keeps the original error.
    Rejected(&'static str),
}

/// Detect an agent-side directory mismatch (`InvalidParams` / `-32602` whose
/// message reports `"does not belong to cwd"` or carries `error.data.directory`
/// alongside a cwd/directory mismatch).
pub(super) fn detect_cwd_mismatch(error: &agent_client_protocol::Error) -> Option<CwdMismatch> {
    if error.code != agent_client_protocol::ErrorCode::INVALID_PARAMS {
        return None;
    }
    let hinted_directory = error
        .data
        .as_ref()
        .and_then(|data| data.get("directory"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(str::to_string);

    let data_text = extract_error_data_text(error.data.as_ref());
    let msg_lower = error.message.to_ascii_lowercase();
    let data_lower = data_text
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if msg_lower.contains("does not belong to cwd") || data_lower.contains("does not belong to cwd")
    {
        return Some(CwdMismatch { hinted_directory });
    }

    if hinted_directory.is_some()
        && (has_directory_mismatch_context(&msg_lower)
            || has_directory_mismatch_context(&data_lower)
            || msg_lower.trim() == "invalid params")
    {
        return Some(CwdMismatch { hinted_directory });
    }

    None
}

fn extract_error_data_text(data: Option<&Value>) -> Option<String> {
    let data = data?;
    if let Some(text) = data.as_str() {
        return Some(text.to_string());
    }
    for key in ["message", "details", "error", "reason"] {
        if let Some(text) = data.get(key).and_then(Value::as_str) {
            return Some(text.to_string());
        }
    }
    None
}

fn has_directory_mismatch_context(lower: &str) -> bool {
    lower.contains("cwd")
        || lower.contains("directory")
        || lower.contains("worktree")
        || lower.contains("mismatch")
}

fn canonical_git_common_dir(dir: &str) -> Option<String> {
    let raw = crate::worktree::git::run_git_env_success(
        &["rev-parse", "--git-common-dir"],
        Some(dir),
        &[],
    )
    .ok()?;
    if raw.is_empty() {
        return None;
    }
    let common = Path::new(&raw);
    let resolved = if common.is_absolute() {
        common.to_path_buf()
    } else {
        Path::new(crate::path_validation::git_path(dir).as_ref()).join(common)
    };
    let canonical = std::fs::canonicalize(&resolved).ok()?;
    let canonical_lossy = canonical.to_string_lossy();
    let plain = crate::path_validation::strip_verbatim_prefix(&canonical_lossy);
    Some(crate::worktree::worktree_path_key(&plain))
}

pub(super) async fn validate_recovered_cwd(
    original_cwd: &str,
    candidate_raw: &str,
) -> RecoveredCwdDecision {
    let candidate =
        crate::path_validation::strip_verbatim_prefix(candidate_raw.trim()).into_owned();
    if candidate.is_empty() || !Path::new(&candidate).is_absolute() {
        return RecoveredCwdDecision::Rejected("empty_or_relative");
    }
    if Path::new(&candidate)
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return RecoveredCwdDecision::Rejected("parent_dir_traversal");
    }
    if crate::acp::quick_chat::is_quick_chat_path(original_cwd)
        || crate::acp::quick_chat::listing_decision(&candidate)
            != crate::acp::quick_chat::ListingDecision::NotQuick
        || crate::acp::quick_chat::is_quick_chat_path(&candidate)
    {
        return RecoveredCwdDecision::Rejected("quick_chat_reserved");
    }
    if crate::worktree::same_directory_path(original_cwd, &candidate) {
        return RecoveredCwdDecision::Rejected("same_directory");
    }

    let orig = original_cwd.to_string();
    let cand = candidate.clone();
    match tokio::task::spawn_blocking(move || {
        let is_dir = std::fs::metadata(&cand)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        if !is_dir {
            return RecoveredCwdDecision::MissingOnDisk(cand);
        }
        match (
            canonical_git_common_dir(&orig),
            canonical_git_common_dir(&cand),
        ) {
            (Some(orig_common), Some(cand_common)) if orig_common == cand_common => {
                RecoveredCwdDecision::Valid(cand)
            }
            _ => RecoveredCwdDecision::Rejected("outside_git_repository"),
        }
    })
    .await
    {
        Ok(decision) => decision,
        Err(_) => RecoveredCwdDecision::Rejected("validation_task_failed"),
    }
}

fn missing_worktree_error(path: &str) -> String {
    let safe_path: String = path
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_MISSING_PATH_DISPLAY_CHARS)
        .collect();
    format!(
        "Cannot resume this chat: its worktree directory no longer exists on disk ({safe_path})."
    )
}

fn recompute_additional_directories(
    additional_directories: &[PathBuf],
    new_cwd: &str,
) -> Vec<PathBuf> {
    additional_directories
        .iter()
        .filter(|dir| !crate::worktree::same_directory_path(&dir.to_string_lossy(), new_cwd))
        .cloned()
        .collect()
}

fn record_reopen_state(
    req_state: &Mutex<DriverState>,
    session_id: &str,
    cwd: &str,
    outcome: &SessionReopenOutcome,
    legacy_only: bool,
) {
    let mut state = req_state.lock();
    state.set_session_root(session_id.to_string(), PathBuf::from(cwd));
    state
        .turn_models()
        .track(session_id, outcome.models.as_ref());
    if let (true, Some(models)) = (legacy_only, outcome.models.clone()) {
        state.mark_legacy_models(session_id.to_string(), models);
    } else {
        state.clear_legacy_models(session_id);
    }
}

async fn discover_session_cwd_via_list<ListFn, ListFut>(
    session_id: &str,
    timeout: Duration,
    list_sessions: &mut ListFn,
) -> Option<String>
where
    ListFn: FnMut(Option<String>) -> ListFut,
    ListFut: Future<Output = Result<ListSessionsResponse, agent_client_protocol::Error>>,
{
    let deadline = tokio::time::Instant::now() + timeout;
    let mut cursor: Option<String> = None;
    let mut seen_cursors: HashSet<String> = HashSet::new();

    for page in 0..MAX_LIST_SESSIONS_PAGES {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            log::warn!(
                "[acp] session {} session/list fallback timed out before page {}",
                crate::logging::redact_session_id(session_id),
                page + 1
            );
            return None;
        }
        match tokio::time::timeout(remaining, list_sessions(cursor.clone())).await {
            Ok(Ok(response)) => {
                if let Some(info) = response
                    .sessions
                    .iter()
                    .find(|info| info.session_id.0.as_ref() == session_id)
                {
                    let cwd = info.cwd.to_string_lossy().trim().to_string();
                    if !cwd.is_empty() {
                        return Some(cwd);
                    }
                    return None;
                }
                match response.next_cursor {
                    Some(next) if !next.is_empty() && seen_cursors.insert(next.clone()) => {
                        cursor = Some(next);
                    }
                    _ => break,
                }
            }
            Ok(Err(error)) => {
                log::warn!(
                    "[acp] session {} session/list fallback failed on page {}: {}",
                    crate::logging::redact_session_id(session_id),
                    page + 1,
                    acp_err_wire_string(error)
                );
                return None;
            }
            Err(_) => {
                log::warn!(
                    "[acp] session {} session/list fallback timed out on page {}",
                    crate::logging::redact_session_id(session_id),
                    page + 1
                );
                return None;
            }
        }
    }
    None
}

/// Timed `session/load` / `session/resume` with single-retry worktree
/// directory-mismatch recovery (issue #1976).
pub(super) async fn run_session_reopen_with_recovery<ReopenFn, ReopenFut, T>(
    req: ReopenRequest<'_>,
    cx: &ConnectionTo<Agent>,
    req_state: &Mutex<DriverState>,
    limit: ReopenLimit<'_>,
    mut send_reopen: ReopenFn,
) -> Result<SessionReopenOutcome, String>
where
    ReopenFn: FnMut(String, Vec<PathBuf>) -> ReopenFut,
    ReopenFut: Future<Output = Result<T, agent_client_protocol::Error>>,
    T: IntoSessionReopenOutcome,
{
    let (session_id, cwd, dirs) = (req.session_id, req.cwd, req.additional_directories);
    let result = run_session_reopen_within(limit, req, req_state, &mut send_reopen, |cursor| {
        let mut list_req = agent_client_protocol::v1::schema::ListSessionsRequest::new();
        if let Some(cursor) = cursor {
            list_req = list_req.cursor(cursor);
        }
        let cx = cx.clone();
        async move { cx.send_request(list_req).block_task().await }
    })
    .await;
    let Err(error) = &result else { return result };
    let again = || send_reopen(cwd.to_string(), dirs.to_vec());
    match super::opencode_sessions::reopen_fresh(req_state, session_id, limit, error, again).await {
        Some(Ok(outcome)) => {
            record_reopen_state(req_state, session_id, cwd, &outcome, false);
            Ok(outcome)
        }
        Some(failed) => failed,
        None => result,
    }
}

/// Single-future test helper preserving the pre-#1976 `run_session_reopen`
/// signature used by existing unit tests in `manager/tests.rs`.
#[cfg(test)]
pub(super) async fn run_session_reopen<Fut, T>(
    op: &str,
    session_id: &str,
    cwd: &str,
    req_state: &Mutex<DriverState>,
    request: Fut,
) -> Result<SessionReopenOutcome, String>
where
    Fut: Future<Output = Result<T, agent_client_protocol::Error>>,
    T: IntoSessionReopenOutcome,
{
    let mut request = Some(request);
    run_session_reopen_with(
        ReopenRequest {
            op,
            session_id,
            cwd,
            additional_directories: &[],
            supports_session_list: false,
        },
        req_state,
        |_cwd, _dirs| {
            request
                .take()
                .expect("single-future test helper called at most once")
        },
        |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
    )
    .await
}

/// [`run_session_reopen_within`] under the ordinary reopen limit.
#[cfg(test)]
pub(super) async fn run_session_reopen_with<ReopenFn, ReopenFut, ListFn, ListFut, T>(
    req: ReopenRequest<'_>,
    req_state: &Mutex<DriverState>,
    send_reopen: ReopenFn,
    list_sessions: ListFn,
) -> Result<SessionReopenOutcome, String>
where
    ReopenFn: FnMut(String, Vec<PathBuf>) -> ReopenFut,
    ReopenFut: Future<Output = Result<T, agent_client_protocol::Error>>,
    ListFn: FnMut(Option<String>) -> ListFut,
    ListFut: Future<Output = Result<ListSessionsResponse, agent_client_protocol::Error>>,
    T: IntoSessionReopenOutcome,
{
    let limit = ReopenLimit::Total(session_reopen_timeout());
    run_session_reopen_within(limit, req, req_state, send_reopen, list_sessions).await
}

/// Testable core of [`run_session_reopen_with_recovery`]: runs the initial
/// reopen attempt within `limit`, detects directory-mismatch errors before `error.data` is
/// stripped, discovers and validates the relocated worktree directory, and
/// retries once.
pub(super) async fn run_session_reopen_within<ReopenFn, ReopenFut, ListFn, ListFut, T>(
    limit: ReopenLimit<'_>,
    req: ReopenRequest<'_>,
    req_state: &Mutex<DriverState>,
    mut send_reopen: ReopenFn,
    mut list_sessions: ListFn,
) -> Result<SessionReopenOutcome, String>
where
    ReopenFn: FnMut(String, Vec<PathBuf>) -> ReopenFut,
    ReopenFut: Future<Output = Result<T, agent_client_protocol::Error>>,
    ListFn: FnMut(Option<String>) -> ListFut,
    ListFut: Future<Output = Result<ListSessionsResponse, agent_client_protocol::Error>>,
    T: IntoSessionReopenOutcome,
{
    let timeout = session_reopen_timeout();
    let first_attempt = limit
        .run(send_reopen(
            req.cwd.to_string(),
            req.additional_directories.to_vec(),
        ))
        .await;
    let first_attempt =
        super::session_ext::retry_busy_thread(first_attempt, limit, &req, &mut send_reopen).await;

    let raw_error = match first_attempt {
        Ok(Ok(response)) => {
            let (outcome, legacy_only) = response.into_session_reopen_outcome();
            record_reopen_state(req_state, req.session_id, req.cwd, &outcome, legacy_only);
            return Ok(outcome);
        }
        Ok(Err(error)) => error,
        Err(waited) => {
            log::warn!(
                "[acp] session {} {} timed out after {waited:.0?}; \
                 check agent stderr in RUST_LOG=debug",
                crate::logging::redact_session_id(req.session_id),
                req.op
            );
            return Err(format!("{} timed out after {waited:.0?}", req.op));
        }
    };

    let Some(mismatch) = detect_cwd_mismatch(&raw_error) else {
        return Err(reopen_err_wire_string(raw_error, req.session_id));
    };
    let original_wire_error = reopen_err_wire_string(raw_error, req.session_id);
    let redacted = crate::logging::redact_session_id(req.session_id);

    let (candidate, source) = if let Some(dir) = mismatch.hinted_directory {
        (dir, "error_data")
    } else if req.supports_session_list {
        match discover_session_cwd_via_list(req.session_id, timeout, &mut list_sessions).await {
            Some(dir) => (dir, "session_list"),
            None => {
                log::warn!(
                    "[acp] session {redacted} {} cwd mismatch recovery failed: \
                     session not found via session/list",
                    req.op
                );
                return Err(original_wire_error);
            }
        }
    } else {
        log::warn!(
            "[acp] session {redacted} {} cwd mismatch recovery skipped: \
             no directory hint and session/list unsupported",
            req.op
        );
        return Err(original_wire_error);
    };

    let recovered_cwd = match validate_recovered_cwd(req.cwd, &candidate).await {
        RecoveredCwdDecision::Valid(path) => path,
        RecoveredCwdDecision::MissingOnDisk(missing_path) => {
            log::warn!(
                "[acp] session {redacted} {} cwd mismatch recovery aborted: \
                 worktree directory missing on disk (source={source})",
                req.op
            );
            return Err(missing_worktree_error(&missing_path));
        }
        RecoveredCwdDecision::Rejected(reason) => {
            log::warn!(
                "[acp] session {redacted} {} cwd mismatch recovery rejected \
                 reason={reason} source={source}",
                req.op
            );
            return Err(original_wire_error);
        }
    };

    log::info!(
        "[acp] session {redacted} {} retrying once after cwd mismatch (source={source})",
        req.op
    );
    let retry_dirs = recompute_additional_directories(req.additional_directories, &recovered_cwd);
    let retry_attempt = limit
        .run(send_reopen(recovered_cwd.clone(), retry_dirs))
        .await;

    match retry_attempt {
        Ok(Ok(response)) => {
            let (mut outcome, legacy_only) = response.into_session_reopen_outcome();
            outcome.recovered_cwd = Some(recovered_cwd.clone());
            record_reopen_state(
                req_state,
                req.session_id,
                &recovered_cwd,
                &outcome,
                legacy_only,
            );
            log::info!(
                "[acp] session {redacted} {} recovered after cwd mismatch (source={source})",
                req.op
            );
            Ok(outcome)
        }
        Ok(Err(retry_error)) => {
            let wire = reopen_err_wire_string(retry_error, req.session_id);
            log::warn!(
                "[acp] session {redacted} {} retry after cwd mismatch failed: {wire}",
                req.op
            );
            Err(wire)
        }
        Err(waited) => {
            log::warn!(
                "[acp] session {redacted} {} retry after cwd mismatch timed out after {waited:.0?}",
                req.op
            );
            Err(format!("{} timed out after {waited:.0?}", req.op))
        }
    }
}

#[cfg(test)]
#[path = "reopen_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "reopen_props_tests.rs"]
mod props_tests;
