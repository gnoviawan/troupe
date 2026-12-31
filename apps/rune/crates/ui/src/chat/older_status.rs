//! The scroll-up page states, pinned to the top of the transcript.
//! A spinner, and a failed read with Try again. Unlike React's
//! `OlderHistoryBanner`, nothing marks the start of the chat: that line
//! covered the first message.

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
}

pub fn older_banner_kind(acp: &acp::State, session_id: &str) -> Option<OlderBanner> {
    if acp.loading_older(session_id) {
        return Some(OlderBanner::Loading);
    }
    if acp.older_failed(session_id) {
        return Some(OlderBanner::Error);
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
            OlderBanner::Error => "Earlier messages did not load.",
        })
        .h(28.0)
        .pin(Some(0.0), Some(28.0), Some(0.0), None)
        .center()
        .child(line)
}

fn label(t: &Tokens, value: &str) -> El {
    text(value)
        .font(TEXT_XS)
        .color(t.colors.muted_foreground)
}
