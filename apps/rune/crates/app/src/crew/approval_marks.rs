//! What is new in a draft since the person last had this message before them: a line over the text,
//! and in it the new words with a soft ground and a thin line under them, so that it does not hang on
//! colour. They are for reading and no warning, so what looks wrong stays the louder one.
//!
//! Which words those are the model works out when the list comes (`Approvals::changed`).

use std::ops::Range;

use model::crew_requests::{ApprovalRequest, Changed};
use rune::{Color, El, Span, TextStyle, col};
use theme::Tokens;

use super::super::approval_finding::over_buttons;

/// How far the ground goes past its words. It takes none of the room between them.
const PAST: f32 = 2.0;

/// The ground of the new words. It is so soft that they read better than the others in every theme:
/// they have the full ink, and more ground would take from that.
fn ground(t: &Tokens) -> Color {
    t.colors.foreground.alpha(0.05)
}

/// The lines over the text: how much is new, and quietly that something besides it is.
pub(super) fn lines(t: &Tokens, r: &ApprovalRequest, changed: &Changed, phone: bool) -> El {
    let c = &t.colors;
    let id = &r.request_id;
    let says = over_buttons(changed.says(), phone).color(c.foreground).wrap().key(format!("crew-approval-changed-{id}"));
    let also = r.also_new(changed).map(|also| {
        over_buttons(also.to_owned(), phone).color(c.muted_foreground).wrap().key(format!("crew-approval-also-new-{id}"))
    });
    col().w_full().gap(2.0).child(says).children(also)
}

/// How the new words at `places` look.
fn spans(t: &Tokens, places: &[Range<usize>]) -> Vec<Span> {
    let c = &t.colors;
    let mark = |at: &Range<usize>| Span::new(at.start, at.end).color(c.foreground).bg(ground(t), PAST).underline(c.muted_foreground);
    places.iter().map(mark).collect()
}

/// `words`, which draws `said`, with the new ones marked. A screen reader hears "new" before each
/// place, and a copy has the text alone.
pub(super) fn marked(t: &Tokens, words: El, said: &str, changed: &Changed) -> El {
    let Changed::Words(new) = changed else { return words };
    let words = words.spans(spans(t, &new.marks));
    new.marks.iter().fold(words, |words, at| words.a11y_replace(at.clone(), format!("new: {}", &said[at.clone()])))
}

/// Whether some of the new words can't be read in the first `lines` of `said`, of which the last one
/// fades out. `width` is how wide the text was drawn; before that nobody can tell.
pub(super) fn go_on_below(said: &str, changed: &Changed, font: TextStyle, width: Option<f32>, lines: usize) -> bool {
    let (Changed::Words(new), Some(width)) = (changed, width) else { return false };
    let Some(last) = new.marks.last() else { return false };
    let (_, height) = rune::text::measure(&said[..last.end], &[], font, Some(width));
    height > font.line_height * (lines as f32 - 1.0) + 0.5
}

#[cfg(test)]
#[path = "approval_marks_tests.rs"]
mod tests;
