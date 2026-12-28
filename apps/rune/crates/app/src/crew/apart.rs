//! A teammate's work apart from their talk with the person: what others asked of them outside a
//! group, and the ideas they began by themselves. Each has a chat of its own. The teammate's own
//! chat has one quiet line for it, which opens that chat to read, and that chat has the way back.

use model::crew::CrewMemberView;
use model::crew_apart::Did;
use model::crew_groups::CrewGroupView;
use model::crew_places::{Place, Seat};
use model::crew_rooms::{Cause, Turn};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_transcript::Page;
use super::handoffs::own_room;
use super::local_time::{days_from, weekday};
use super::talk::{self, Look};
use crate::State;

/// Whether a chat is for work apart from the talk with the person and from every group.
fn is_apart(seat: &Seat<'_>) -> bool {
    matches!(seat.place, Place::Teammates | Place::Initiative)
}

/// The turn of an idea that a teammate began by themselves.
fn began_alone(chat_turn: &str) -> bool {
    chat_turn.starts_with("idea-") && chat_turn.ends_with("-self")
}

impl State {
    /// This chat of a teammate, when it is one apart.
    pub(super) fn apart(&self, chat: &str) -> Option<Seat<'_>> {
        self.crew.seat(chat).filter(is_apart)
    }

    fn apart_of<'a>(&'a self, member: &'a str) -> impl Iterator<Item = Seat<'a>> {
        self.crew.chats_of(member).filter(is_apart)
    }

    /// The chats apart of everybody whose own chat, or one of these, is on screen.
    fn apart_on_screen(&self) -> Vec<Seat<'_>> {
        if !self.crew.seats().any(|seat| is_apart(&seat)) {
            return Vec::new();
        }
        let shown = self.viewing();
        let own = |member: &CrewMemberView| shown.iter().any(|chat| member.chat_id.as_ref() == Some(chat));
        let on = |seat: &Seat<'_>| shown.contains(seat.chat) || seat.member.is_some_and(own);
        self.crew.seats().filter(is_apart).filter(on).collect()
    }

    /// Whether the page on screen counts what teammates hand to each other in such a chat.
    pub(super) fn counts_apart(&self) -> bool {
        !self.apart_on_screen().is_empty()
    }

    /// Whether it counts the ideas they began.
    pub(super) fn counts_own_ideas(&self) -> bool {
        self.apart_on_screen().iter().any(|seat| seat.place == Place::Initiative)
    }

    /// How many things this chat waits for: its requests, or one when it needs the person for
    /// something else.
    fn chat_waiting(&self, chat: &str) -> usize {
        match self.crew_ui.approvals.pending().filter(|r| r.session_id == chat).count() {
            0 => usize::from(self.chat_needs_you(chat, false)),
            asked => asked,
        }
    }

    /// How many things wait in the chats a teammate has apart from their own.
    pub(super) fn waiting_apart(&self, member: &str) -> usize {
        self.apart_of(member).map(|seat| self.chat_waiting(seat.chat)).sum()
    }

    /// Whether they work in one of them.
    pub(super) fn works_apart(&self, member: &str) -> bool {
        self.apart_of(member).any(|seat| self.busy_in(seat.chat))
    }

    fn busy_in(&self, chat: &str) -> bool {
        self.rail.live.activity.get(chat).is_some_and(|record| record.busy)
    }

    /// The chat apart in which a teammate handed this on. None when that was their own chat or a
    /// group's. The host lists no turn but the ones that were handed on, so for any other turn its
    /// request says where it is.
    pub(super) fn asked_apart(&self, turn: &Turn) -> Option<Seat<'_>> {
        let asker = turn.from_member_id.as_deref()?;
        let room = &self.crew_ui.rooms.group(&own_room(asker))?.room;
        if let Some(from) = turn.from_turn_id.as_deref().and_then(|id| room.turn(id)) {
            return self.apart(from.chat_id.as_deref()?);
        }
        let mut request = room.turns().filter(|other| other.request_id == turn.request_id && other.group_id.is_none());
        request.find_map(|other| {
            if other.cause == Cause::Handoff && other.member_id == asker {
                return self.apart(other.chat_id.as_deref()?);
            }
            let theirs = other.from_member_id.as_deref() == Some(asker);
            if theirs && other.from_chat_turn_id.as_deref().is_some_and(began_alone) {
                let ideas = |seat: &Seat<'_>| seat.place == Place::Initiative && seat.member.is_some_and(|m| m.id == asker);
                return self.crew.seats().find(ideas);
            }
            None
        })
    }

    /// Stop what a teammate does in this chat.
    fn stop_apart(&mut self, chat: &str) {
        log::info!("[crew.places] stop the work in {chat}");
        self.acp_step(model::acp::Event::CancelPrompt(chat.to_owned()));
    }
}

/// The day of `at`, as the end of a sentence.
fn when(at: i64, now: i64) -> String {
    match days_from(at, now) {
        0.. => "today".to_owned(),
        -1 => "yesterday".to_owned(),
        _ => format!("on {}", weekday(at)),
    }
}

/// What a teammate does who works in this chat, after their name.
pub(super) fn works_words(s: &State, chat: &str) -> &'static str {
    match s.apart(chat).map(|seat| seat.place) {
        Some(Place::Teammates) => "is working for teammates",
        Some(Place::Initiative) => "is working on an idea",
        _ => "is working",
    }
}

