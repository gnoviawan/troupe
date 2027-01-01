//! Those who heard a message and still decide whether to answer: one row at the end of the talk with an
//! emoji beside each face, and one press that stops them all. Who begins to write or to work has a row of their own from then on,
//! and who has nothing to say leaves none.

use std::collections::BTreeSet;

use model::crew_hearing::{reading_words, stopped_words};
use model::crew_rooms::{Item, Room, Turn, TurnState};
use model::crew_signs::{self, Reader};
use rune::{El, col, el, row, text};
use serde_json::{Value, json};
use ui::base::emoji;
use ui::{Button, ButtonSize, ButtonVariant};

use super::super::doing;
use super::super::group_transcript::Page;
use super::super::rooms::{Act, GroupRoom, RoomCall};
use super::super::talk;
use crate::State;

/// The key of the row, and what stands for it in [`talk::steady`]: it is the same row whoever is in it.
pub(in crate::crew) const ROW: &str = "crew-group-deciding";
/// The side of a face, how far the next one stands from it, and the space around one.
const FACE: f32 = 20.0;
const STEP: f32 = 14.0;
const RING: f32 = 1.5;
/// More faces than this say no more than the count beside them.
const FACES: usize = 5;
/// The space between a face and its sign, and between two who read, and the room for "+3".
const BESIDE: f32 = 2.0;
const APART: f32 = 10.0;
const MORE: f32 = 20.0;
/// The side of Stop on a phone, and its height on a desktop.
const STOP_PHONE: f32 = 44.0;
const STOP: f32 = 28.0;
/// How wide Stop is on a desktop, at most.
const STOP_WIDE: f32 = 56.0;
/// The space in it beside its word.
const STOP_SIDE: f32 = 8.0;

/// Whether the member of `turn` did something already that is not words.
pub(in crate::crew) fn has_begun(s: &State, room: &GroupRoom, turn: &Turn) -> bool {
    let in_chat = || turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref()).is_some_and(|(chat, own)| doing::has_begun(s, chat, own));
    turn.may_pass && (!room.steps(&turn.id).is_empty() || in_chat())
}

/// Whether the member of `turn` only reads the message, and is not at work for the person.
pub(in crate::crew) fn only_reads(s: &State, room: &GroupRoom, turn: &Turn) -> bool {
    room.room.decides(turn) && !has_begun(s, room, turn) && !s.turn_shows(turn)
}

/// How many have decided in the groups on screen. It changes in the frame in which the row gives its
/// place to somebody, or goes, and not when the row comes.
pub(in crate::crew) fn shape(s: &State) -> String {
    let count = |id: &String| {
        let room = s.crew_ui.rooms.group(id)?;
        let begun = room.room.turns().filter(|turn| room.room.decides(turn) && !only_reads(s, room, turn)).count();
        Some((room.room.decided() + begun).to_string())
    };
    s.groups_on_screen().iter().filter_map(count).collect::<Vec<_>>().join(" ")
}

/// Which turn has the room for Copy on a phone while nobody answered the last message: the row of those
/// who decide, and nobody once they have, so that no older answer grows. None where somebody did.
pub(in crate::crew) fn last(p: &Page) -> Option<Option<String>> {
    let waits = match p.reading.items.last()? {
        Item::Deciding(turns) => return Some(turns.last().map(|turn| turn.id.clone())),
        Item::Message(message) => p.room.room.only_read(&message.id),
        Item::Stopped(_) => true,
        Item::Turn(_) | Item::Chain { .. } => false,
    };
    waits.then_some(None)
}

/// A face and an emoji for each of them, and Stop. It has the height of an answer with one line, so the
/// first answer takes its place and nothing moves. "Nina, Raka and Bima are reading it" is its name and
/// its hover text, and stands in it where this computer draws no emoji.
pub(in crate::crew) fn view(p: &Page, turns: &[&Turn]) -> El {
    let ids: Vec<String> = turns.iter().map(|turn| turn.id.clone()).collect();
    let is_last = p.last.as_ref().is_some_and(|last| ids.contains(last));
    let stop = (!p.locked).then(|| stop(p, ids));
    if shows_signs(p, turns) {
        let line = readers(p, turns).key("readers").role("status").label(reading_words(turns)).help(reading_words(turns));
        return place(p, line, None, stop, is_last);
    }
    place(p, faces(p, turns), Some(words(p, reading_words(turns))), stop, is_last)
}

