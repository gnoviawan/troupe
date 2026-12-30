//! What a person wrote in a messenger: "from Telegram" under it, with the actions, and somebody
//! else's words in it as a quote. It is never drawn as Markdown: there a comment, the target of a
//! link or the title of a page stands for words that a teammate reads and a person does not see.

use model::acp::types::ChatMessage;
use model::crew_via::{Part, Reply, parts};
use rune::{El, Icon, Span, TextStyle, col, el, row, text};
use theme::Tokens;

use super::Ctx;
use crate::base::bubble::{BUBBLE_TEXT, bubble_around};
use crate::type_::{TEXT_XS, sans};

/// Between two parts, and the line at the side of a quote with its room, as in the Markdown of an
/// answer. The line stands on the bubble, where the ink of a border does not show.
const GAP: f32 = 12.0;
const SIDE: f32 = 4.0;
const INSIDE: f32 = 16.0;

/// An arrow back: a reply. The generated catalog has no such glyph.
pub static REPLY: Icon = Icon {
    name: "Reply",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 9H12C15.7712 9 17.6569 9 18.8284 10.1716C20 11.3431 20 13.2288 20 17V20"/><path d="M8.99996 4C8.99996 4 4.00001 7.68245 4 9.00004C3.99999 10.3176 9 14 9 14"/></g>"##,
};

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
    let quote = |words: &str| at_side(t, plain(words));
    let drawn = parts.iter().map(|part| match part {
        Part::Typed(words) => plain(words),
        Part::Quoted(words) => quote(words),
    });
    col().w_full().min_w(0.0).gap(GAP).children(drawn)
}

/// Somebody else's words, beside the line of a quote.
fn at_side(t: &Tokens, words: El) -> El {
    let words = words.color(t.colors.muted_foreground).shrink().min_w(0.0);
    row().items_stretch().gap(INSIDE).child(el().w(SIDE).shrink_by(0.0).fill(t.colors.muted_foreground.alpha(0.5))).child(words)
}

/// How many lines of a message stand over the one that answers it. A press leads to the rest.
const LINES: usize = 3;

/// What a message answers: whose words, and how they begin.
pub fn answered(t: &Tokens, font: TextStyle, reply: &Reply) -> El {
    let name = Span::new(0, reply.name.len()).weight(600.0);
    at_side(t, text(format!("{}: {}", reply.name, reply.words)).font(font).wrap_anywhere().max_lines(LINES).spans(vec![name]))
}

/// A quote over what was typed under it.
pub fn over(quote: El, typed: Option<El>) -> El {
    col().w_full().min_w(0.0).gap(GAP).child(quote).children(typed)
}

/// What the person's message `m` answers, with the id of the message it leads to.
pub(super) fn replied<S>(ctx: &Ctx<S>, s: &S, m: &ChatMessage) -> Option<(El, Option<String>)> {
    let draw = ctx.hooks.replied.as_ref()?;
    draw(s, ctx.t, m, &|id| ctx.rows.iter().any(|row| row.key == id), ctx.phone)
}

/// The bubble of a message that answers another.
pub(super) fn answers(t: &Tokens, quote: El, typed: Option<El>) -> El {
    bubble_around(t, over(quote, typed)).max_w_full().min_w(0.0)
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
