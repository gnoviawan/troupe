//! The chat's agent-control strips over the composer: "The agent is using the browser."
//! (`BrowserAgentIndicator` in `browser/BrowserAgentStop.tsx`) and "The agent is using Computer
//! Use on this machine." (`ComuAgentIndicator` in `comu/ComuConsentCardHost.tsx`), each with
//! Stop, which keeps the agent refused until the user's next message.

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;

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

/// The strip for `session_id`: `rounded-xl border bg-card px-3 py-1.5 text-xs`, the icon in
/// the primary colour, and Stop (`size="xs" variant="destructive"`) unless already stopped.
/// `pending` disables Stop while its call is in flight; `stop` sends it.
pub fn strip<S: 'static>(t: &'static Tokens, kind: Strip, session_id: &str, stopped: bool, pending: bool, phone: bool, stop: fn(&mut S, String)) -> El {
    let c = &t.colors;
    let glyph = match kind {
        Strip::Browser => &i::GLOBE,
        Strip::Comu => &i::MONITOR,
    };
    let mut bar = row()
        .key(format!("{}-{session_id}", kind.key()))
        .role("status")
        .label(kind.message(stopped))
        .w_full()
        .gap(8.0)
        .items_center()
        .px(12.0)
        .py(6.0)
        .radius(12.0)
        .border(1.0, c.border)
        .fill(c.card)
        .child(icon(glyph, 13.0).color(c.primary))
        .child(text(kind.message(stopped)).font(if phone { TEXT_TOUCH } else { TEXT_XS }).color(c.muted_foreground).single_line().truncate().grow(1.0).min_w(0.0));
    if !stopped {
        let id = session_id.to_owned();
        bar = bar.child(
            Button::new("Stop")
                .icon(&i::SQUARE)
                .variant(ButtonVariant::Destructive)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                .disabled(pending)
                .build(t)
                .key(format!("{}-stop-{session_id}", kind.key()))
                .label(kind.stop_label())
                .on_press(move |s: &mut S| stop(s, id.clone())),
        );
    }
    bar
}
