//! The row at the top of a teammate's own chat for the work that has chats of its own: "Nina asked
//! for 2 things today" and "1 idea of Bima's", beside each other. Each is a button that opens its
//! chat, and the one that waits for the person comes first.
//!
//! The row is there from the first frame on once the teammate has such a chat, and it never changes
//! its height: it stands outside the talk's scroller, so the talk would jump. What does not fit
//! beside each other is a swipe away. Before the counts are read, and a week after the last of it, a
//! chat goes by its title.

use model::crew::CrewMemberView;
use model::crew_apart::Did;
use model::crew_places::{Place, Seat};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::handoffs::own_room;
use super::local_time::{days_from, weekday};
use super::talk::{self, Look};
use crate::{Route, State};

/// The space between two buttons, and before the first.
const GAP: f32 = 8.0;

/// Whether a chat has its place in the row. One that takes no new work has it only while something
/// in it waits for the person or goes on.
fn listed(s: &State, seat: &Seat<'_>) -> bool {
    !seat.ended || s.chat_waiting(seat.chat) > 0 || s.busy_in(seat.chat)
}

/// The chats in the row, the one that waits for the person first.
fn chats<'a>(s: &'a State, member: &'a CrewMemberView) -> Vec<Seat<'a>> {
    let mut chats: Vec<Seat<'a>> = s.apart_of(&member.id).filter(|seat| listed(s, seat)).collect();
    chats.sort_by_key(|seat| (s.chat_waiting(seat.chat) == 0, seat.place == Place::Initiative));
    chats
}

/// Whether the row over the talk speaks of this work, so that the talk does not have to.
pub(super) fn says(s: &State, member: &CrewMemberView, place: Place<'_>) -> bool {
    s.route == Route::Workspace && chats(s, member).iter().any(|seat| seat.place == place)
}

/// The day of `at`, as the end of a sentence. None for today.
pub(super) fn when(at: i64, now: i64) -> Option<String> {
    match days_from(at, now) {
        0.. => None,
        -1 => Some("yesterday".to_owned()),
        _ => Some(format!("on {}", weekday(at))),
    }
}

/// What the button of one chat says.
fn words(s: &State, member: &CrewMemberView, seat: &Seat<'_>) -> String {
    let now = crate::ids::now_ms() as i64;
    let turns = s.crew_ui.rooms.group(&own_room(&member.id)).into_iter().flat_map(|room| room.room.turns());
    let ideas = s.crew_ui.initiative.list.ideas().iter();
    let did = Did::in_chat(seat.chat, turns, ideas, |at| days_from(at, now));
    let counted = did.map(|did| did.words(&member.name, when(did.at, now).as_deref()));
    counted.or_else(|| s.work_title(seat.chat)).unwrap_or_default()
}

/// "Needs you", with a dot, as wide as its words.
fn needs_you(look: Look) -> El {
    let c = &look.t.colors;
    row()
        .key("needs")
        .h(if look.phone { 24.0 } else { 18.0 })
        .px(6.0)
        .gap(4.0)
        .shrink_by(0.0)
        .items_center()
        .radius(6.0)
        .fill(c.warning.alpha(0.10))
        .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
        .child(text("Needs you").font(look.small(500.0)).color(c.warning).single_line())
}

/// One chat. That it waits stands before its words, where a narrow window never cuts it off.
fn button(s: &State, look: Look, member: &CrewMemberView, seat: &Seat<'_>) -> El {
    let c = &look.t.colors;
    let words = words(s, member, seat);
    let (state, lead) = if s.chat_waiting(seat.chat) > 0 {
        (", needs you", needs_you(look))
    } else if s.busy_in(seat.chat) {
        (", working", talk::spinner(look))
    } else {
        let glyph = if seat.place == Place::Initiative { &i::LIGHTBULB } else { &i::ARROW_DOWN_LEFT };
        ("", icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
    };
    let chat = seat.chat.to_owned();
    // The drawing is lower than what a finger can hit.
    let face = row()
        .h(if look.phone { 32.0 } else { 24.0 })
        .px(GAP)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(c.muted)
        .child(lead)
        .child(text(words.clone()).font(look.small(400.0)).color(c.secondary_foreground).single_line());
    row()
        .key(format!("crew-apart-{}", seat.chat))
        .role("button")
        .label(format!("{words}{state}. Open to read"))
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.row_hover)
        .h_full()
        .shrink_by(0.0)
        .items_center()
        .child(face)
        .on_press(move |s: &mut State| {
            s.open_chat_in_place(&chat);
        })
}

/// None for a teammate without such a chat.
fn view(s: &State, look: Look, member: &CrewMemberView, edge: f32) -> Option<El> {
    let chats = chats(s, member);
    (!chats.is_empty()).then(|| {
        row()
            .key("crew-other-work")
            .role("group")
            .label(format!("Other work of {}", member.name))
            .w_full()
            .h(if look.phone { 44.0 } else { 36.0 })
            .shrink_by(0.0)
            .px(edge)
            .gap(GAP)
            .items_center()
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(16.0)
            .children(chats.iter().map(|seat| button(s, look, member, seat)))
    })
}

/// Under the bar of a teammate's own chat, in Crew.
pub(super) fn under_bar(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Option<El> {
    let row = view(s, Look { t, phone }, member, if phone { GAP } else { 16.0 })?;
    Some(col().key("crew-other-work-strip").w_full().shrink_by(0.0).border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border).child(row))
}

/// Under the card of a teammate's own chat, in Code.
pub(super) fn under_card(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Option<El> {
    let row = view(s, Look { t, phone }, member, 0.0)?;
    Some(col().key("code-crew-apart").w_full().max_w(ui::chat::COLUMN_MAX_W).pt(4.0).child(row))
}

