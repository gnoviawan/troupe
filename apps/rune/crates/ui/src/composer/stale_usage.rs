//! The context ring of an agent that reports once per turn, and of a count from before a
//! compaction.

use model::settings::accounts::{UsageTone, usage_tone};
use rune::{El, text};
use theme::Tokens;

use super::controls::UsageView;
use crate::type_::TEXT_XS;

impl UsageView {
    /// A count from before a compaction warns of nothing.
    pub(super) fn tone(&self) -> UsageTone {
        if self.stale { UsageTone::Normal } else { usage_tone(self.percent().round()) }
    }
}

pub(super) fn note(t: &Tokens, key: &str) -> El {
    text("Context was compacted. This count is from before.")
        .key(format!("{key}-context-stale"))
        .role("status")
        .font(TEXT_XS)
        .color(t.colors.muted_foreground)
        .wrap()
}
