//! A teammate's work in a group, to read: the whole chat behind their turns there, with the cards
//! it waits on. It opens from a turn, over the group's conversation, and goes back to that turn.
//! There is no message box: the user talks to a teammate in the group or in their own chat, and the
//! host refuses words anywhere else.

use model::crew_groups::CrewGroupView;
use model::crew_places::Seat;
use rune::{col, el, row, text, El};
use theme::Tokens;
use ui::composer::view::Place;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::ButtonVariant;

use super::group_parts::back_to;
use super::group_transcript::Page as Talk;
use super::member_view::BACK_AT;
use super::page::Page;
use super::talk::waits;
use crate::State;

/// How far up a chain of hand-offs is looked at. The host ends one long before.
const DEEPEST: usize = 64;

/// The chat open over a group's conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Work {
    group: String,
    chat: String,
    /// The turn it was opened from. Back shows it again.
    turn: Option<String>,
}

impl Work {
    pub(super) fn chat(&self) -> &str {
        &self.chat
    }

    pub(super) fn is_in(&self, group: &str) -> bool {
        self.group == group
    }
}

impl State {
    /// Open the chat a group turn ran in: over its group's conversation, or by itself when that
    /// group is gone.
    pub(super) fn open_work(&mut self, chat: &str, turn: Option<&str>) {
        let Some(group) = self.chat_group(chat).map(|group| group.id.clone()) else {
            self.open_chat_alone(chat);
            return;
        };
        log::info!("[crew.places] open {chat} over group {group}", chat = model::log_ids::redact_session_id(chat));
        if !self.groups_on_screen().contains(&group) {
            self.open_group_here(&group);
        }
        self.close_group_about();
        self.chat_open_asked(chat);
        self.load_freed_chat(chat);
        self.crew_ui.rooms.work = Some(Work {
            group,
            chat: chat.to_owned(),
            turn: turn.map(str::to_owned),
        });
    }

    /// Back to the conversation, at the turn the chat was opened from.
    pub(super) fn close_work(&mut self) {
        let Some(work) = self.crew_ui.rooms.work.take() else {
            return;
        };
        let turn = work.turn.as_deref();
        if let Some(turn) = turn.and_then(|turn| self.shown_turn(&work.group, turn)) {
            self.jump_to_group_turn(&work.group, turn);
        }
    }

    /// The turn that shows `turn` in its group's conversation: itself, or for a hand-off the one
    /// that asked, whose card it is in. Who is at work and in no row is in the line at the end.
    pub(super) fn shown_turn(&self, group: &str, turn: &str) -> Option<String> {
        let held = self.crew_ui.rooms.group(group)?;
        let (room, reading) = (&held.room, super::group_transcript::reading(self, held));
        let asked = || std::iter::successors(Some(turn), |id| room.turn(id)?.from_turn_id.as_deref()).take(DEEPEST);
        asked()
            .find(|id| super::group_transcript::has_row(&reading, id))
            .or_else(|| asked().find(|id| super::group_transcript::row_of(&reading, id).is_some()))
            .map(str::to_owned)
    }

    /// The chat open over this group's conversation.
    pub(super) fn work_in(&self, group: &str) -> Option<&Work> {
        self.crew_ui
            .rooms
            .work
            .as_ref()
            .filter(|work| work.is_in(group))
    }

    /// The chat open over a group's conversation, on screen or in a tab behind another.
    pub(crate) fn work_chat(&self) -> Option<&str> {
        let work = self.crew_ui.rooms.work.as_ref()?;
        self.group_named(&work.group).map(|_| work.chat.as_str())
    }

    /// The same, while the user looks at it.
    pub(super) fn work_on_screen(&self) -> Option<&str> {
        let work = self.crew_ui.rooms.work.as_ref()?;
        let covered = self.in_crew() && super::shell::hiring(self);
        (!covered && self.groups_on_screen().contains(&work.group)).then_some(work.chat.as_str())
    }
}

/// The page over the group's own, in either workspace.
pub(super) fn page(
    s: &State,
    t: &'static Tokens,
    group: &CrewGroupView,
    work: &Work,
    phone: bool,
) -> Page {
    let place = if phone { Place::Phone } else { Place::Chat };
    let tab = super::today::chat_tab(&work.chat);
    Page::new("crew-work")
        .strip()
        .bar(top(s, t, group, work, phone))
        .children(crate::chat_view::tab_body(s, t, &tab, place))
}

/// Back, the face, and "Raka's work in Shop team".
fn top(s: &State, t: &'static Tokens, group: &CrewGroupView, work: &Work, phone: bool) -> El {
    let c = &t.colors;
    let title = s
        .work_title(&work.chat)
        .unwrap_or_else(|| "Chat".to_owned());
    let space = el().grow(1.0).h_full();
    row()
        .key("crew-work-bar")
        .w_full()
        .h(if phone {
            ui::mobile::HEADER
        } else {
            ui::shell::TOP_ROW
        })
        .pl(if phone { BACK_AT } else { 8.0 })
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            back_to(t, group, phone)
                .key("crew-work-back")
                .on_press(|s: &mut State| s.close_work()),
        )
        .children(s.crew.seat(&work.chat).map(|seat| face(s, t, &seat, 24.0)))
        .child(
            text(title)
                .key("crew-work-title")
                .font(if phone {
                    sans(15.0, 500.0, 20.0)
                } else {
                    sans(12.0, 500.0, 16.0)
                })
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .role("heading"),
        )
        .child(if s.in_crew() && !phone {
            space.window_drag()
        } else {
            space
        })
}

pub(super) fn face(s: &State, t: &'static Tokens, seat: &Seat<'_>, side: f32) -> El {
    match seat.member {
        Some(member) => super::member_view::avatar(s, member, side, Motion::Still),
        None => super::today::initials(t, name(seat), side),
    }
}

fn name<'a>(seat: &Seat<'a>) -> &'a str {
    seat.name.unwrap_or(model::crew_activity::PAST)
}

/// A teammate who waits for something that no turn on the page shows, last in the conversation
/// like a request without its turn. The way to it is the chat.
pub(super) fn stray_chat(p: &Talk, seat: &Seat<'_>) -> El {
    let c = &p.t.colors;
    let name = name(seat);
    let chat = seat.chat.to_owned();
    let look = if p.phone { ButtonVariant::Secondary } else { ButtonVariant::Ghost };
    let open = p
        .small_button(format!("Open {name}'s work"), look)
        .build(p.t)
        .key(format!("crew-group-open-stray-{}", seat.chat))
        .on_press(move |s: &mut State| s.open_work(&chat, None));
    let line = row()
        .w_full()
        .min_h(if p.phone { 24.0 } else { 40.0 })
        .gap(10.0)
        .items_center()
        .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
        .child(
            text(format!("{name} needs your answer"))
                .font(p.body(400.0))
                .color(c.foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    // Beside the button a phone has no room for the words.
    let card = if p.phone { col().py(12.0).gap(8.0).child(line).child(open.w_full()) } else { col().child(line.child(open)) };
    let card = card.w_full().px(12.0).radius(10.0).fill(c.card).border(1.0, c.border);
    let key = format!("crew-group-stray-chat-{}", seat.chat);
    let face = face(p.s, p.t, seat, p.look().face());
    if p.look().code {
        return waits(p.look(), face, name.to_owned(), card).key(key).role("status");
    }
    row()
        .key(key)
        .role("status")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(face)
        .child(col().grow(1.0).min_w(0.0).child(card))
}
