//! The words of a person's message as they were typed. What was written on a phone is never drawn as
//! Markdown: there a comment, the target of a link or the title of a page stands for words that a
//! teammate reads and a person does not see.

use model::crew::CrewMemberView;
use model::crew_mentions;
use rune::{El, text};

use super::group_transcript::portrait;
use super::talk::Look;
use crate::State;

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
    ui::chat::via::all_words(look.t, words, |words| plain(s, look, words, named))
}