/// "Nina and Raka were stopped before the end."
pub(in crate::crew) fn stopped(p: &Page, turns: &[&Turn]) -> El {
    place(p, faces(p, turns), Some(words(p, stopped_words(turns))), None, false)
}

/// Not while all of them wait for another job to end: nobody reads then, and only words say so.
fn shows_signs(p: &Page, turns: &[&Turn]) -> bool {
    turns.iter().any(|turn| turn.state == TurnState::Running) && *p.s.crew_ui.talk.draws_signs.get_or_init(|| emoji::can_draw(&crew_signs::all()))
}

fn words(p: &Page, words: String) -> El {
    let words = text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status");
    if p.phone { words.grow(1.0) } else { words }
}

/// `who` stands at the left, then the `words`, and `end` after them. `is_last` when the answer that takes
/// this place has Copy under it, on a phone.
fn place(p: &Page, who: El, words: Option<El>, end: Option<El>, is_last: bool) -> El {
    let look = p.look();
    let said = row().key("words").w_full().min_w(0.0).gap(8.0).items_center();
    let said = if p.phone && words.is_none() { said.justify_end() } else { said };
    // Under the faces, Stop begins where they do.
    let end = if look.code && !p.phone && words.is_none() { end.map(|end| end.ml(-STOP_SIDE)) } else { end };
    let said = said.children(words).children(end);
    if look.code {
        // The faces stand where the face and the name of the first answer come.
        let high = look.prose().line_height;
        let place = is_last.then(|| el().key("copy-place").h(talk::COPY_PHONE));
        let parts = [said.min_h(high)].into_iter().chain(place).collect();
        let block = talk::under_line(row().min_h(look.face()).items_center().child(who), parts);
        return if is_last { block.pb(look.room()) } else { block };
    }
    let waits = row().w_full().min_h(look.face()).gap(12.0).items_center().child(who).child(said.grow(1.0));
    let waits = col().w_full().min_h(look.first_word()).child(waits);
    col().w_full().pb(if is_last { talk::BETWEEN + talk::COPY_PHONE } else { 0.0 }).child(waits)
}

/// Each face with its sign beside it, and how many more there are where the line has no room for all.
fn readers(p: &Page, turns: &[&Turn]) -> El {
    let fit = fitting(room_for_readers(p), turns.len());
    let more = (fit < turns.len()).then(|| {
        text(format!("+{}", turns.len() - fit)).key("more").font(p.small(400.0)).color(p.t.colors.muted_foreground).single_line().shrink_by(0.0).a11y_hidden()
    });
    let signs = signs(&p.room.room, turns, |id| p.member(id).map_or("", |member| member.job.as_str()));
    let pairs = turns.iter().zip(signs).take(fit).map(|(turn, (nth, signs))| {
        let face = p.face(&turn.member_id, &turn.member_name, FACE);
        let pair = row().key(format!("reader-{}", turn.id)).gap(BESIDE).items_center().shrink_by(0.0).a11y_hidden();
        pair.child(el().size(FACE, FACE).shrink_by(0.0).child(face)).child(emoji::changing(p.t, &signs, nth).key("sign"))
    });
    row().gap(APART).items_center().shrink_by(0.0).children(pairs).children(more)
}

/// At which place each of `turns` was asked, and the signs of their own. All who heard the same message count, so
/// nobody's sign changes when somebody else has decided.
fn signs<'a>(room: &'a Room, turns: &[&Turn], job: impl Fn(&'a str) -> &'a str) -> Vec<(usize, Vec<&'static str>)> {
    let mut requests: Vec<&str> = Vec::new();
    for turn in turns {
        if !requests.contains(&turn.request_id.as_str()) {
            requests.push(&turn.request_id);
        }
    }
    let heard: Vec<&Turn> = requests.into_iter().flat_map(|request| room.heard(request)).collect();
    let message = |turn: &'a Turn| room.message(&turn.request_id).map_or("", |message| message.text.as_str());
    let all: Vec<Reader<'_>> = heard.iter().map(|&turn| Reader { turn: &turn.id, job: job(&turn.member_id), message: message(turn) }).collect();
    let drawn = crew_signs::of(&all);
    let nth = |turn: &Turn| heard.iter().position(|one| one.id == turn.id).unwrap_or_default();
    turns.iter().map(|turn| nth(turn)).map(|nth| (nth, drawn.get(nth).cloned().unwrap_or_default())).collect()
}

