//! The words of a person's message as they were typed. What was written on a phone is never drawn as
//! Markdown: there a comment, the target of a link or the title of a page stands for words that a
//! teammate reads and a person does not see.

use model::crew::CrewMemberView;
use model::crew_mentions;
use model::crew_via::{Part, parts};
use rune::{El, col, el, row, text};

use super::group_transcript::portrait;
use super::talk::Look;
use crate::State;

/// Between two parts, and the line at the side of a quote with its room, as in the Markdown of an
/// answer.
const GAP: f32 = 12.0;
const SIDE: f32 = 4.0;
const INSIDE: f32 = 16.0;

/// `words` with every sign in them. A name of one of `named` is a pill.
pub(super) fn plain(s: &State, look: Look, words: &str, named: &[&CrewMemberView]) -> El {
    let (shown, names) = crew_mentions::shown(words, named);
    let style = ui::mention_pill(look.t);
    let bold: Vec<rune::Span> = names.iter().map(|(at, _)| rune::Span::new(at.start, at.end).weight(600.0)).collect();
    let mut body = text(shown).font(look.prose()).color(look.t.colors.foreground).wrap_anywhere().spans(bold);
    for (at, member) in names {
        body = match portrait(s, member) {
            Some(face) => body.pill_with_image(at, style, face),
            None => body.pill(at, style),
        };
    }
    body
}

/// [`plain`] for a message from a phone. Somebody else's words in it read as a quote.
pub(super) fn elsewhere(s: &State, look: Look, words: &str, named: &[&CrewMemberView]) -> El {
    let parts = parts(words);
    if let [Part::Typed(words)] = parts.as_slice() {
        return plain(s, look, words, named);
    }
    let c = &look.t.colors;
    let quote = |words: &str| {
        let words = plain(s, look, words, named).color(c.muted_foreground).shrink().min_w(0.0);
        row().items_stretch().gap(INSIDE).child(el().w(SIDE).shrink_by(0.0).fill(c.border)).child(words)
    };
    let drawn = parts.iter().map(|part| match part {
        Part::Typed(words) => plain(s, look, words, named),
        Part::Quoted(words) => quote(words),
    });
    col().w_full().min_w(0.0).gap(GAP).children(drawn)
}
