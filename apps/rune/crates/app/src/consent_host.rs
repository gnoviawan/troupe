//! Consent cards' arming and the root Computer Use consent host.
//!
//! `useConsentArmed` (`browser/consent-intent.ts`): every consent card's answers (the browser
//! strip, the in-chat browser card and the Computer Use card) take presses only a moment
//! after the card showed, per request ([`model::consent_arm`]). An unarmed button is drawn
//! disabled and its press does nothing (it never falls through to what is under the card); the
//! answer paths check again.
//!
//! `ComuConsentCardHost` (`comu/ComuConsentCardHost.tsx`): a pending Computer Use ticket whose
//! chat did not draw its card this frame (`ChatUi::drawn`: the chat is not on screen, or it is
//! closed), and every pending ticket while an overlay covers the workspace (the chat then hides
//! its own card), shows in a corner stack at the bottom right, above the overlays.
//!
//! React mounts a separate card in each place, each with its own `useConsentArmed`, so a card
//! that moves to another surface (the strip, a chat, the corner) waits again: arming is keyed by
//! surface and request ([`Surface::key`]), and only the cards the last view drew count as shown
//! (`StripsUi::consent_shown`, which each surface fills as it draws). A card drawn before the
//! arming poll saw it wakes the window once, so its wait starts at once.
//!
//! React's corner host sits at z-60, above the dialogs, and takes presses while one is open.
//! Rune's modal stack makes everything outside the top modal inert and has no way to exempt a
//! layer, so while a modal surface is open the corner stack becomes the top modal itself: its
//! dismissal does nothing (Escape and presses outside it are ignored, so the dialog under it
//! stays open), and focus moves to the stack, not to an answer, and goes back to the dialog when
//! the last card leaves. The cost: the dialog under it takes no input until the cards are
//! answered.

use rune::{El, col};
use serde_json::Value;
use theme::Tokens;
use ui::chat::comu_consent::Place;
use ui::overlay::ModalSurface;

use crate::State;
use crate::composer::Host;

/// React's `max-w-sm`.
const CORNER_MAX_W: f32 = 384.0;
/// React's `right-4 bottom-4` and the `2rem` the stack leaves free of the window.
const CORNER_INSET: f32 = 16.0;

/// Where a consent card is drawn; each place arms on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Surface {
    /// `BrowserConsentStrip` in the focused browser pane.
    Strip,
    /// A chat's browser or Computer Use card over its composer.
    Chat,
    /// The Computer Use corner host (`ComuConsentCardHost`).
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
        self.strips.arming.armed(&surface.key(request_id), self.now)
    }

    /// Notes that the view draws `surface`'s card for `request_id` and says whether it takes
    /// answers yet. A card the arming poll has not seen wakes the window once, so the poll
    /// starts its wait.
    pub(crate) fn consent_drawn(&self, surface: Surface, request_id: &str) -> bool {
        let key = surface.key(request_id);
        self.strips.consent_shown.borrow_mut().insert(key.clone());
        if !self.strips.arming.tracked(&key)
            && self.strips.consent_woke.borrow_mut().insert(key.clone())
            && let Some(wake) = &self.waker
        {
            wake();
        }
        self.consent_armed(surface, request_id)
    }

    /// The request the strip drew in the view being built, if any.
    fn strip_drawn(&self) -> Option<String> {
        let prefix = Surface::Strip.prefix();
        self.strips.consent_shown.borrow().iter().find_map(|k| k.strip_prefix(prefix).map(str::to_owned))
    }

    /// Before the view builds: what the strip drew last becomes `strip_last`, and the draw set
    /// starts empty.
    pub(crate) fn consent_view_start(&self) {
        let strip = self.strip_drawn();
        *self.strips.strip_last.borrow_mut() = strip;
        self.strips.consent_shown.borrow_mut().clear();
    }

    /// Notes the consent cards the last view drew. Returns whether the view must draw again (a
    /// card armed; an overlay came or went, which moves the Computer Use cards between the chats
    /// and the corner; or the strip came, went or changed ticket, which moves a browser ticket
    /// between the strip and its chat) and when the next card arms.
    pub(crate) fn consent_arm_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let shown: Vec<String> = self.strips.consent_shown.borrow().iter().cloned().collect();
        let (armed, next) = self.strips.arming.track(shown, now);
        let arming = &self.strips.arming;
        self.strips.consent_woke.borrow_mut().retain(|key| !arming.tracked(key));
        if armed {
            log::debug!("[consent] a consent card armed");
        }
        let overlay = self.strips.overlay_drawn.get();
        let flipped = overlay != std::mem::replace(&mut self.strips.overlay_seen, overlay);
        // The chats drew their browser cards for the strip before the last one.
        let strip_moved = *self.strips.strip_last.borrow() != self.strip_drawn();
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
        let drawn = self.chat.drawn.borrow();
        self.chat.acp.pending_comu_consents.values().filter(|t| overlay || !self.chat_hosts(t, &drawn)).collect()
    }
}

/// `ComuConsentCardHost`: the corner stack of the unhosted Computer Use cards, pushed onto
/// `layer` above what it holds; `overlay` says an overlay covers the workspace, and
/// `modal` says a modal surface is open under it: the stack then becomes the top modal.
pub(crate) fn corner(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), overlay: bool, modal: bool, layer: &mut Vec<El>) {
    if *s.strips.strip_last.borrow() != s.strip_drawn()
        && let Some(wake) = &s.waker
    {
        // The chats drew their browser cards for the last strip: draw them again.
        wake();
    }
    if s.strips.overlay_drawn.replace(overlay) != overlay
        && !s.chat.acp.pending_comu_consents.is_empty()
        && let Some(wake) = &s.waker
    {
        // The chats drew their Computer Use cards for the last overlay state: draw them again.
        wake();
    }
    let unhosted = s.unhosted_comu_consents(overlay);
    if unhosted.is_empty() {
        return;
    }
    let cards: Vec<El> = unhosted
        .into_iter()
        .map(|ticket| {
            let session = session_of(ticket).unwrap_or_default().to_owned();
            let agent = s.shown_agent_name(&Host::Chat(session));
            let armed = request_of(ticket).is_some_and(|id| s.consent_drawn(Surface::Corner, id));
            ui::chat::comu_consent::card(t, ticket, agent.as_deref(), phone, Place::Corner, armed, |s: &mut State, request, option| {
                s.comu_consent_answer(Surface::Corner, request, option)
            })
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
    let stack = if modal {
        log::debug!("[comu] corner consent host above a modal");
        // Focus lands on the stack, never on an answer a key press could take.
        let focus = col().key("comu-consent-card-host-focus").w_full().focusable(true).tab_index(-1).no_focus_ring().autofocus().child(stack);
        col().key("comu-consent-card-host-modal").w(width).child(focus).modal_surface(false, |_: &mut State| {})
    } else {
        stack
    };
    layer.push(stack.pin(None, None, Some(CORNER_INSET), Some(CORNER_INSET)));
}
