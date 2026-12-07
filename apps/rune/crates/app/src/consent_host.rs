//! Consent cards' arming and the root Computer Use consent host.
//!
//! `useConsentArmed` (`browser/consent-intent.ts`): every consent card's answers (the browser
//! strip, the in-chat browser card and the Computer Use card) take presses only a moment
//! after the card showed, per request ([`model::consent_arm`]). An unarmed button is drawn
//! disabled and has no press handler; the answer paths check again.
//!
//! `ComuConsentCardHost` (`comu/ComuConsentCardHost.tsx`): a pending Computer Use ticket whose
//! chat did not draw its card this frame (`ChatUi::drawn`: the chat is not on screen, or it is
//! closed), and every pending ticket while an overlay covers the workspace, shows in a corner
//! stack at the bottom right, above the overlays.

use rune::{El, col};
use serde_json::Value;
use theme::Tokens;
use ui::chat::comu_consent::Place;

use crate::State;
use crate::composer::Host;

/// React's `max-w-sm`.
const CORNER_MAX_W: f32 = 384.0;
/// React's `right-4 bottom-4` and the `2rem` the stack leaves free of the window.
const CORNER_INSET: f32 = 16.0;

fn request_of(ticket: &Value) -> Option<&str> {
    ticket.get("requestId").and_then(Value::as_str)
}

fn session_of(ticket: &Value) -> Option<&str> {
    ticket.get("sessionId").and_then(Value::as_str)
}

impl State {
    /// Whether the consent card for `request_id` takes answers yet.
    pub(crate) fn consent_armed(&self, request_id: &str) -> bool {
        self.strips.arming.armed(request_id, self.now)
    }

    /// The requests whose consent cards are on screen: the strip's ticket, the browser tickets
    /// of the chats the last frame drew, and every Computer Use ticket (its chat or the corner
    /// host shows each one).
    fn consent_cards_shown(&self) -> Vec<String> {
        let drawn = self.drawn_chats();
        let mut shown: Vec<String> = Vec::new();
        if let Some(id) = self.browser_consent_host().and_then(|(_, t)| request_of(t)) {
            shown.push(id.to_owned());
        }
        let in_chat = self
            .chat
            .acp
            .pending_browser_consents
            .values()
            .filter(|t| self.chat_hosts(t, &drawn));
        let comu = self.chat.acp.pending_comu_consents.values();
        for id in in_chat.chain(comu).filter_map(request_of) {
            if !shown.iter().any(|s| s == id) {
                shown.push(id.to_owned());
            }
        }
        shown
    }

    /// Notes the consent cards that showed since the last poll. Returns whether one armed (its
    /// buttons draw again) and when the next one arms.
    pub(crate) fn consent_arm_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let shown = self.consent_cards_shown();
        let (armed, next) = self.strips.arming.track(shown, now);
        if armed {
            log::debug!("[consent] a consent card armed");
        }
        (armed, next)
    }

    /// An answer pressed on a Computer Use card: ignored until the card armed.
    pub(crate) fn comu_consent_answer(&mut self, request_id: String, option_id: String) {
        if !self.consent_armed(&request_id) {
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
        let drawn = self.chat.drawn.borrow();
        self.chat.acp.pending_comu_consents.values().filter(|t| overlay || !self.chat_hosts(t, &drawn)).collect()
    }
}

/// `ComuConsentCardHost`: the corner stack of the unhosted Computer Use cards, pushed onto
/// `layer` above what it holds; `overlay` says an overlay covers the workspace.
pub(crate) fn corner(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), overlay: bool, layer: &mut Vec<El>) {
    let unhosted = s.unhosted_comu_consents(overlay);
    if unhosted.is_empty() {
        return;
    }
    let cards: Vec<El> = unhosted
        .into_iter()
        .map(|ticket| {
            let session = session_of(ticket).unwrap_or_default().to_owned();
            let agent = s.shown_agent_name(&Host::Chat(session));
            let armed = request_of(ticket).is_some_and(|id| s.consent_armed(id));
            ui::chat::comu_consent::card(t, ticket, agent.as_deref(), phone, Place::Corner, armed, |s: &mut State, request, option| s.comu_consent_answer(request, option))
        })
        .collect();
    let width = (window.0 - 2.0 * CORNER_INSET).clamp(0.0, CORNER_MAX_W);
    let stack = col()
        .key("comu-consent-card-host")
        .w(width)
        .max_h((window.1 - 2.0 * CORNER_INSET).max(0.0))
        .gap(8.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .children(cards);
    layer.push(stack.pin(None, None, Some(CORNER_INSET), Some(CORNER_INSET)));
}
