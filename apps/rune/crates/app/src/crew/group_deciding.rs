//! Those who heard a message and still decide whether to answer: one row at the end of the talk, and
//! one press that stops them all. Who begins to write or to work has a row of their own from then on,
//! and who has nothing to say leaves none.

use std::collections::BTreeSet;

use model::crew_hearing::{reading_words, stopped_words};
use model::crew_rooms::{Item, Room, Turn};
use rune::{El, col, el, row, text};
use serde_json::{Value, json};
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
/// The side of Stop on a phone, and its height on a desktop.
const STOP_PHONE: f32 = 44.0;
const STOP: f32 = 28.0;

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

/// "Nina, Raka and Bima are reading it", and Stop. It has the height of an answer with one line, so the
/// first answer takes its place and nothing moves.
pub(in crate::crew) fn view(p: &Page, turns: &[&Turn]) -> El {
    let ids: Vec<String> = turns.iter().map(|turn| turn.id.clone()).collect();
    let is_last = p.last.as_ref().is_some_and(|last| ids.contains(last));
    let stop = (!p.locked).then(|| stop(p, ids));
    line(p, turns, reading_words(turns), stop, is_last)
}

/// "Nina and Raka were stopped before the end."
pub(in crate::crew) fn stopped(p: &Page, turns: &[&Turn]) -> El {
    line(p, turns, stopped_words(turns), None, false)
}

/// `is_last` when the answer that takes its place has Copy under it, on a phone.
fn line(p: &Page, turns: &[&Turn], words: String, end: Option<El>, is_last: bool) -> El {
    let look = p.look();
    let words = text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status");
    let words = if p.phone { words.grow(1.0) } else { words };
    let said = row().key("words").w_full().min_w(0.0).gap(8.0).items_center().child(words).children(end);
    if look.code {
        // The faces stand where the face and the name of the first answer come.
        let high = look.prose().line_height;
        let place = is_last.then(|| el().key("copy-place").h(talk::COPY_PHONE));
        let parts = [said.min_h(high)].into_iter().chain(place).collect();
        let block = talk::under_line(row().min_h(look.face()).items_center().child(faces(p, turns)), parts);
        return if is_last { block.pb(look.room()) } else { block };
    }
    let waits = row().w_full().min_h(look.face()).gap(12.0).items_center().child(faces(p, turns)).child(said.grow(1.0));
    let waits = col().w_full().min_h(look.first_word()).child(waits);
    col().w_full().pb(if is_last { talk::BETWEEN + talk::COPY_PHONE } else { 0.0 }).child(waits)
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
