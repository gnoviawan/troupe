//! What a person wrote in a messenger: "from Telegram" under it, with the actions, and somebody
//! else's words in it as a quote. It is never drawn as Markdown: there a comment, the target of a
//! link or the title of a page stands for words that a teammate reads and a person does not see.

use model::crew_via::{Part, parts};
use rune::{El, col, el, row, text};
use theme::Tokens;

use crate::base::bubble::{BUBBLE_TEXT, bubble_around};
use crate::type_::{TEXT_XS, sans};

/// Between two parts, and the line at the side of a quote with its room, as in the Markdown of an
/// answer.
const GAP: f32 = 12.0;
const SIDE: f32 = 4.0;
const INSIDE: f32 = 16.0;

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

/// All the words of a message, each run of them drawn by `plain`. Somebody else's in it read as a
/// quote.
pub fn all_words(t: &Tokens, words: &str, plain: impl Fn(&str) -> El) -> El {
    let parts = parts(words);
    if let [Part::Typed(words)] = parts.as_slice() {
        return plain(words);
    }
    let quote = |words: &str| {
        let words = plain(words).color(t.colors.muted_foreground).shrink().min_w(0.0);
        row().items_stretch().gap(INSIDE).child(el().w(SIDE).shrink_by(0.0).fill(t.colors.border)).child(words)
    };
    let drawn = parts.iter().map(|part| match part {
        Part::Typed(words) => plain(words),
        Part::Quoted(words) => quote(words),
    });
    col().w_full().min_w(0.0).gap(GAP).children(drawn)
}

/// The bubble of a message with somebody else's words in it. None for one that has only the
/// person's own.
pub(super) fn quote(t: &Tokens, words: &str) -> Option<El> {
    if !parts(words).iter().any(|part| matches!(part, Part::Quoted(_))) {
        return None;
    }
    let plain = |words: &str| text(words.to_owned()).font(BUBBLE_TEXT).color(t.colors.foreground).wrap_anywhere().selectable(true);
    Some(bubble_around(t, all_words(t, words, plain)).max_w_full().min_w(0.0))
}
