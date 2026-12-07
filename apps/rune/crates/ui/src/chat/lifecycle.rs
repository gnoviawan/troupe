//! A chat's lifecycle notices:
//! - `ChatStoppedNotice` (`StoppedChatDock`): a stopped chat, docked at the top of the composer
//!   card with its reason, New chat and Resume chat (or Sign in).
//! - `AgentConnectionLamp`: the coloured dot with its spoken name.
//! - `PromptReconcileNotice`: a prompt the host has not confirmed yet, with its re-check.
//! - `PendingRestartBanner`: the chat still runs an agent version an update replaced.
//! - `AgentUpdateCta`: the launcher's Update → Updating… → Restart pill.
//! - The "Reconnecting…" / "Host offline" pill over the transcript.

use rune::{El, el, row, text};
use theme::Tokens;

use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant};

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
    let c = &t.colors;
    let title = "This chat stopped.";
    let reason = spec.reason.unwrap_or_else(|| "Resume it to go on where it left off.".to_owned());
    let words = format!("{title} {reason}");
    let (font, line) = if spec.phone { (15.0, 22.0) } else { (12.0, 20.0) };
    let message = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .items_start()
        .child(row().h(line).items_center().child(el().size(7.0, 7.0).radius(4.0).fill(c.warning)).a11y_hidden())
        .child(
            text(words)
                .font(sans(font, 400.0, line))
                .color(c.muted_foreground)
                .spans(vec![rune::Span::new(0, title.len()).color(c.foreground).weight(500.0)])
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        );
    let height = if spec.phone { 44.0 } else { 28.0 };
    let mut buttons = row().gap(6.0).items_center();
    if spec.new_chat {
        buttons = buttons.child(
            Button::new("New chat")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .ink(c.muted_foreground)
                .build(t)
                .key(format!("{}-new-chat", spec.key))
                .h(height)
                .px(8.0)
                .on_press(on_new_chat),
        );
    }
    buttons = buttons.child(
        Button::new(spec.action)
            .size(ButtonSize::Xs)
            .build(t)
            .key(format!("{}-action", spec.key))
            .h(height)
            .px(12.0)
            .on_press(on_action),
    );
    rune::col()
        .key(spec.key)
        .role("status")
        .w_full()
        .gap(10.0)
        .py(10.0)
        .pl(16.0)
        .pr(10.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(row().w_full().gap(10.0).items_center().flex_wrap().child(message).child(buttons))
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
    let (font, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let button = Button::new(if outcome_unknown { "Re-check" } else { "Check now" })
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .disabled(checking)
        .build(t)
        .key(format!("{key}-recheck"))
        .h(if phone { 44.0 } else { 20.0 })
        .px(6.0)
        .on_press(on_recheck);
    row()
        .key(key)
        .role("status")
        .gap(6.0)
        .px(10.0)
        .py(4.0)
        .items_center()
        .radius(9999.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.muted.alpha(0.4))
        .child(lamp(t, Lamp::Reconnecting, 8.0, true))
        .child(text(words).font(sans(font, 400.0, line)).color(c.muted_foreground))
        .child(button)
}

/// `PendingRestartBanner`: this chat keeps the old version; the next chat with the agent takes
/// `version`, and Open new chat starts that chat now.
pub fn pending_restart_banner<S: 'static>(t: &'static Tokens, key: String, version: &str, opening: bool, phone: bool, on_open: impl Fn(&mut S) + 'static) -> El {
    let c = &t.colors;
    let (font, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let words = format!("This chat still runs the old version — new version {version} applies to your next chat with this agent.");
    let open = Button::new(if opening { "Opening…" } else { "Open new chat" })
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xs)
        .disabled(opening)
        .build(t)
        .key(format!("{key}-new-chat"))
        .h(if phone { 44.0 } else { 24.0 })
        .px(8.0)
        .on_press(on_open);
    row()
        .key(key)
        .role("status")
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(6.0)
        .items_center()
        .radius(6.0)
        .border(1.0, c.connection.alpha(0.3))
        .fill(c.connection.alpha(0.1))
        .child(text(words).font(sans(font, 400.0, line)).color(c.foreground).wrap().min_w(0.0).grow(1.0))
        .child(open)
}

/// `AgentUpdateCta`: the launcher's one pill for an agent update, Update → Updating… →
/// Restart; `a11y` is its accessible name. A busy pill shows a spinner and takes no press.
#[allow(clippy::too_many_arguments)]
pub fn update_cta<S: 'static>(t: &'static Tokens, key: String, label: &str, a11y: &str, busy: bool, phone: bool, on_press: impl Fn(&mut S) + 'static) -> El {
    let c = &t.colors;
    let (font, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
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
    pill.child(text(label).font(sans(font, 500.0, line)).color(c.connection).single_line())
}

/// The transcript's "Reconnecting…" or "Host offline" pill.
pub fn transport_pill(t: &Tokens, key: String, host_offline: bool, phone: bool) -> El {
    let c = &t.colors;
    let (font, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let state = if host_offline { Lamp::HostOffline } else { Lamp::Reconnecting };
    row()
        .key(key)
        .role("status")
        .gap(6.0)
        .px(8.0)
        .py(4.0)
        .items_center()
        .radius(9999.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.background.alpha(0.8))
        .child(lamp(t, state, 8.0, true))
        .child(text(if host_offline { "Host offline" } else { "Reconnecting…" }).font(sans(font, 400.0, line)).color(c.muted_foreground))
}