/// How wide the readers can be, once the window was laid out.
fn room_for_readers(p: &Page) -> f32 {
    let look = p.look();
    let talk = rune::memo::layout_size(&ui::chat::scroll_key(&p.talk)).map(|[width, _]| width).or_else(super::super::page::window_width);
    // In Code Stop has a line of its own.
    let stop = match p.phone {
        _ if look.code => 0.0,
        true => STOP_PHONE + 12.0,
        false => STOP_WIDE + 12.0,
    };
    talk.map_or(f32::INFINITY, |talk| (talk - 2.0 * look.side()).min(look.column()) - stop)
}

/// How many of `count` stand in a line `wide`, which are all or as many as leave room for the number.
fn fitting(wide: f32, count: usize) -> usize {
    let pairs = |n: usize| n as f32 * (FACE + BESIDE + emoji::BOX + APART) - APART;
    if pairs(count) <= wide {
        return count;
    }
    (1..count).rev().find(|n| pairs(*n) + APART + MORE <= wide).unwrap_or(1)
}

/// The first faces, one over the other. Decorative: the words name them or count them.
fn faces(p: &Page, turns: &[&Turn]) -> El {
    let shown = &turns[..turns.len().min(FACES)];
    let wide = FACE + STEP * shown.len().saturating_sub(1) as f32;
    let mut out = el().size(wide, FACE).shrink_by(0.0).a11y_hidden();
    for (n, turn) in shown.iter().enumerate() {
        let at = STEP * n as f32;
        let plate = FACE + 2.0 * RING;
        let ring = el().absolute(at - RING, -RING).size(plate, plate).radius(plate / 2.0).fill(p.t.colors.background);
        let face = p.face(&turn.member_id, &turn.member_name, FACE);
        out = out.children((n > 0).then(|| ring.key(format!("ring-{}", turn.id))));
        out = out.child(el().key(format!("face-{}", turn.id)).absolute(at, 0.0).size(FACE, FACE).child(face));
    }
    out
}

/// The line is no higher for the button: on a phone it is an icon at the end of it, as Skip is.
fn stop(p: &Page, ids: Vec<String>) -> El {
    let (group, high) = (p.group.id.clone(), if p.look().code { p.look().prose().line_height } else { p.look().face() });
    let (button, side) = if p.phone {
        let button = Button::icon_only(&ui::composer::view::STOP, "Stop them", ButtonSize::IconLg).glyph(12.0);
        (button.variant(ButtonVariant::Ghost).rest_ink(p.t.colors.muted_foreground), STOP_PHONE)
    } else {
        (Button::new("Stop").variant(ButtonVariant::Ghost).size(ButtonSize::Xs), STOP)
    };
    let sent = stops(&p.room.room, &ids);
    let is_busy = !sent.is_empty() && sent.iter().all(|payload| p.s.crew_ui.rooms.busy(Act::Stop.kind(), payload));
    button
        .disabled(is_busy)
        .build(p.t)
        .key("crew-group-deciding-stop")
        .shrink_by(0.0)
        .my(((high - side) / 2.0).min(0.0))
        .on_press(move |s: &mut State| s.stop_deciding(&group, &ids))
}

/// What the host is sent to stop these turns: the whole request where nobody else works on it, so that
/// nobody steps in for them either, else each of them.
fn stops(room: &Room, ids: &[String]) -> Vec<Value> {
    let turns: Vec<&Turn> = ids.iter().filter_map(|id| room.turn(id)).filter(|turn| turn.open()).collect();
    let requests: BTreeSet<&str> = turns.iter().map(|turn| turn.request_id.as_str()).collect();
    let mut out = Vec::new();
    for request in requests {
        let is_whole = room.turns().filter(|turn| turn.open() && turn.request_id == request).all(|turn| ids.contains(&turn.id));
        if is_whole && !request.is_empty() {
            out.push(json!({"requestId": request}));
        } else {
            out.extend(turns.iter().filter(|turn| turn.request_id == request).map(|turn| json!({"turnId": turn.id})));
        }
    }
    out
}

impl State {
    /// Stop those who decide, as the row had them when it was pressed.
    pub(in crate::crew) fn stop_deciding(&mut self, group: &str, ids: &[String]) {
        if self.groups_locked().is_some() {
            return;
        }
        let Some(room) = self.crew_ui.rooms.group(group) else { return };
        for payload in stops(&room.room, ids) {
            self.room_command(Act::Stop.kind(), payload, RoomCall::Act(group.to_owned(), Act::Stop));
        }
    }
}

#[cfg(test)]
#[path = "group_deciding_tests.rs"]
mod tests;
