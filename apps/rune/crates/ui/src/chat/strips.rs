//! The chat's agent-control strips over the composer: "The agent is using the browser."
//! (`BrowserAgentIndicator` in `browser/BrowserAgentStop.tsx`) and "The agent is using Computer
//! Use on this machine." (`ComuAgentIndicator` in `comu/ComuConsentCardHost.tsx`), each with
//! Stop, which keeps the agent refused until the user's next message.

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::composer::glyphs::STOP;
use crate::paint::shadows;
use crate::type_::{TEXT_TOUCH, TEXT_XS};
use crate::{Button, ButtonSize, ButtonVariant};

/// Which control the strip is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strip {
    Browser,
    Comu,
}

impl Strip {
    /// `BROWSER_STOP_LABEL` / `COMU_STOP_LABEL`.
    #[must_use]
    pub fn stop_label(self) -> &'static str {
        match self {
            Strip::Browser => "Stop agent browsing",
            Strip::Comu => "Stop Computer Use",
        }
    }

    /// The strip's line: working, or stopped until the next message.
    #[must_use]
    pub fn message(self, stopped: bool) -> &'static str {
        match (self, stopped) {
            (Strip::Browser, false) => "The agent is using the browser.",
            (Strip::Browser, true) => "Browsing stopped until your next message.",
            (Strip::Comu, false) => "The agent is using Computer Use on this machine.",
            (Strip::Comu, true) => "Computer Use stopped until your next message.",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Strip::Browser => "browser-agent-indicator",
            Strip::Comu => "comu-agent-indicator",
        }
    }
}

/// The strip for `session_id`: the icon in the primary colour, the line, and Stop unless already
/// stopped. `pending` disables Stop while its call is in flight; `stop` sends it.
pub fn strip<S: 'static>(t: &'static Tokens, kind: Strip, session_id: &str, stopped: bool, pending: bool, phone: bool, stop: fn(&mut S, String)) -> El {
    let c = &t.colors;
    let glyph = match kind {
        Strip::Browser => &i::GLOBE,
        Strip::Comu => &i::MONITOR,
    };
    let id = session_id.to_owned();
    let stop = (!stopped).then(|| {
        Button::new("Stop")
            .icon(&STOP)
            .glyph(10.0)
            .variant(ButtonVariant::Ghost)
            .fill(c.destructive.alpha(0.1))
            .ink(c.destructive)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(pending)
            .build(t)
            .key(format!("{}-stop-{session_id}", kind.key()))
            .label(kind.stop_label())
            .on_press(move |s: &mut S| stop(s, id.clone()))
    });
    strip_bar(t, phone)
        .key(format!("{}-{session_id}", kind.key()))
        .label(kind.message(stopped))
        .child(icon(glyph, 14.0).color(c.primary).a11y_hidden())
        .child(strip_text(kind.message(stopped), phone).color(c.foreground))
        .children(stop)
}

/// A strip over the composer: a status on a popover card as wide as the composer.
pub(super) fn strip_bar(t: &Tokens, phone: bool) -> El {
    shadows(
        row()
            .role("status")
            .w_full()
            .min_h(if phone { 44.0 } else { 34.0 })
            .pl(12.0)
            .pr(if phone { 0.0 } else { 4.0 })
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .fill(t.colors.popover),
        &t.shadows.shadow_control,
    )
}

/// A strip's one line of text.
pub(super) fn strip_text(words: &str, phone: bool) -> El {
    text(words.to_owned()).font(if phone { TEXT_TOUCH } else { TEXT_XS }).single_line().truncate().grow(1.0).min_w(0.0)
}
