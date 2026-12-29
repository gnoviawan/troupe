//! What a person wrote in a messenger: "from Telegram" under it, with the actions, and somebody
//! else's words in it as a quote.

use std::rc::Rc;

use rune::{El, row, text};
use theme::Tokens;

use super::Ctx;
use crate::base::bubble::bubble_around;
use crate::markdown::{self, Mentions};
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

/// The bubble of a message with somebody else's words in it, which read as a quote. None for one
/// that has only the person's own.
pub(super) fn quote<S: 'static>(ctx: &Ctx<S>, id: &str, words: &str) -> Option<El> {
    if !model::crew_via::quotes(words) {
        return None;
    }
    let mut hooks = ctx.hooks.for_message(id);
    // With names or without, a long word breaks here and stays in the bubble.
    hooks.mentions.get_or_insert_with(|| Mentions { pill: Rc::new(|_: &str| None), key: 0 });
    let quoted = markdown::prose(ctx.t, &format!("md-{id}"), &model::crew_via::as_written(words), false, &hooks);
    Some(bubble_around(ctx.t, quoted).max_w_full().min_w(0.0))
}
