//! The row at the top of a teammate's own chat for the work that has chats of its own: "Nina asked
//! for 2 things today" and "1 idea of Bima's", beside each other. Each is a button that opens its
//! chat. They never change places, since one could come to stand under a finger that aims at the
//! other. When one begins to wait for the person the row goes to it.
//!
//! The row is there from the first frame on once the teammate has such a chat, and it never changes
//! its height: it stands outside the talk's scroller, so the talk would jump. When it comes while
//! the talk is read, the talk stays where it is. What does not fit beside each other is a swipe
//! away. Before the counts are read, and a week after the last of it, a
//! chat goes by its title.
//!
//! After the chats stands a job that a teammate goes on with, while its card is scrolled away, and
//! leads back to it (`works_group`). A group's page has the row for its jobs alone.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use model::crew_apart::Did;
use model::crew_groups::CrewGroupView;
use model::crew_places::{Place, Seat};
use model::crew_rooms;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::handoffs::own_room;
use super::local_time::{days_from, weekday};
use super::talk::{self, Look};
use super::works_group;
use crate::{Route, State};

const ROW: &str = "crew-other-work";
/// The space between two buttons, and before the first.
const GAP: f32 = 8.0;
/// The space over the row in Code, where it stands under the teammate's card.
const OVER: f32 = 4.0;

fn height(phone: bool) -> f32 {
    if phone { 44.0 } else { 36.0 }
}

/// Whether a chat has its place in the row. One that takes no new work has it only while something
/// in it waits for the person or goes on.
fn listed(s: &State, seat: &Seat<'_>) -> bool {
    !seat.ended || s.chat_waiting(seat.chat) > 0 || s.busy_in(seat.chat)
}

/// The chats in the row: the work for teammates, then the ideas.
fn chats<'a>(s: &'a State, member: &'a CrewMemberView) -> Vec<Seat<'a>> {
    let mut chats: Vec<Seat<'a>> = s.apart_of(&member.id).filter(|seat| listed(s, seat)).collect();
    chats.sort_by_key(|seat| seat.place == Place::Initiative);
    chats
}

fn button_key(chat: &str) -> String {
    format!("crew-apart-{chat}")
}