/// What the line of one chat says. None while there is nothing to say.
fn words(s: &State, member: &CrewMemberView, seat: &Seat<'_>) -> Option<String> {
    let now = crate::ids::now_ms() as i64;
    let turns = s.crew_ui.rooms.group(&own_room(&member.id)).into_iter().flat_map(|room| room.room.turns());
    let ideas = s.crew_ui.initiative.list.ideas().iter();
    let did = Did::in_chat(seat.chat, turns, ideas, |at| days_from(at, now));
    // What waits or goes on is said also when nothing here can be counted.
    let goes_on = || s.chat_waiting(seat.chat) > 0 || s.busy_in(seat.chat);
    did.map(|did| did.words(&member.name, &when(did.at, now))).or_else(|| s.work_title(seat.chat).filter(|_| goes_on()))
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

/// One chat in one line, which opens it.
fn line(s: &State, look: Look, member: &CrewMemberView, seat: &Seat<'_>) -> Option<El> {
    let c = &look.t.colors;
    let words = words(s, member, seat)?;
    let (waits, busy) = (s.chat_waiting(seat.chat) > 0, s.busy_in(seat.chat));
    let state = if waits {
        ", needs you"
    } else if busy {
        ", working"
    } else {
        ""
    };
    let glyph = if seat.place == Place::Initiative { &i::LIGHTBULB } else { &i::ARROW_DOWN_LEFT };
    let chat = seat.chat.to_owned();
    let out = row()
        .key(format!("crew-apart-{}", seat.chat))
        .role("button")
        .label(format!("{words}{state}. Open to read"))
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .press(c.row_hover)
        .w_full()
        .min_h(if look.phone { 44.0 } else { 36.0 })
        .shrink_by(0.0)
        .px(16.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words).font(look.small(400.0)).color(c.muted_foreground).wrap().max_lines(2).grow(1.0).min_w(0.0))
        .children(waits.then(|| needs_you(look)))
        .children((busy && !waits).then(|| talk::spinner(look)))
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(move |s: &mut State| {
            s.open_chat_in_place(&chat);
        });
    Some(out)
}

fn lines(s: &State, look: Look, member: &CrewMemberView) -> Vec<El> {
    s.apart_of(&member.id).filter_map(|seat| line(s, look, member, &seat)).collect()
}

/// Under the bar of a teammate's own chat, in Crew.
pub(super) fn strips(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Vec<El> {
    let lines = lines(s, Look { t, phone }, member).into_iter();
    lines.map(|line| line.border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)).collect()
}

/// Under the card of a teammate's own chat, in Code.
pub(super) fn under_card(s: &State, t: &'static Tokens, member: &CrewMemberView, phone: bool) -> Option<El> {
    let lines = lines(s, Look { t, phone }, member);
    (!lines.is_empty()).then(|| {
        let lines = lines.into_iter().map(|line| line.radius(8.0));
        col().key("code-crew-apart").w_full().max_w(ui::chat::COLUMN_MAX_W).pt(4.0).children(lines)
    })
}

/// What stands under such a chat where another has its message box: who works, with Stop, and the
/// way to the chat where the person can write. A chat for a group has the group's page for that.
pub(crate) fn dock(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Vec<El> {
    let Some(seat) = s.apart(chat) else { return Vec::new() };
    let Some(member) = seat.member else { return Vec::new() };
    let look = Look { t, phone };
    let button = |label: String, variant: ButtonVariant| {
        Button::new(label).variant(variant).size(if phone { ButtonSize::Touch } else { ButtonSize::Xs }).build(t).shrink_by(0.0)
    };
    // Only what this device can see at work can be stopped from here.
    let runs = s.chat_busy(chat);
    let words = if runs { format!("{} is working", member.name) } else { "You can only read this.".to_owned() };
    let (here, id) = (chat.to_owned(), member.id.clone());
    let stop = (runs && s.groups_locked().is_none()).then(|| {
        button("Stop".to_owned(), ButtonVariant::Secondary).key(format!("crew-apart-stop-{chat}")).on_press(move |s: &mut State| s.stop_apart(&here))
    });
    let open = button(format!("Open {}'s chat", member.name), ButtonVariant::Ghost)
        .key(format!("crew-apart-back-{chat}"))
        .on_press(move |s: &mut State| s.open_member_here(&id));
    let foot = row()
        .key("crew-apart-foot")
        .w_full()
        .min_h(if phone { 44.0 } else { 32.0 })
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .children(runs.then(|| talk::spinner(look)))
        .child(text(words).font(look.small(400.0)).color(t.colors.muted_foreground).wrap().grow(1.0).min_w(0.0).role("status"))
        .children(stop)
        .child(open);
    limit(s, t, chat, member, phone).into_iter().chain([foot]).collect()
}

/// They asked each other as often as they may, and this chat is where the person hears of it.
fn limit(s: &State, t: &'static Tokens, chat: &str, member: &CrewMemberView, phone: bool) -> Option<El> {
    let room = s.crew_ui.rooms.group(&own_room(&member.id))?;
    let ends = |turn: &&Turn| turn.cause == Cause::Cap && turn.can_continue && turn.chat_id.as_deref() == Some(chat);
    let turn = room.room.turns().filter(ends).max_by_key(|turn| turn.created_at)?;
    let held = CrewGroupView::new(own_room(&member.id), member.name.clone(), Vec::new());
    Some(super::group_turn::limit(&Page::own(s, t, &held, room, phone), turn))
}

#[cfg(test)]
#[path = "apart_tests.rs"]
mod tests;
