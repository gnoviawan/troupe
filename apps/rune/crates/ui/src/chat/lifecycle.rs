//! A chat's lifecycle notices:
//! - `ChatStoppedNotice` (`StoppedChatDock`): a stopped chat, docked at the top of the composer
//!   card with its reason, New chat and Resume chat (or Sign in).
//! - `AgentConnectionLamp`: the coloured dot with its spoken name.
//! - `PromptReconcileNotice`: a prompt the host has not confirmed yet, with its re-check.
//! - `PendingRestartBanner`: the chat still runs an agent version an update replaced.
//! - `AgentUpdateCta`: the launcher's Update → Updating… → Restart pill.
//! - The "Reconnecting…" / "Host offline" pill over the transcript.

use rune::{El, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::composer::dock::{self, Dock, Tone};
use crate::composer::glyphs::CIRCLE_PAUSE;
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use super::strips::{strip_bar, strip_text};
use crate::{Button, ButtonSize, ButtonVariant, Spinner};

/// What an `AgentConnectionLamp` shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lamp {
    Connected,
    Disconnected,
    /// A transport reconnect is in progress.
    Reconnecting,
    /// The host stopped on purpose; nothing retries fast.
    HostOffline,
}

impl Lamp {
    /// `connectionLabel`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::Disconnected => "Disconnected",
            Self::Reconnecting => "Reconnecting",
            Self::HostOffline => "Host offline",
        }
    }
}

/// `AgentConnectionLamp`: the dot in the state's colour, named for assistive tech unless the
/// text beside it already says the state (`decorative`).
pub fn lamp(t: &Tokens, state: Lamp, size: f32, decorative: bool) -> El {
    let c = &t.colors;
    let ink = match state {
        Lamp::Connected => c.connection,
        Lamp::Disconnected => c.destructive,
        Lamp::Reconnecting => c.warning,
        Lamp::HostOffline => c.muted_foreground,
    };
    let dot = el().size(size, size).radius(size / 2.0).fill(ink);
    let out = row().items_center().child(dot);
    if decorative { out.a11y_hidden() } else { out.role("img").label(state.label()) }
}

/// The stopped chat's dock.
pub struct Stopped {
    pub key: String,
    /// Why the chat stopped (a failed resume, a signed-out CLI).
    pub reason: Option<String>,
    /// "Resume chat", or "Sign in" for a signed-out CLI.
    pub action: &'static str,
    /// New chat is offered.
    pub new_chat: bool,
    pub phone: bool,
}

/// `ChatStoppedNotice`: "This chat stopped." and its reason, then New chat and the action.
pub fn stopped_notice<S: 'static>(t: &'static Tokens, spec: Stopped, on_action: impl Fn(&mut S) + 'static, on_new_chat: impl Fn(&mut S) + 'static) -> El {
    let phone = spec.phone;
    let new_chat = spec.new_chat.then(|| dock::ghost(phone, "New chat").build(t).key(format!("{}-new-chat", spec.key)).on_press(on_new_chat));
    Dock {
        role: "status",
        tone: Tone::Warning,
        icon: &CIRCLE_PAUSE,
        title: "This chat stopped.",
        text: Some(spec.reason.as_deref().unwrap_or("Resume it to go on where it left off.")),
        phone,
        secondary: new_chat.into_iter().collect(),
        hang: dock::size(phone).1,
        primary: Some(dock::primary(phone, spec.action).build(t).key(format!("{}-action", spec.key)).on_press(on_action)),
        dismiss: None,
        below: None,
        key: spec.key,
    }
    .build(t)
}

/// `PromptReconcileNotice`: "Waiting to confirm…" while the same turn is resent, "Outcome
/// unknown — check" once the host no longer knows, "Checking…" during a manual re-check.
pub fn reconcile_notice<S: 'static>(t: &'static Tokens, key: String, checking: bool, outcome_unknown: bool, phone: bool, on_recheck: impl Fn(&mut S) + 'static) -> El {
    let c = &t.colors;
    let words = if checking {
        "Checking…"
    } else if outcome_unknown {
        "Outcome unknown — check"
    } else {
        "Waiting to confirm…"
    };
    let button = Button::new(if outcome_unknown { "Re-check" } else { "Check now" })
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(checking)
        .build(t)
        .key(format!("{key}-recheck"))
        .on_press(on_recheck);
    let unknown = outcome_unknown && !checking;
    let (mark, ink) = if unknown {
        (icon(&i::HELP_CIRCLE, 14.0).color(c.foreground).a11y_hidden(), c.foreground)
    } else {
        (Spinner::new().size(13.0).decorative().build(c.muted_foreground, false), c.muted_foreground)
    };
    strip_bar(t, phone).key(key).child(mark).child(strip_text(words, phone).color(ink)).child(button)
}

/// `PendingRestartBanner`: this chat keeps the old version; the next chat with the agent takes
/// `version`, and Open new chat starts that chat now.
pub fn pending_restart_banner<S: 'static>(t: &'static Tokens, key: String, version: &str, opening: bool, phone: bool, on_open: impl Fn(&mut S) + 'static) -> El {
    let c = &t.colors;
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let words = format!("This chat still runs the old version — new version {version} applies to your next chat with this agent.");
    let open = Button::new(if opening { "Opening…" } else { "Open new chat" })
        .variant(ButtonVariant::Outline)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(opening)
        .build(t)
        .key(format!("{key}-new-chat"))
        .on_press(on_open);
    row()
        .key(key)
        .role("status")
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .items_center()
        .radius(6.0)
        .border(1.0, c.primary.alpha(0.3))
        .fill(c.primary.alpha(0.1))
        .child(text(words).font(font).color(c.foreground).wrap().min_w(0.0).grow(1.0))
        .child(open)
}

/// `AgentUpdateCta`: the launcher's one pill for an agent update, Update → Updating… →
/// Restart; `a11y` is its accessible name. A busy pill shows a spinner and takes no press.
#[allow(clippy::too_many_arguments)]
pub fn update_cta<S: 'static>(t: &'static Tokens, key: String, label: &str, a11y: &str, busy: bool, phone: bool, on_press: impl Fn(&mut S) + 'static) -> El {
    let c = &t.colors;
    let medium = if phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM };
    let mut pill = row()
        .key(key)
        .role("button")
        .label(a11y.to_owned())
        .disabled(busy)
        .gap(6.0)
        .px(10.0)
        .min_h(if phone { 44.0 } else { 24.0 })
        .items_center()
        .radius(9999.0)
        .fill(c.connection.alpha(0.15));
    if busy {
        pill = pill.child(crate::Spinner::new().size(11.0).decorative().build(c.connection, false).key("spinner")).opacity(0.7);
    } else {
        pill = pill.hover(c.connection.alpha(0.25)).focusable(true).on_press(on_press);
    }
    pill.child(text(label).font(medium).color(c.connection).single_line())
}

/// The transcript's "Reconnecting…" or "Host offline" pill.
pub fn transport_pill(t: &Tokens, key: String, host_offline: bool, phone: bool) -> El {
    let c = &t.colors;
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let state = if host_offline { Lamp::HostOffline } else { Lamp::Reconnecting };
    row()
        .key(key)
        .role("status")
        .gap(8.0)
        .px(8.0)
        .py(4.0)
        .items_center()
        .radius(8.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.background.alpha(0.8))
        .child(lamp(t, state, 8.0, true))
        .child(text(if host_offline { "Host offline" } else { "Reconnecting…" }).font(font).color(c.muted_foreground))
}
