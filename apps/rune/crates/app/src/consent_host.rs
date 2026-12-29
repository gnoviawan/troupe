//! Consent cards' arming and the root Computer Use consent host.
//!
//! `useConsentArmed` (`browser/consent-intent.ts`): every consent card's answers (the browser
//! strip, the in-chat browser card and the Computer Use card) take presses only a moment
//! after the card showed, per request ([`model::consent_arm`]). An unarmed button is drawn
//! disabled and its press does nothing (it never falls through to what is under the card); the
//! answer paths check again.
//!
//! `ComuConsentCardHost` and `BrowserConsentCardHost`: a pending Computer Use or browser ticket
//! whose chat did not draw its card this frame (`ChatUi::drawn`: the chat is not on screen, or it
//! is closed), and every pending ticket while an overlay covers the workspace (the chat then hides
//! its own card), shows in a corner stack at the bottom right, above the overlays. Without it the
//! host waits for an answer nobody can give, and denies on its timeout.
//!
//! React's browser host shows nothing at all while the strip asks. Here only the ticket the strip
//! shows stays out of the corner, and only while no overlay covers the strip.
//!
//! React mounts a separate card in each place, each with its own `useConsentArmed`, so a card
//! that moves to another surface (the strip, a chat, the corner) waits again: arming is keyed by
//! surface and request ([`Surface::key`]), and only the cards the last view drew count as shown
//! (`StripsUi::consent_shown`, which each surface fills as it draws). A card drawn before the
//! arming poll saw it wakes the window once, so its wait starts at once.
//!
//! React's corner host sits at z-60, above the dialogs, and takes presses while one is open,
//! which keeps its focus, typing and Escape. Rune's modal stack makes everything outside the top
//! modal inert, so the stack is exempt from it ([`ui::overlay::corner`]).

use std::collections::BTreeSet;

use model::acp::Event;
use model::acp::approvals::{HOST_TICKET_PREFIX, PermissionRequestEvent};
use rune::{El, col};
use serde_json::Value;
use theme::Tokens;
use ui::chat::comu_consent::Place;
use ui::overlay::CORNER_INSET;

use crate::State;
use crate::composer::Host;

/// React's `max-w-sm`.
const CORNER_MAX_W: f32 = 384.0;

/// Where a consent card is drawn; each place arms on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Surface {
    /// `BrowserConsentStrip` in the focused browser pane.
    Strip,
    /// A chat's browser or Computer Use card over its composer.
    Chat,
    /// The corner stack.
    Corner,
}

impl Surface {
    fn prefix(self) -> &'static str {
        match self {
            Surface::Strip => "strip:",
            Surface::Chat => "chat:",
            Surface::Corner => "corner:",
        }
    }

    /// The arming key of this surface's card for `request_id`.
    pub(crate) fn key(self, request_id: &str) -> String {
        format!("{}{request_id}", self.prefix())
    }
}

fn request_of(ticket: &Value) -> Option<&str> {
    ticket.get("requestId").and_then(Value::as_str)
}

fn session_of(ticket: &Value) -> Option<&str> {
    ticket.get("sessionId").and_then(Value::as_str)
}

impl State {
    /// Whether `surface`'s consent card for `request_id` takes answers yet.
    pub(crate) fn consent_armed(&self, surface: Surface, request_id: &str) -> bool {
        self.session.strips.arming.armed(&surface.key(request_id), self.now)
    }

    /// Notes that the view draws `surface`'s card for `request_id` and says whether it takes
    /// answers yet. A card the arming poll has not seen wakes the window once, so the poll
    /// starts its wait.
    pub(crate) fn consent_drawn(&self, surface: Surface, request_id: &str) -> bool {
        let key = surface.key(request_id);
        self.session.strips.consent_shown.borrow_mut().insert(key.clone());
        if !self.session.strips.arming.tracked(&key)
            && self.session.strips.consent_woke.borrow_mut().insert(key.clone())
            && let Some(wake) = &self.waker
        {
            wake();
        }
        self.consent_armed(surface, request_id)
    }

    /// The request the strip drew in the view being built, if any.
    fn strip_drawn(&self) -> Option<String> {
        let prefix = Surface::Strip.prefix();
        self.session.strips.consent_shown.borrow().iter().find_map(|k| k.strip_prefix(prefix).map(str::to_owned))
    }

    /// Before the view builds: what the strip drew last becomes `strip_last`, and the draw set
    /// starts empty.
    pub(crate) fn consent_view_start(&self) {
        let strip = self.strip_drawn();
        *self.session.strips.strip_last.borrow_mut() = strip;
        self.session.strips.consent_shown.borrow_mut().clear();
    }

