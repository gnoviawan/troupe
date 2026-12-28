//! Why a turn has not started, in one line. When its teammate is busy in another group, in the chat
//! with the person or in one that no list has, a press on the line opens that.

use model::crew_room_words::{BusyIn, WaitingWords};
use model::crew_rooms::{Turn, WaitsFor};
use rune::{El, Span, row, text};

use super::group_transcript::Page;
use super::places::Way;
use crate::State;

pub(super) fn line(p: &Page, turn: &Turn) -> El {
    let c = &p.t.colors;
    let WaitingWords { words, way } = p.s.waiting_words(turn);
    let label = text(words.clone()).font(p.body(400.0)).color(c.muted_foreground).wrap_anywhere().min_w(0.0).shrink();
    let Some((way, name)) = way.and_then(|(busy, name)| Some((p.s.way_to_work(turn, busy)?, name))) else {
        return label.role("status");
    };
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
        .on_press(move |s: &mut State| s.go_to_chat(&way))
        .child(label.spans(vec![Span::new(name.start, name.end).color(c.foreground).underline(c.muted_foreground)]));
    row().min_w(0.0).shrink().role("status").child(way)
}

impl State {
    /// The page of the chat in which the member of a waiting turn is busy. None when it is not here.
    fn way_to_work(&self, turn: &Turn, busy: BusyIn) -> Option<Way> {
        match busy {
            BusyIn::Group(id) => Some(Way::Group(id)),
            BusyIn::Own => self.crew.members.iter().any(|m| m.id == turn.member_id).then(|| Way::Member(turn.member_id.clone())),
            BusyIn::Other => {
                let Some(WaitsFor::Place(Some(place))) = &turn.waits_for else { return None };
                let chats = || self.crew.chats_at(&turn.member_id, place);
                let asks = chats().find(|chat| self.chat_needs_you(chat, false));
                // A change of AI leaves an older one behind.
                let is_old = |chat: &&str| self.crew.seat(chat).is_some_and(|seat| seat.ended);
                asks.or_else(|| chats().min_by_key(is_old)).and_then(|chat| self.way_to_chat(chat))
            }
        }
    }
}
