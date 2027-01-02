//! The bottom of a chat, one column wide: the agents tray, the cards that wait on the user, then
//! the composer or the card standing in its place. Every waiting card is a card of its own; only a
//! notice or a limit warning docks inside the composer.

use rune::{El, col};
use theme::Tokens;
use ui::composer::view::Place;

use crate::State;
use crate::chat_strips::gutter;
use crate::chat_view::lenses;
use crate::composer::Host;

/// The gap between a waiting card and what is under it.
const CARD_GAP: f32 = 14.0;

/// The bottom of `session_id`'s chat, 12 points under what is above and 24 over the edge;
/// `place` is `Phone` in the phone workspace.
pub(crate) fn bottom(s: &State, t: &'static Tokens, session_id: &str, place: Place) -> El {
    let phone = place == Place::Phone;
    let elicitation = s.session.chat.acp.blocking_elicitation(session_id);
    let install = s.pending_mcp_install(session_id).filter(|_| !crate::chat_strips::closed(s, session_id));
    let (name, parts) = if let Some(e) = elicitation {
        // An open select's list goes in the window layer (`elicitation_menus`).
        ("elicitation-dock", vec![crate::chat_view::elicitation_prompt(s, t, e, phone, &mut Vec::new())])
    } else if let Some(install) = install {
        // So does an open choice's menu (`mcp_install_menus`).
        let card = crate::mcp_card::card(s, t, install, phone, &mut Vec::new());
        let error = crate::chat_notices::error_notice(s, t, session_id, phone).map(|error| error.radius(16.0).mb(CARD_GAP));
        ("mcp-install-dock", error.into_iter().chain([card]).collect())
    } else if let Some(q) = pending_question(s, session_id) {
        let picks = &s.session.chat.reader.picks;
        let id = &q.question_id;
        ("question-dock", vec![ui::chat::approvals::question_card(t, q, picks.of(id), picks.other_of(id), picks.is_minimized(id), phone, lenses())])
    } else {
        ("composer-dock", vec![crate::composer_view::composer(s, t, &Host::Chat(session_id.to_owned()), place)])
    };
    // The tray holds a 38-point slot (its strip and the 6-point gap) above the topmost card, in the
    // same column and as wide; opened, it grows upward over the chat.
    let tray = (name == "composer-dock").then(|| crate::chat_agents_tray::agents_tray(s, t, session_id, place)).flatten();
    let goal = (name == "composer-dock").then(|| crate::chat_goal::goal_card(s, t, session_id, phone)).flatten().map(|card| card.mb(8.0));
    let stack = col().w_full().shrink().min_h(0.0).children(tray).children(prompt_cards(s, t, session_id, phone)).children(goal).children(parts);
    let narrow = s.composer_narrow(&Host::Chat(session_id.to_owned()));
    gutter(format!("{name}-{session_id}"), phone, narrow, 12.0, 24.0, stack).shrink().min_h(0.0)
}

/// The cards that wait on the user over the composer, each with its gap under it: a question the
/// agent does not wait for, the browser and Computer Use consents, an automation suggestion, then
/// the agent's permission request.
pub(crate) fn prompt_cards(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Vec<El> {
    crate::async_question::card(s, t, session_id, phone)
        .into_iter()
        .chain(consent_card(s, t, session_id, phone))
        .chain(crate::chat_strips::cards(s, t, session_id, phone))
        .chain(permission_card(s, t, session_id, phone))
        .map(|card| card.mb(CARD_GAP))
        .collect()
}

/// Whether a permission or consent card over the composer waits on the user.
pub(crate) fn card_waits(s: &State, session_id: &str) -> bool {
    permission_request(s, session_id).is_some() || browser_ticket(s, session_id).is_some() || crate::chat_strips::comu_ticket(s, session_id).is_some()
}

/// The chat's oldest permission request, while the composer is on screen under it.
fn permission_request<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingPermission> {
    s.session.chat.acp.pending_permissions.values().find(|p| p.session_id == session_id).filter(|_| !standing_in(s, session_id))
}

fn permission_card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let request = permission_request(s, session_id)?;
    // `askingOrchestratedSubagent`: an orchestrated child's request names it.
    let child = s.session.chat.acp.asking_subagent(session_id, &request.agent_id);
    let asking = child.as_ref().map(|child| ui::chat::approvals::Asking {
        child,
        glyph: (lenses().agent_glyph)(s, t, &child.agent_id, child.config_id.as_deref(), Some(&child.name), 14.0),
    });
    let card = ui::chat::approvals::permission_prompt_with(t, request, asking, phone, lenses(), Some(|s: &mut State, url: &str| s.request_link_open(url)));
    // The one card that gives way in a window too short for it: its details scroll.
    Some(col().key(format!("permission-dock-{session_id}")).w_full().shrink().min_h(0.0).child(card))
}

/// Whether a card stands in the composer's place.
pub(crate) fn standing_in(s: &State, session_id: &str) -> bool {
    s.session.chat.acp.blocking_elicitation(session_id).is_some()
        || (s.pending_mcp_install(session_id).is_some() && !crate::chat_strips::closed(s, session_id))
        || pending_question(s, session_id).is_some()
}

/// The oldest question waiting in the chat (`pendingQuestion`).
pub(crate) fn pending_question<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingQuestion> {
    s.session.chat.acp.pending_questions.values().find(|q| q.session_id == session_id)
}

/// The browser consent this chat's `BrowserConsentCard` asks, while a host ticket waits, unless the
/// focused browser pane's consent strip already hosts it (`useConsentStripHost`).
fn browser_ticket<'s>(s: &'s State, session_id: &str) -> Option<&'s serde_json::Value> {
    let closed = s.session.chat.acp.sessions.get(session_id).is_none_or(|x| x.status == model::acp::types::SessionStatus::Closed);
    // The strip the last view drew hosts its ticket (`useConsentStripHost`); a strip not on
    // screen (another route, an SSH workspace, the quick chat) hosts nothing.
    let hosted = s.session.strips.strip_last.borrow().clone();
    // An overlay covering the workspace hands the card to the corner (`showBrowserConsentCard`).
    if s.session.strips.overlay_drawn.get() {
        return None;
    }
    s.session.chat
        .acp
        .pending_browser_consents
        .values()
        .filter(|v| hosted.is_none() || request_of(v) != hosted)
        .find(|v| v.get("sessionId").and_then(serde_json::Value::as_str) == Some(session_id))
        .filter(|_| !closed)
}

fn request_of(ticket: &serde_json::Value) -> Option<String> {
    ticket.get("requestId").and_then(serde_json::Value::as_str).map(str::to_owned)
}

fn consent_card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let ticket = browser_ticket(s, session_id)?;
    let agent = s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned()));
    let armed = request_of(ticket).is_some_and(|id| s.consent_drawn(crate::consent_host::Surface::Chat, &id));
    let card = ui::chat::consent::card(t, ticket, agent.as_deref().unwrap_or("The agent"), phone, ui::chat::comu_consent::Place::Chat, armed, |s: &mut State, request, option| {
        s.browser_consent_answer(crate::consent_host::Surface::Chat, request, option)
    });
    Some(col().key(format!("browser-consent-dock-{session_id}")).w_full().child(card))
}
