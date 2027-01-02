//! A chat's notices: the stopped chat and the failed turn docked in its composer, the old-version
//! banner over the transcript, and the unconfirmed prompt's strip over the composer.

use rune::{El, col, row};
use theme::Tokens;

use crate::State;

#[path = "opencode_notice.rs"]
pub(crate) mod opencode;

/// The error the chat shows (`activeError`): its last error, unless dismissed or the
/// signed-out Codex note the stopped dock words itself.
fn active_error(s: &State, session_id: &str) -> Option<String> {
    let session = s.session.chat.acp.sessions.get(session_id)?;
    let raw = session.last_error.clone().flatten().filter(|e| !e.is_empty())?;
    (raw != crate::chat_lifecycle::CODEX_SIGNED_OUT && s.session.chat.reader.dismissed_error.get(session_id) != Some(&raw)).then_some(raw)
}

/// `StoppedChatDock`: a stopped chat that is not reopening says why and offers Resume chat
/// (Sign in for a signed-out Codex chat) and New chat; a clean stop keeps its composer instead.
pub(crate) fn stopped_dock(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let acp = &s.session.chat.acp;
    let session = acp.sessions.get(session_id)?;
    if session.status != model::acp::types::SessionStatus::Closed || s.chat_reopening(session_id) || !s.session.chat.loaded.contains(session_id) || s.resumable_stop(session_id) {
        return None;
    }
    if let Some(dock) = crate::codex_reopen::mismatch_dock(s, t, session_id, phone) {
        return Some(dock);
    }
    let codex = session.last_error.as_ref().and_then(Option::as_deref) == Some(crate::chat_lifecycle::CODEX_SIGNED_OUT);
    let sign_in = codex || s.chat_offers_sign_in(session_id);
    let reason = if codex {
        Some(crate::chat_lifecycle::CODEX_SIGNED_OUT.to_owned())
    } else {
        active_error(s, session_id).map(|raw| ui::chat::notice::format_agent_error(&raw))
    };
    let claude = s.claude_signed_out(session_id).is_some();
    let reason = if claude && reason.is_none() {
        session.last_error.clone().flatten().map(|raw| ui::chat::notice::format_agent_error(&raw))
    } else {
        reason
    };
    let spec = ui::chat::lifecycle::Stopped {
        key: format!("chat-stopped-{session_id}"),
        reason,
        action: if sign_in || claude { "Sign in" } else { "Resume chat" },
        new_chat: !codex,
        phone,
    };
    let (act, new) = (session_id.to_owned(), session_id.to_owned());
    Some(ui::chat::lifecycle::stopped_notice(
        t,
        spec,
        move |s: &mut State| if claude { s.claude_sign_in_chat(&act) } else { s.stopped_action(&act) },
        move |s: &mut State| s.stopped_new_chat(&new),
    ))
}

/// `ChatErrorNotice` for the chat's last error, unless the reader dismissed it. A crashed or
/// stopped chat offers Resume chat, which starts it again on a new process.
pub(crate) fn error_notice(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    if let Some(notice) = opencode::error_notice(s, t, session_id, phone) {
        return notice;
    }
    let session = s.session.chat.acp.sessions.get(session_id)?;
    let raw = active_error(s, session_id)?;
    use model::acp::types::SessionStatus;
    let closed = session.status == SessionStatus::Closed;
    // A failed launch has no agent to resume: its Retry starts the launch again
    // (`isFailedLaunch`, and `retryLabel` reading `Retry` when `launchConfigId` is set).
    let failed_launch = s.session.chat.acp.is_failed_launch(session_id);
    let stopped = matches!(session.status, SessionStatus::Closed | SessionStatus::Error) && !failed_launch;
    let busy = session.turn_busy();
    let can = if failed_launch {
        true
    } else if stopped {
        s.can_retry_stopped(session_id)
    } else {
        s.can_offer_retry(session_id)
    };
    let retry = (!busy && can).then_some(if stopped { "Resume chat" } else { "Retry" });
    let retry = if !busy && s.claude_signed_out(session_id).is_some() { Some("Sign in") } else { retry };
    let (details, retried, dismissed) = (session_id.to_owned(), session_id.to_owned(), session_id.to_owned());
    let error = raw.clone();
    let spec = ui::chat::notice::Spec {
        key: format!("chat-error-{session_id}"),
        title: if closed { "This chat stopped." } else { "The last turn did not finish." },
        message: ui::chat::notice::format_agent_error(&raw),
        code: session.last_error_code.flatten(),
        data: session.last_error_data.as_ref().and_then(Option::as_ref),
        details_open: s.session.chat.reader.error_details.contains(session_id),
        retry,
        phone,
    };
    let actions = ui::chat::notice::Actions {
        details: Box::new(move |s: &mut State| {
            let open = &mut s.session.chat.reader.error_details;
            if !open.remove(&details) {
                open.insert(details.clone());
            }
        }),
        retry: Box::new(move |s: &mut State| {
            if s.claude_signed_out(&retried).is_some() {
                s.claude_sign_in_chat(&retried)
            } else if s.session.chat.acp.is_failed_launch(&retried) {
                s.retry_failed_launch(&retried)
            } else if s.can_offer_retry(&retried) {
                s.retry_last_turn(&retried)
            } else {
                s.retry_stopped(&retried)
            }
        }),
        dismiss: Box::new(move |s: &mut State| {
            s.session.chat.reader.dismissed_error.insert(dismissed.clone(), error.clone());
        }),
    };
    let signed = session_id.to_owned();
    let sign_in = (s.chat_offers_sign_in(session_id) || s.chat_offers_terminal_sign_in(session_id)).then(|| {
        Box::new(move |s: &mut State| {
            if !s.recover_chat_sign_in(&signed) {
                s.chat_terminal_sign_in_begin(&signed);
            }
        }) as Box<dyn Fn(&mut State)>
    });
    Some(ui::chat::notice::error_notice_with(t, spec, actions, sign_in))
}

/// `PendingRestartBanner` over the transcript.
pub(crate) fn pending_restart_banner(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let (config, version) = s.pending_restart(session_id)?;
    let opening = s.pending_restart_opening(&config);
    let id = session_id.to_owned();
    let banner = ui::chat::lifecycle::pending_restart_banner(t, format!("pending-restart-{session_id}"), &version, opening, phone, move |s: &mut State| {
        s.open_pending_restart_chat(&id)
    });
    Some(col().key(format!("pending-restart-row-{session_id}")).w_full().px(if phone { 16.0 } else { 20.0 }).pt(8.0).child(banner))
}

/// `PromptReconcileNotice` above the composer, once the prompt has waited past the grace.
pub(crate) fn reconcile_notice(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let (checking, unknown) = s.reconcile_shown(session_id)?;
    let id = session_id.to_owned();
    let notice = ui::chat::lifecycle::reconcile_notice(t, format!("prompt-reconcile-{session_id}"), checking, unknown, phone, move |s: &mut State| s.recheck_prompt(&id));
    Some(
        col()
            .key(format!("prompt-reconcile-row-{session_id}"))
            .w_full()
            .items_center()
            .px(if phone { 16.0 } else { 20.0 })
            .pt(6.0)
            .child(row().w_full().max_w(ui::chat::COLUMN_MAX_W).child(notice)),
    )
}
