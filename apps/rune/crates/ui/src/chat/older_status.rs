//! The scroll-up page states, pinned to the top of the transcript.
//! The same three states as `OlderHistoryBanner`: a spinner, the start of
//! the chat, and a failed read with Try again.

use model::acp::{self, Event};
use rune::{row, text, El};

use crate::type_::TEXT_XS;
use crate::{Button, ButtonSize, ButtonVariant, Spinner};
use theme::Tokens;

/// Which line the transcript pins above the messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OlderBanner {
    Loading,
    Error,
    Start,
}

/// `at_start` is whether the reader scrolled up to the first message, which a chat that fits its
/// viewport never asks of them.
pub fn older_banner_kind(acp: &acp::State, session_id: &str, at_start: bool) -> Option<OlderBanner> {
    if acp.loading_older(session_id) {
        return Some(OlderBanner::Loading);
    }
    if acp.older_failed(session_id) {
        return Some(OlderBanner::Error);
    }
    if at_start && acp.history_complete(session_id) {
        return Some(OlderBanner::Start);
    }
    None
}

/// The pinned line. `None` while the reader has not asked for older messages.
pub fn banner<S: 'static>(
    t: &'static Tokens,
    kind: OlderBanner,
    session_id: &str,
    step: fn(&mut S, Event),
) -> El {
    let session = session_id.to_owned();
    let line = match kind {
        OlderBanner::Loading => row()
            .gap(8.0)
            .center_y()
            .child(
                Spinner::new()
                    .size(12.0)
                    .decorative()
                    .build(t.colors.muted_foreground, false),
            )
            .child(label(t, "Loading earlier messages")),
        OlderBanner::Start => label(t, "Start of this chat"),
        OlderBanner::Error => row()
            .gap(8.0)
            .center_y()
            .child(label(t, "Earlier messages did not load."))
            .child(
                Button::new("Try again")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .build(t)
                    .on_press(move |s: &mut S| {
                        step(
                            s,
                            Event::LoadOlderMessages(session.clone(), super::OLDER_PAGE),
                        );
                    }),
            ),
    };
    row()
        .key(format!("older-banner-{session_id}"))
        .role("status")
        .label(match kind {
            OlderBanner::Loading => "Loading earlier messages",
            OlderBanner::Start => "Start of this chat",
            OlderBanner::Error => "Earlier messages did not load.",
        })
        .h(if kind == OlderBanner::Start { super::LIST_PADDING_Y } else { 28.0 })
        // The start line stands in the room over the first message, so it covers no word of it.
        .pin(Some(0.0), Some(if kind == OlderBanner::Start { 0.0 } else { 28.0 }), Some(0.0), None)
        .center()
        .child(line)
}

fn label(t: &Tokens, value: &str) -> El {
    text(value)
        .font(TEXT_XS)
        .color(t.colors.muted_foreground)
}
