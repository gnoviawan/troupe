//! "from Telegram", with the actions under a person's message.

use rune::{El, row, text};
use theme::Tokens;

use crate::type_::{TEXT_XS, sans};

/// "from Telegram".
pub fn words(t: &Tokens, phone: bool, via: &'static str) -> El {
    let font = if phone { sans(13.0, 400.0, 20.0) } else { TEXT_XS };
    text(via).key("via").font(font).color(t.colors.muted_foreground).single_line().shrink_by(0.0)
}

/// `bar` with where the message was written. A desktop's icons are quiet until the pointer is
/// there, so the words stand at the end, under the bubble's own. A phone's are always there and
/// keep the end.
pub(super) fn beside(t: &'static Tokens, phone: bool, bar: El, via: &'static str) -> El {
    let words = words(t, phone, via);
    let line = row().items_center();
    if phone { line.child(words).child(bar) } else { line.gap(12.0).child(bar).child(words.mr(16.0)) }
}
