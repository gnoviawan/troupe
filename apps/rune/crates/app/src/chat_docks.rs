//! The bottom of a chat, one column wide: the agents tray, the cards that wait on the user, then
//! the composer or the card standing in its place. Every waiting card is a card of its own; only a
//! notice or a limit warning docks inside the composer.

use rune::{El, col};
use theme::Tokens;
use ui::ThinBar as _;
use ui::composer::view::Place;

use crate::State;
use crate::chat_strips::gutter;
use crate::chat_view::lenses;
use crate::composer::Host;
use crate::crew::Ask;

/// The gap between a waiting card and what is under it.
const CARD_GAP: f32 = 14.0;
/// Between the bottom of a chat and what is above it, and the window's edge.
pub(crate) const EDGES: (f32, f32) = (12.0, 24.0);
/// How wide a conversation with a teammate is in Crew.
pub(crate) const MEMBER_COLUMN: f32 = 680.0;

/// The bottom of `session_id`'s chat, 12 points under what is above and 24 over the edge;
/// `place` is `Phone` in the phone workspace.
pub(crate) fn bottom(s: &State, t: &'static Tokens, session_id: &str, place: Place) -> El {
    let phone = place == Place::Phone;
    let elicitation = pending_elicitation(s, session_id);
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
        ("question-dock", vec![ui::chat::approvals::question_card(t, q, picks.of(id), picks.other_of(id), picks.is_minimized(id), phone, lenses(), asker(s, session_id))])
    } else if s.only_reads(session_id) {
        // The user reads a teammate's work here, and the host takes no words for it.
        ("work-dock", crate::crew::apart_dock(s, t, session_id, phone))
    } else {
        ("composer-dock", vec![crate::composer_view::composer(s, t, &Host::Chat(session_id.to_owned()), place)])
    };
    // The tray holds a 38-point slot (its strip and the 6-point gap) above the topmost card, in the
    // same column and as wide; opened, it grows upward over the chat.
    // A crew member's chat reads as a conversation, so it has none.
    let tray = (matches!(name, "composer-dock" | "work-dock") && s.crew_member_for_chat(session_id).is_none()).then(|| crate::chat_agents_tray::agents_tray(s, t, session_id, place)).flatten();
    let goal = matches!(name, "composer-dock" | "work-dock").then(|| crate::chat_goal::goal_card(s, t, session_id, phone)).flatten().map(|card| card.mb(8.0));
    let stack = col().key(stack_key(name, session_id)).w_full().shrink().min_h(0.0).children(tray).children(prompt_cards(s, t, session_id, phone)).children(goal).children(parts);
    let narrow = s.composer_narrow(&Host::Chat(session_id.to_owned()));
    // A teammate's message box is as wide as their words, and as far from the edge as a group's.
    let (stack, edge) = if s.crew_member_for_chat(session_id).is_some() {
        (stack.max_w(MEMBER_COLUMN).self_center(), if phone { 12.0 } else { 18.0 })
    } else {
        (stack, EDGES.1)
    };
    gutter(format!("{name}-{session_id}"), phone, narrow, EDGES.0, edge, stack).shrink().min_h(0.0)
}

/// What a chat has at its bottom, as wide as its column.
fn stack_key(name: &str, session_id: &str) -> String {
    format!("{name}-stack-{session_id}")
}

/// The keys of the cards that stand where a chat has its message box, drawn or not: the toasts
/// lie over none of their buttons.
pub(crate) fn in_a_boxs_place(s: &State) -> Vec<String> {
    let acp = &s.session.chat.acp;
    let forms = acp.pending_elicitations.values().map(|form| stack_key("elicitation-dock", &form.session_id));
    let installs = acp.pending_mcp_installs.values().filter_map(|install| Some(stack_key("mcp-install-dock", install.get("sessionId")?.as_str()?)));
    let questions = acp.pending_questions.values().map(|question| stack_key("question-dock", &question.session_id));
    forms.chain(installs).chain(questions).collect()
}

/// Who asks, in a teammate's chat; the sheets say "the agent" of any other.
pub(crate) fn asker<'s>(s: &'s State, session_id: &str) -> Option<&'s str> {
    s.crew_chat_member(session_id).map(|member| member.name.as_str())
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

/// Whether a permission or consent card waits on the user, over the composer or, for a crew
/// member's request, in the transcript.
pub(crate) fn card_waits(s: &State, session_id: &str) -> bool {
    permission_request(s, session_id).is_some()
        || s.crew_chat_request(session_id).is_some()
        || s.crew_dock_request(session_id).is_some()
        || s.crew_question(session_id).is_some()
        || browser_ticket(s, session_id).is_some()
        || crate::chat_strips::comu_ticket(s, session_id).is_some()
}

