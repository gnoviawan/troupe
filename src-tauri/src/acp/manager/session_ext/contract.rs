//! Codex uses a `systemPrompt` sent on a reopen only after it next compacts
//! the chat. A chat whose agent never got Troupe's contract (an imported chat,
//! a fork, one from before there was a contract) therefore gets all of it
//! with the next prompt. The chat's record remembers that it was delivered.

use super::*;
use crate::acp::host_mcp::contract::Told;
use crate::logging::redact_session_id;

fn tracks(state: &Mutex<DriverState>) -> bool {
    state.lock().session_ext_caps().codex
}

fn record(persistence: Option<&Arc<SessionPersistence>>, id: &str) {
    let Some(persistence) = persistence else {
        return;
    };
    match persistence.note_contract_delivered(id) {
        // A warm session has no record before it is promoted.
        Ok(()) | Err(SessionPersistenceError::SessionNotFound) => {}
        Err(error) => log::warn!(
            "[acp-sessions] session {}: could not note that the contract was delivered: {error}",
            redact_session_id(id)
        ),
    }
}

/// A new session was opened, or a warm one promoted.
pub(in super::super) fn remember_new_contract(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
) {
    if !tracks(state) {
        return;
    }
    let known = state.lock().told_of(session_id);
    if matches!(known, Some(Told::Contract { .. })) {
        record(persistence, session_id);
    }
}

/// The agent took a prompt that carried what it had yet to hear.
pub(in super::super) fn note_contract_heard(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
) {
    if tracks(state) && state.lock().told_of(session_id).is_some() {
        record(persistence, session_id);
    }
}

/// `told` is what a reopen alone lets the agent know.
pub(in super::super) fn note_reopened(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
    told: Told,
) {
    let never_told = told == Told::Reopened
        && tracks(state)
        && persistence.is_some_and(|persistence| {
            persistence.metadata(session_id).is_ok() && !persistence.contract_delivered(session_id)
        });
    let told = if never_told {
        log::info!(
            "[acp-sessions] session {} never got the contract; it goes with the next prompt",
            redact_session_id(session_id)
        );
        Told::Nothing
    } else {
        told
    };
    state.lock().note_opened(session_id, told);
}
