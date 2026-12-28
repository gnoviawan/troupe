//! Why a turn has not started, in one line. When its teammate is busy in another group, a press on
//! the line opens that group.

use model::crew_room_words::WaitingWords;
use model::crew_rooms::Turn;
use rune::{El, Span, row, text};

use super::group_transcript::Page;
use crate::State;

pub(super) fn line(p: &Page, turn: &Turn) -> El {
    let c = &p.t.colors;
    let WaitingWords { words, way } = p.s.waiting_words(turn);
    let label = text(words.clone()).font(p.body(400.0)).color(c.muted_foreground).wrap_anywhere().min_w(0.0).shrink();
    let Some((group, name)) = way else { return label.role("status") };
    let way = row()
        .key(format!("crew-group-waits-in-{}", turn.id))
        .min_w(0.0)
        .shrink()
        .min_h(if p.phone { 44.0 } else { 20.0 })
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .role("button")
        .label(format!("{words} Open it"))
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .on_press(move |s: &mut State| s.open_group_here(&group))
        .child(label.spans(vec![Span::new(name.start, name.end).color(c.foreground).underline(c.muted_foreground)]));
    row().min_w(0.0).shrink().role("status").child(way)
}
