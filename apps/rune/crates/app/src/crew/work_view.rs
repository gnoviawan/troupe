//! A teammate's work in a group, to read: the whole chat behind their turns there, with the cards
//! it waits on. It opens from a turn, over the group's conversation, and goes back to that turn.
//! There is no message box: the user talks to a teammate in the group or in their own chat, and the
//! host refuses words anywhere else.

use model::crew_groups::CrewGroupView;
use model::crew_places::Seat;
use rune::{col, el, row, text, El};
use theme::icons as i;
use theme::Tokens;
use ui::composer::view::Place;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_transcript::Page as Talk;
use super::page::Page;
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
        log::info!("[crew.places] open {chat} over group {group}");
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
    /// that asked, whose card it is in.
    pub(super) fn shown_turn(&self, group: &str, turn: &str) -> Option<String> {
        let keys = super::group_transcript::shown_keys(self, group, i64::MIN);
        let room = &self.crew_ui.rooms.group(group)?.room;
        std::iter::successors(Some(turn), |id| room.turn(id)?.from_turn_id.as_deref())
            .take(DEEPEST)
            .find(|id| keys.contains(&format!("crew-group-turn-{id}")))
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
    let side = if phone { 44.0 } else { 28.0 };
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
        .px(8.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            Button::icon_only(
                &i::CHEVRON_LEFT,
                format!("Back to {}", group.name),
                ButtonSize::IconXs,
            )
            .variant(ButtonVariant::Ghost)
            .build(t)
            .min_w(side)
            .min_h(side)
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

fn face(s: &State, t: &'static Tokens, seat: &Seat<'_>, side: f32) -> El {
    match seat.member {
        Some(member) => super::member_view::avatar(s, member, side, Motion::Still),
        None => super::today::initials(t, name(seat), side),
    }
}

fn name<'a>(seat: &Seat<'a>) -> &'a str {
    seat.name.unwrap_or(model::crew_activity::PAST)
}

/// The requests of a chat that is only read, when neither the card over it
/// ([`State::crew_dock_request`]) nor the chat itself shows them: one the card has no button for, and
/// one beside a question that stands in the card's place.
pub(crate) fn work_requests(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Vec<El> {
    let docked = s.crew_dock_request(chat).is_some() && !crate::chat_docks::standing_in(s, chat);
    if docked || !s.crew.only_to_read(chat) {
        return Vec::new();
    }
    let here = &s.session.chat.acp.pending_permissions;
    let theirs = s
        .crew_ui
        .approvals
        .pending()
        .filter(|r| r.session_id == chat && !here.contains_key(&r.request_id))
        .take(1);
    theirs
        .map(|r| super::approval_card::turn_card(s, t, r, phone))
        .collect()
}

/// A teammate who waits for something that no turn on the page shows, last in the conversation
/// like a request without its turn. The way to it is the chat.
pub(super) fn stray_chat(p: &Talk, seat: &Seat<'_>) -> El {
    let c = &p.t.colors;
    let name = name(seat);
    let chat = seat.chat.to_owned();
    let open = p
        .small_button(format!("Open {name}'s work"), ButtonVariant::Ghost)
        .build(p.t)
        .key(format!("crew-group-open-stray-{}", seat.chat))
        .on_press(move |s: &mut State| s.open_work(&chat, None));
    row()
        .key(format!("crew-group-stray-chat-{}", seat.chat))
        .role("status")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(face(p.s, p.t, seat, 28.0))
        .child(
            col().grow(1.0).min_w(0.0).child(
                row()
                    .w_full()
                    .min_h(if p.phone { 52.0 } else { 40.0 })
                    .px(12.0)
                    .gap(10.0)
                    .items_center()
                    .radius(10.0)
                    .fill(c.card)
                    .border(1.0, c.border)
                    .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
                    .child(
                        text(format!("{name} needs your answer"))
                            .font(p.body(400.0))
                            .color(c.foreground)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(open),
            ),
        )
}
