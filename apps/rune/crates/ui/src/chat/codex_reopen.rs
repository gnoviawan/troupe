//! The dock of a Codex chat that only a fork can continue, and the divider where a chat went
//! on in a fresh session.

use rune::{El, el, row, text};
use theme::Tokens;
use theme::icons as i;

use super::Ctx;
use crate::composer::dock::{self, Dock, Tone};
use crate::type_::TEXT_XS;

const FORKING: &str = "Forking…";
pub const FRESH_START: &str = "Continued in a new session";

/// The dock of a chat made on another model provider.
pub struct Mismatch<'a> {
    pub key: String,
    pub reason: &'a str,
    pub busy: bool,
    pub phone: bool,
}

/// Why the chat cannot resume, with Continue in a fork, Try again and New chat.
pub fn mismatch_notice<S: 'static>(
    t: &'static Tokens,
    spec: Mismatch<'_>,
    on_fork: impl Fn(&mut S) + 'static,
    on_retry: impl Fn(&mut S) + 'static,
    on_new_chat: impl Fn(&mut S) + 'static,
) -> El {
    let (phone, key, busy) = (spec.phone, spec.key, spec.busy);
    let reason = spec.reason.trim();
    let stop = if reason.ends_with(['.', '!', '?']) || reason.is_empty() { "" } else { "." };
    let words = format!("{reason}{stop} You can continue in a fork of this chat.").trim().to_owned();
    let ghost = |label: &str, name: &str| dock::ghost(phone, label).disabled(busy).build(t).key(format!("{key}-{name}"));
    let fork = dock::primary(phone, if busy { FORKING } else { "Continue in a fork" }).loading(busy).disabled(busy).build(t).key(format!("{key}-fork"));
    let (retry, new_chat) = (ghost("Try again", "retry"), ghost("New chat", "new-chat"));
    let (fork, retry, new_chat) = if busy { (fork, retry, new_chat) } else { (fork.on_press(on_fork), retry.on_press(on_retry), new_chat.on_press(on_new_chat)) };
    Dock {
        role: "status",
        tone: Tone::Warning,
        icon: &i::GIT_BRANCH,
        title: "This chat uses another model provider.",
        text: Some(&words),
        phone,
        secondary: vec![retry, new_chat],
        hang: dock::size(phone).1,
        primary: Some(fork),
        dismiss: None,
        below: None,
        key,
    }
    .build(t)
}

/// The divider where a chat went on in a fresh session of the same agent.
pub(super) fn fresh_start<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, config: &str) -> El {
    let c = &ctx.t.colors;
    let rule = || el().h(1.0).grow(1.0).fill(c.border).a11y_hidden();
    let chip = row()
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(999.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.muted.alpha(0.4))
        .px(10.0)
        .py(2.0)
        .child((ctx.lenses.agent_glyph)(s, ctx.t, config, Some(config), None, 12.0).a11y_hidden())
        .child(text(FRESH_START).font(TEXT_XS).color(c.muted_foreground).single_line().truncate());
    row().key(format!("{key}-fresh")).label(FRESH_START).w_full().min_h(32.0).my(4.0).gap(12.0).items_center().child(rule()).child(chip).child(rule())
}