/// The permission request that the chat's own prompt asks. In a chat of the crew that is only one
/// that the crew's card can't answer (`State::crew_ask`), also while a question stands in the
/// composer's place. In any other it is the oldest, while the composer is on screen under it.
pub(crate) fn permission_request<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingPermission> {
    if s.crew_asks_in(session_id) {
        return match s.crew_ask(session_id) {
            Some(Ask::Prompt(prompt)) => Some(prompt),
            _ => None,
        };
    }
    let mut waiting = s.session.chat.acp.pending_permissions.values().filter(|p| p.session_id == session_id);
    waiting.next().filter(|_| !standing_in(s, session_id))
}

fn permission_card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    // A teammate's request is the crew's card here too, also over a question in the composer's place.
    if let Some(card) = crate::crew::approval_dock_card(s, t, session_id, phone) {
        // In a window too short for it the card scrolls.
        let name = format!("crew-approval-dock-{session_id}");
        let dock = crate::crew::scrolls_cards(col(), &name).key(name).w_full().shrink().min_h(0.0);
        return Some(dock.scroll(rune::ScrollSpec { stick_bottom: false }).child(card).thin_bar(t));
    }
    let request = permission_request(s, session_id)?;
    // `askingOrchestratedSubagent`: an orchestrated child's request names it.
    let child = s.session.chat.acp.asking_subagent(session_id, &request.agent_id);
    let asking = child.as_ref().map(|child| ui::chat::approvals::Asking {
        child,
        glyph: (lenses().agent_glyph)(s, t, &child.agent_id, child.config_id.as_deref(), Some(&child.name), 14.0),
    });
    let mut ways = lenses();
    let crews = s.crew_asks_in(session_id);
    if crews {
        ways.step = |s: &mut State, event| s.crew_prompt_step(event);
    }
    let who = s.crew_chat_member(session_id).map(|member| ui::chat::approvals::Asker {
        name: &member.name,
        face: s.in_crew().then(|| crate::crew::avatar(s, member, 36.0, ui::crew_face::Motion::Still)),
    });
    let card = ui::chat::approvals::permission_prompt_with(t, request, asking, phone, ways, who, Some(|s: &mut State, url: &str| s.request_link_open(url)));
    let note = asker(s, session_id).and_then(|name| always_note(t, request, name, phone));
    let over = crews.then(|| crate::crew::over_approval_prompt(s, t, &request.request_id, phone)).flatten();
    let after = crews.then(|| crate::crew::after_approval_prompt(s, t, &request.request_id, phone)).flatten();
    // The one card that gives way in a window too short for it: its details scroll.
    let dock = col().key(format!("permission-dock-{session_id}")).w_full().shrink().min_h(0.0).children(over).child(card).children(note).children(after);
    Some(if crews { crate::crew::stands_as_card(dock, crate::crew::PROMPT, &request.request_id) } else { dock })
}

/// Under a teammate's request that offers an "Always": that answer is the AI's own to keep, and is
/// no rule of the crew, which About lists and can end.
fn always_note(t: &Tokens, request: &model::acp::approvals::PendingPermission, name: &str, phone: bool) -> Option<El> {
    let field = |o: &serde_json::Value, key: &str| o.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
    let always = request.options.as_array()?.iter().find(|o| field(o, "kind").as_deref() == Some("allow_always"))?;
    let label = field(always, "name").filter(|name| !name.trim().is_empty())?;
    let words = format!(
        "\"{}\" is kept by {name}'s AI, not by Troupe. It can cover more than this one, and About {name} can't show or end it.",
        label.trim()
    );
    let font = if phone { ui::type_::sans(15.0, 400.0, 20.0) } else { ui::type_::sans(12.0, 400.0, 16.0) };
    Some(rune::text(words).key("permission-always-note").font(font).color(t.colors.muted_foreground).wrap_anywhere().px(16.0).pt(8.0))
}

/// Whether a card stands in the composer's place.
pub(crate) fn standing_in(s: &State, session_id: &str) -> bool {
    pending_elicitation(s, session_id).is_some()
        || (s.pending_mcp_install(session_id).is_some() && !crate::chat_strips::closed(s, session_id))
        || pending_question(s, session_id).is_some()
}

/// The oldest question waiting in the chat (`pendingQuestion`). None while a Crew chat draws what is
/// asked among its messages.
pub(crate) fn pending_question<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingQuestion> {
    s.session.chat.acp.pending_questions.values().find(|q| q.session_id == session_id).filter(|_| s.crew_question(session_id).is_none())
}

/// The oldest form the agent waits for in the chat, as [`pending_question`].
pub(crate) fn pending_elicitation<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingElicitation> {
    s.session.chat.acp.blocking_elicitation(session_id).filter(|_| s.crew_question(session_id).is_none())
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
