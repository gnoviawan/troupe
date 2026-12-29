//! Which answer has the files of a turn that has no place of its own on the page: the round of a job
//! that its card folds away, a hand-off that Simple leaves out, and a turn that was tried again. They
//! stand under the answer it was folded into, and never in both places.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_rooms::{Cause, Item, Turn};

use crate::crew::group_transcript::Page;
use crate::crew::handoffs::own_room;
use crate::crew::works_group::Spot;
use crate::crew::works_rounds;
use crate::State;

/// A turn: its chat, and the chat's own id for it.
type At = (String, String);

/// By a turn of a group, the turns that are folded into its answer.
pub(in crate::crew) type Homes = BTreeMap<String, Vec<At>>;

/// More steps than any chain of hand-offs, rounds and new tries has.
const STEPS: usize = 64;

fn place(turn: &Turn) -> Option<At> {
    turn.chat_id.clone().zip(turn.chat_turn_id.clone())
}

/// The turns whose files stand under the answer of `turn` in `chat` too. `folds` is whether the page
/// folds the earlier rounds of a job away.
pub(super) fn into(s: &State, spot: Spot<'_>, chat: &str, turn: &str, folds: bool) -> Vec<At> {
    match spot {
        Spot::Group(page) => {
            let entry = crate::crew::remembered::entry(turn).unwrap_or_default();
            page.homes().get(entry).cloned().unwrap_or_default()
        }
        Spot::Chat(group) => {
            let rounds = if folds { works_rounds::folded_into(s, chat, turn) } else { Vec::new() };
            // What was handed on in a group has its place there.
            let handed = if group.is_none() { handed_on(s, chat, turn, &rounds) } else { Vec::new() };
            rounds.into_iter().map(|round| (chat.to_owned(), round)).chain(handed).collect()
        }
    }
}

/// What others did for the answer of `turn` in a teammate's own chat, and what they handed on in turn.
fn handed_on(s: &State, chat: &str, turn: &str, rounds: &[String]) -> Vec<At> {
    let room = s.crew_chat_member(chat).and_then(|member| s.crew_ui.rooms.group(&own_room(&member.id)).map(|room| (member, room)));
    let Some((member, room)) = room else { return Vec::new() };
    let asked = |id: &str| id == turn || rounds.iter().any(|round| round == id);
    let first = |t: &&Turn| {
        let from = t.from_chat_turn_id.as_deref().is_some_and(asked);
        t.cause == Cause::Handoff && t.from_member_id.as_deref() == Some(member.id.as_str()) && from
    };
    let mut left: Vec<&Turn> = room.room.turns().filter(first).collect();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut out = Vec::new();
    while let Some(next) = left.pop() {
        if !seen.insert(&next.id) {
            continue;
        }
        out.extend(place(next).filter(|(at, _)| at != chat));
        left.extend(room.room.turns().filter(|t| t.from_turn_id.as_deref() == Some(next.id.as_str())));
    }
    out
}

/// Where the turns of a group that its page leaves out went.
pub(in crate::crew) fn homes(page: &Page) -> Homes {
    let shown: BTreeSet<&str> = page.reading.items.iter().filter_map(|item| if let Item::Turn(turn) = item { Some(turn.id.as_str()) } else { None }).collect();
    let mut out = Homes::new();
    for turn in page.room.room.turns().filter(|turn| !shown.contains(turn.id.as_str())) {
        if let Some((at, home)) = place(turn).zip(home(page, &shown, turn)) {
            out.entry(home.to_owned()).or_default().push(at);
        }
    }
    out
}

fn home<'a>(page: &'a Page, shown: &BTreeSet<&str>, turn: &'a Turn) -> Option<&'a str> {
    let mut at = turn;
    for _ in 0..STEPS {
        at = next_round(page, at).or_else(|| tried_again(page, at)).or_else(|| page.room.room.turn(at.from_turn_id.as_deref()?))?;
        if shown.contains(at.id.as_str()) {
            return Some(&at.id);
        }
    }
    None
}

/// The round of the same job after this one.
fn next_round<'a>(page: &'a Page, turn: &Turn) -> Option<&'a Turn> {
    let own = turn.chat_turn_id.as_deref()?;
    let next = page.s.crew_ui.works.list.all().iter().find_map(|work| {
        let at = work.round_turns.iter().position(|round| round == own)?;
        work.round_turns.get(at + 1)
    })?;
    page.room.room.turns().find(|turn| turn.chat_turn_id.as_ref() == Some(next))
}

fn tried_again<'a>(page: &'a Page, turn: &Turn) -> Option<&'a Turn> {
    page.room.room.turns().find(|other| other.retry_of.as_deref() == Some(turn.id.as_str()))
}