    /// Notes the consent cards the last view drew. Returns whether the view must draw again (a
    /// card armed; an overlay came or went, which moves the Computer Use cards between the chats
    /// and the corner; or the strip came, went or changed ticket, which moves a browser ticket
    /// between the strip and its chat) and when the next card arms.
    pub(crate) fn consent_arm_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let shown: Vec<String> = self.session.strips.consent_shown.borrow().iter().cloned().collect();
        let (armed, next) = self.session.strips.arming.track(shown, now);
        let arming = &self.session.strips.arming;
        self.session.strips.consent_woke.borrow_mut().retain(|key| !arming.tracked(key));
        if armed {
            log::debug!("[consent] a consent card armed");
        }
        let overlay = self.session.strips.overlay_drawn.get();
        let flipped = overlay != std::mem::replace(&mut self.session.strips.overlay_seen, overlay);
        // The chats drew their browser cards for the strip before the last one.
        let strip_moved = *self.session.strips.strip_last.borrow() != self.strip_drawn();
        (armed || flipped || strip_moved, next)
    }

    /// An answer pressed on a Computer Use card: ignored until that surface's card armed.
    pub(crate) fn comu_consent_answer(&mut self, surface: Surface, request_id: String, option_id: String) {
        if !self.consent_armed(surface, &request_id) {
            log::info!("[comu] consent answer before the card armed; ignored");
            return;
        }
        self.respond_comu_consent(request_id, option_id);
    }

    /// Whether a chat the last view drew shows `ticket`'s card: its chat is drawn and open, as
    /// `chat_strips::cards` draws it.
    fn chat_hosts(&self, ticket: &Value, drawn: &[String]) -> bool {
        session_of(ticket).is_some_and(|sid| drawn.iter().any(|d| d == sid) && !crate::chat_strips::closed(self, sid))
    }

    /// The pending Computer Use tickets no visible chat hosts: every one while `overlay`.
    fn unhosted_comu_consents(&self, overlay: bool) -> Vec<&Value> {
        let drawn = self.session.chat.drawn.borrow();
        self.session.chat.acp.pending_comu_consents.values().filter(|t| overlay || !self.chat_hosts(t, &drawn)).collect()
    }

    /// The pending browser tickets neither the strip nor a visible chat hosts: every one while
    /// `overlay`.
    pub(crate) fn unhosted_browser_consents(&self, overlay: bool) -> Vec<&Value> {
        let drawn = self.session.chat.drawn.borrow();
        let strip = self.strip_drawn();
        let hosted = |t: &Value| (strip.is_some() && request_of(t) == strip.as_deref()) || self.chat_hosts(t, &drawn);
        self.session.chat.acp.pending_browser_consents.values().filter(|t| overlay || !hosted(t)).collect()
    }

    /// `syncPendingPrompts` for `pendingPermissions` (`pending-permission-sync.ts`).
    ///
    /// A subscribe or snapshot list is the host's authority for that chat. Each request is
    /// installed with no event seq, so the history watermark cannot hide a request the log
    /// does not carry. An agent approval the host no longer lists is dropped. One whose answer is still in flight stays gone
    /// (`noteAnswering`). `None` means the reply carried no list, and the cards stay.
    pub(crate) fn replay_pending_permissions(&mut self, session_id: &str, pending: Option<Vec<Value>>) {
        self.replay_requests(session_id, pending, false);
    }

    /// The same for `pendingConsents`: the host's browser and Computer Use requests, which ride
    /// the same event but have a list of their own. An older host sends none.
    pub(crate) fn replay_pending_consents(&mut self, session_id: &str, pending: Option<Vec<Value>>) {
        self.replay_requests(session_id, pending, true);
    }

    fn replay_requests(&mut self, session_id: &str, pending: Option<Vec<Value>>, consents: bool) {
        let Some(pending) = pending else { return };
        let mut answering = self.permission_answers_in_flight();
        // An answer to a request of the other list says nothing here.
        answering.retain(|id, _| id.starts_with(HOST_TICKET_PREFIX) == consents);
        let mut listed = BTreeSet::new();
        let mut events = Vec::new();
        for raw in pending {
            let Some(id) = raw.get("requestId").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
                log::warn!("[consent] a pending permission has no request id");
                continue;
            };
            if raw.get("sessionId").and_then(Value::as_str) != Some(session_id) {
                continue;
            }
            if id.starts_with(HOST_TICKET_PREFIX) != consents {
                log::warn!("[consent] a pending request is in the wrong list");
                continue;
            }
            listed.insert(id.to_owned());
            if answering.contains_key(id) || self.request_settled(id) {
                continue;
            }
            match serde_json::from_value::<PermissionRequestEvent>(raw) {
                Ok(event) => events.push(event),
                Err(e) => log::warn!("[consent] a pending permission could not be read: {e}"),
            }
        }
        if consents {
            self.drop_unlisted_consents(session_id, &listed);
        } else {
            self.drop_unlisted_permissions(session_id, &listed);
        }
        self.note_unlisted_closed(session_id, &answering, &listed);
        let restored = events.len();
        for event in events {
            self.acp_step(Event::PermissionRequest(event, None));
        }
        if restored > 0 {
            log::info!("[consent] restored {restored} pending request(s), consents={consents}");
        }
    }

    /// Whether a listed request needs no card: its card shows, or its close overtook the list.
    /// The host never uses an id again.
    pub(crate) fn request_settled(&self, id: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.closed_consents.iter().any(|closed| closed == id) || acp.pending_browser_consents.contains_key(id) || acp.pending_comu_consents.contains_key(id)
    }

    fn drop_unlisted_consents(&mut self, session_id: &str, listed: &BTreeSet<String>) {
        let acp = &mut self.session.chat.acp;
        let before = acp.pending_browser_consents.len() + acp.pending_comu_consents.len();
        let keeps = |id: &String, ticket: &mut Value| session_of(ticket) != Some(session_id) || listed.contains(id);
        acp.pending_browser_consents.retain(keeps);
        acp.pending_comu_consents.retain(keeps);
        let dropped = before - acp.pending_browser_consents.len() - acp.pending_comu_consents.len();
        if dropped > 0 {
            log::info!("[consent] dropped {dropped} browser or Computer Use request(s) the host no longer holds");
        }
    }

    /// Drop this chat's approvals the host list leaves out. It never has a browser or Computer
    /// Use request: those have their own list.
    fn drop_unlisted_permissions(&mut self, session_id: &str, listed: &BTreeSet<String>) {
        let acp = &mut self.session.chat.acp;
        let before = acp.pending_permissions.len();
        acp.pending_permissions.retain(|id, pending| pending.session_id != session_id || listed.contains(id));
        let dropped = before - acp.pending_permissions.len();
        if dropped > 0 {
            log::info!("[consent] dropped {dropped} pending permission(s) the host no longer holds");
        }
    }
}