impl State {
    /// A talk that is read further up stays where it is when the row comes over it, or goes: it
    /// begins that much lower or higher, and scrolls by as much. One at its end is held there.
    pub(crate) fn crew_apart_tick(&mut self, tx: &mut rune::Tx) -> bool {
        let changed = self.crew_works_away(tx);
        let viewing = self.viewing();
        let own = self.crew.members.iter().filter_map(|m| Some((m.chat_id.as_ref().filter(|chat| viewing.contains(*chat))?, m)));
        let jobs = |talk: &str| works_group::away(self, talk).next().is_some();
        let own = own.map(|(chat, m)| (chat.clone(), !chats(self, m).is_empty() || jobs(chat)));
        let groups = self.groups_on_screen().into_iter().map(|id| crew_rooms::scope(&id));
        let rows: BTreeMap<String, bool> = own.chain(groups.map(|talk| (talk.clone(), jobs(&talk)))).collect();
        let before = std::mem::replace(&mut self.crew_ui.apart_rows, rows);
        let height = height(self.session.chat.motion.phone());
        for (chat, has) in &self.crew_ui.apart_rows {
            let row = height + if self.in_crew() || crew_rooms::scope_group(chat).is_some() { 0.0 } else { OVER };
            let changed = before.get(chat).is_some_and(|had| had != has);
            if changed && self.session.chat.reader.is_away(chat) {
                let by = f64::from(if *has { row } else { -row });
                tx.instant();
                tx.scroll_by_f64(ui::chat::scroll_key(chat), None, Some(by));
            }
        }
        changed
    }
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

/// "Needs you", with a dot, as wide as its words. The row goes to the button `first` as this comes.
pub(super) fn needs_you(look: Look, first: Option<String>) -> El {
    let c = &look.t.colors;
    let out = row()
        .key("needs")
        .h(if look.phone { 24.0 } else { 18.0 })
        .px(6.0)
        .gap(4.0)
        .shrink_by(0.0)
        .items_center()
        .radius(6.0)
        .fill(c.warning.alpha(0.10))
        .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
        .child(text("Needs you").font(look.small(500.0)).color(c.warning).single_line());
    let Some(button) = first else { return out };
    out.on_mount(move |_: &mut State, tx: &mut rune::Tx| {
        tx.instant();
        tx.scroll_into_view_in(ROW, button.clone());
    })
}

/// One chat. That it waits stands before its words, where a narrow window never cuts it off.
/// `first` of those that wait has the row go to it.
fn button(s: &State, look: Look, member: &CrewMemberView, seat: &Seat<'_>, first: bool) -> El {
    let c = &look.t.colors;
    let words = words(s, member, seat);
    let (state, lead) = if s.chat_waiting(seat.chat) > 0 {
        (", needs you", needs_you(look, first.then(|| button_key(seat.chat))))
    } else if s.busy_in(seat.chat) {
        (", working", talk::spinner(look))
    } else {
        let glyph = if seat.place == Place::Initiative { &i::LIGHTBULB } else { &i::ARROW_DOWN_LEFT };
        ("", icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
    };
    let chat = seat.chat.to_owned();
    let label = format!("{words}{state}. Open to read");
    let words = text(words).font(look.small(400.0)).color(c.secondary_foreground).single_line();
    pill(look, button_key(seat.chat), label, lead, words).on_press(move |s: &mut State| {
        s.open_chat_in_place(&chat);
    })
}

/// A button of the row. The drawing is lower than what a finger can hit.
pub(super) fn pill(look: Look, key: String, label: String, lead: El, words: El) -> El {
    let c = &look.t.colors;
    let face = row()
        .h(if look.phone { 32.0 } else { 24.0 })
        .px(GAP)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(c.muted)
        .child(lead)
        .child(words);
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.row_hover)
        .h_full()
        .shrink_by(0.0)
        .items_center()
        .child(face)
}

/// None for a teammate without such a chat, and while the talk shows the card of each job.
fn view(s: &State, look: Look, member: &CrewMemberView, edge: f32) -> Option<El> {
    let chats = chats(s, member);
    let first = chats.iter().find(|seat| s.chat_waiting(seat.chat) > 0).map(|seat| seat.chat);
    let buttons = chats.iter().map(|seat| button(s, look, member, seat, first == Some(seat.chat)));
    // The jobs stand last: one that comes or goes moves no other button.
    let jobs = member.chat_id.as_deref().map(|chat| works_group::buttons(s, look, chat, first.is_some())).unwrap_or_default();
    strip(look, format!("Other work of {}", member.name), buttons.chain(jobs).collect(), edge)
}

fn strip(look: Look, label: String, buttons: Vec<El>, edge: f32) -> Option<El> {
    (!buttons.is_empty()).then(|| {
        row()
            .key(ROW)
            .role("group")
            .label(label)
            .w_full()
            .h(height(look.phone))
            .shrink_by(0.0)
            .px(edge)
            .gap(GAP)
            .items_center()
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(16.0)
            .children(buttons)
    })
}

/// Under the bar of a teammate's own chat, in Crew.
pub(super) fn under_bar(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Option<El> {
    view(s, Look { t, phone }, member, bar_edge(phone)).map(|row| over_talk(t, row))
}

/// Under the bar of a group's page, in Crew and in Code.
pub(super) fn over_group(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> Option<El> {
    // A teammate's chat says so itself. The talk under the row scrolls by the height this gives it.
    s.session.chat.motion.observe_phone(phone);
    let look = Look { t, phone };
    let jobs = works_group::buttons(s, look, &crew_rooms::scope(&group.id), false);
    strip(look, format!("Work in {}", group.name), jobs, bar_edge(phone)).map(|row| over_talk(t, row))
}

fn bar_edge(phone: bool) -> f32 {
    if phone { GAP } else { 16.0 }
}

fn over_talk(t: &'static Tokens, row: El) -> El {
    col().key("crew-other-work-strip").w_full().shrink_by(0.0).border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border).child(row)
}

/// Under the card of a teammate's own chat, in Code.
pub(super) fn under_card(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Option<El> {
    let row = view(s, Look { t, phone }, member, 0.0)?;
    Some(col().key("code-crew-apart").w_full().max_w(ui::chat::COLUMN_MAX_W).pt(OVER).child(row))
}