/// The corner stack of the unhosted browser and Computer Use cards, pushed onto `layer` above what it holds; `overlay` says an overlay covers the workspace.
pub(crate) fn corner(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), overlay: bool, layer: &mut Vec<El>) {
    if *s.session.strips.strip_last.borrow() != s.strip_drawn()
        && let Some(wake) = &s.waker
    {
        // The chats drew their browser cards for the last strip: draw them again.
        wake();
    }
    if s.session.strips.overlay_drawn.replace(overlay) != overlay
        && !(s.session.chat.acp.pending_comu_consents.is_empty()
            && s.session.chat.acp.pending_browser_consents.is_empty()
            && s.groups_on_screen().is_empty()
            && s.crew_ui.rooms.looks.is_empty())
        && let Some(wake) = &s.waker
    {
        // The chats drew their cards for the last overlay state: draw them again.
        // A talk that lay under one is looked at now, which its marks go by.
        wake();
    }
    let mut cards: Vec<El> = s
        .unhosted_browser_consents(overlay)
        .into_iter()
        .map(|ticket| {
            let agent = s.shown_agent_name(&Host::Chat(session_of(ticket).unwrap_or_default().to_owned()));
            let armed = request_of(ticket).is_some_and(|id| s.consent_drawn(Surface::Corner, id));
            ui::chat::consent::card(t, ticket, agent.as_deref().unwrap_or("The agent"), phone, Place::Corner, armed, |s: &mut State, request, option| {
                s.browser_consent_answer(Surface::Corner, request, option)
            })
        })
        .collect();
    let comu = s
        .unhosted_comu_consents(overlay)
        .into_iter()
        .map(|ticket| {
            let session = session_of(ticket).unwrap_or_default().to_owned();
            let agent = s.shown_agent_name(&Host::Chat(session));
            let armed = request_of(ticket).is_some_and(|id| s.consent_drawn(Surface::Corner, id));
            ui::chat::comu_consent::card(t, ticket, agent.as_deref(), phone, Place::Corner, armed, |s: &mut State, request, option| {
                s.comu_consent_answer(Surface::Corner, request, option)
            })
        });
    cards.extend(comu);
    if cards.is_empty() {
        return;
    }
    let width = (window.0 - 2.0 * CORNER_INSET).clamp(0.0, CORNER_MAX_W);
    let stack = col()
        .key("comu-consent-card-host")
        .w(width)
        .max_h((window.1 - 2.0 * CORNER_INSET).max(0.0))
        .gap(8.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .children(cards);
    layer.push(ui::overlay::corner(stack));
}
