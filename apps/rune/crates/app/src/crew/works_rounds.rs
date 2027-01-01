//! The rounds of a job in the talk. A round is a turn that the host began, so its opening words are
//! the host's, and the card says the same. The earlier rounds stand behind one row of the card and
//! take no room until that is opened. Then they stand where they were said, drawn as every answer
//! is. What a person wrote between two rounds is never folded away.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;
use std::rc::Rc;

use model::acp::types::{ChatMessage, Role};
use model::crew_posts;
use model::crew_rooms::{Cause, Item, Reading, Room, Turn};
use model::crew_works as works;
use rune::{El, col, el, icon, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::CrewWork;
use ui::chat::folds::Folds;

use super::group_runs;
use super::handoffs::own_room;
use super::remembered::has_turn;
use super::routine_parts::held;
use super::works_card::{Card, MARK};
use super::works_group::Spot;
use crate::State;
use crate::ids::now_ms;

fn key(id: &str) -> String {
    format!("crew-work-earlier-{id}")
}

impl Card<'_> {
    /// "What Bima did · 6 earlier rounds", which opens them. None when there are none.
    pub fn earlier(&self) -> Option<El> {
        let c = &self.look.t.colors;
        let count = match works::earlier(self.work).len() {
            0 => return None,
            1 => "1 earlier round".to_owned(),
            n => format!("{n} earlier rounds"),
        };
        let words = format!("What {} did · {count}", self.name);
        let key = key(&self.work.id);
        let open = self.s.session.chat.reader.is_tool_open(&key);
        let line = text(words.clone()).font(self.look.body(400.0)).color(c.muted_foreground);
        let line = self.row(icon(&i::HISTORY, MARK).color(c.muted_foreground), line, self.arrow(open));
        // The line over it is on a part of its own: this one has round corners.
        Some(col().key("earlier").w_full().child(self.opens(line, key, open).label(words)))
    }
}

/// The rounds that the cards of `works` fold away now, by the chat's own ids of their turns.
fn folded<'a>(s: &State, works: impl Iterator<Item = &'a CrewWork>) -> BTreeSet<&'a str> {
    let closed = works.filter(|work| !s.session.chat.reader.is_tool_open(&key(&work.id)));
    closed.flat_map(works::earlier).map(String::as_str).collect()
}

/// The rounds of a job that its card folds away, when `turn` is the first one after them that shows:
/// what they made stands under its answer.
pub(super) fn folded_into(s: &State, chat: &str, turn: &str) -> Vec<String> {
    let here = told_in(s, chat);
    let read = s.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
    let next = |work: &&CrewWork| {
        let earlier = works::earlier(work);
        !earlier.is_empty() && work.round_turns.get(earlier.len()).is_some_and(|round| round == turn)
    };
    let work = s.crew_ui.works.list.all().iter().filter(|work| here(work)).find(next);
    let folds = work.filter(|work| has_turn(read, &work.turn_id) && !s.session.chat.reader.is_tool_open(&key(&work.id)));
    folds.map(|work| works::earlier(work).to_vec()).unwrap_or_default()
}

/// What gives the cards of a teammate's chat, and the talk under them, another height.
pub(super) fn chat_shape(s: &State, chat: &str) -> String {
    shape(s, told_in(s, chat))
}

/// The same in the conversations of groups. Code can have two side by side, so all of them count.
pub(super) fn group_shape(s: &State) -> String {
    shape(s, |work| work.group_id.is_some())
}

/// Which jobs `chat` tells of. One of a group is told of in that group alone, also in the chat its
/// teammate had there before.
fn told_in<'a>(s: &'a State, chat: &'a str) -> impl Fn(&CrewWork) -> bool + 'a {
    let group = Spot::chat(s, chat).group();
    move |work| works::is_in(work, chat) && work.group_id.as_deref() == group
}

/// One number for all of it, since every drawing asks.
fn shape(s: &State, here: impl Fn(&CrewWork) -> bool) -> String {
    let ui = &s.crew_ui.works;
    let now = now_ms() as i64;
    let mut out = DefaultHasher::new();
    for work in ui.list.all().iter().filter(|work| here(work)) {
        // Whatever the host changes in a job gives it another `rev`.
        (&work.id, work.rev, s.session.chat.reader.is_tool_open(&key(&work.id))).hash(&mut out);
        (ui.trouble(work, ""), s.works_locked(), held(s, &work.member_id, now)).hash(&mut out);
        let room = work.group_id.clone().unwrap_or_else(|| own_room(&work.member_id));
        let turns = s.crew_ui.rooms.group(&room).into_iter().flat_map(|room| room.room.turns());
        for asked in turns.filter(|turn| turn.cause == Cause::Handoff) {
            (&asked.id, discriminant(&asked.state)).hash(&mut out);
        }
    }
    format!("{:x}", out.finish())
}

/// The rounds in a chat whose messages are `shown`.
#[derive(Default)]
pub(super) struct Rounds {
    /// The first messages of all rounds: the host's words.
    begins: BTreeSet<usize>,
    /// Of each round that is folded away, the first message and the last.
    folds: BTreeMap<usize, usize>,
}

impl Rounds {
    pub fn of(s: &State, chat: &str, shown: &[&ChatMessage]) -> Self {
        let here = told_in(s, chat);
        let works = s.crew_ui.works.list.all().iter().filter(|work| here(work));
        let all: BTreeSet<&str> = works.clone().flat_map(|work| &work.round_turns).map(String::as_str).collect();
        let mut out = Self::default();
        if all.is_empty() {
            return out;
        }
        // While the answer with the card is on an older page, nothing would say what is gone.
        let read = s.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
        let folded = folded(s, works.filter(|work| has_turn(read, &work.turn_id)));
        let mut open = None;
        for (n, message) in shown.iter().enumerate() {
            // A notice after a limit goes on with the round it interrupted.
            if message.role == Role::User && crew_posts::notice(&message.id, &group_runs::words(message)).is_none() {
                let turn = crew_posts::turn_id(&message.id).filter(|turn| all.contains(turn.as_str()));
                open = turn.as_deref().filter(|turn| folded.contains(turn)).map(|_| n);
                if turn.is_some() {
                    out.begins.insert(n);
                }
            }
            if let Some(first) = open {
                out.folds.insert(first, n);
            }
        }
        out
    }

    /// The last message of the folded round that begins with message `n`.
    pub fn folds(&self, n: usize) -> Option<usize> {
        self.folds.get(&n).copied()
    }

    /// Whether message `n` is in a round that is folded away.
    pub fn hides(&self, n: usize) -> bool {
        self.folds.range(..=n).next_back().is_some_and(|(_, last)| n <= *last)
    }

    /// Whether message `n` is the host's opening of a round.
    pub fn begins(&self, n: usize) -> bool {
        self.begins.contains(&n)
    }
}

/// What Code's transcript leaves out of a teammate's chat: what was said in a group, as one line for
/// each run, and the rounds that a card folds away, which have their row there.
pub(crate) fn chat_folds(s: &State, session: &str) -> Option<Folds<State>> {
    let groups = group_runs::folds(s, session);
    // A chat that is only to read shows all of it.
    if s.crew_chat_member(session).is_none() || s.crew.only_to_read(session) {
        return groups;
    }
    let messages = s.session.chat.acp.messages.get(session).map_or(&[][..], Vec::as_slice);
    let shown: Vec<&ChatMessage> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let rounds = Rounds::of(s, session, &shown);
    if rounds.begins.is_empty() {
        return groups;
    }
    let (mut runs, line) = groups.map_or_else(|| (Vec::new(), None), |groups| (groups.runs.to_vec(), Some(groups.line)));
    runs.extend(rounds.folds.iter().map(|(first, last)| group_runs::asked(&shown[*first..=*last])));
    let quiet: BTreeSet<String> = rounds.begins.iter().map(|n| shown[*n].id.clone()).collect();
    let quiet = Rc::new(quiet);
    let rounds = quiet.clone();
    let line = move |s: &State, t: &'static Tokens, id: &str, active: bool, phone: bool| match &line {
        Some(line) if !rounds.contains(id) => line(s, t, id, active, phone),
        _ => el(),
    };
    Some(Folds { runs: Rc::new(runs), quiet, line: Rc::new(line) })
}

/// Leave the rounds that a card folds away out of a group's conversation, and what was handed on in
/// them. Work that still goes on or waits for the person stays, and so does all of a job whose answer
/// with the card is not read yet.
pub(super) fn leave_out(s: &State, room: &Room, reading: &mut Reading<'_>) {
    // By the turn and not by the chat: with another AI the teammate has a new chat in the group, and
    // the job goes on there.
    let began = |work: &CrewWork, turn: &Turn| {
        let is_there = turn.chat_id.as_deref().is_some_and(|chat| works::is_in(work, chat));
        is_there && turn.group_id == work.group_id && turn.chat_turn_id.as_deref() == Some(work.turn_id.as_str())
    };
    let works = s.crew_ui.works.list.all().iter().filter(|work| !works::earlier(work).is_empty());
    let folded = folded(s, works.filter(|work| room.turns().any(|turn| began(work, turn))));
    if folded.is_empty() {
        return;
    }
    let mut oldest_first: Vec<&Turn> = room.turns().collect();
    oldest_first.sort_by_key(|turn| (turn.created_at, turn.seq));
    // Each round comes from the one before it, so a round goes by its own id alone.
    let rounds: BTreeSet<&str> = s.crew_ui.works.list.all().iter().flat_map(|work| &work.round_turns).map(String::as_str).collect();
    let mut out: BTreeSet<&str> = BTreeSet::new();
    for turn in oldest_first {
        let goes = match turn.chat_turn_id.as_deref().filter(|own| rounds.contains(own)) {
            Some(own) => folded.contains(own),
            None => turn.from_turn_id.as_deref().is_some_and(|from| out.contains(from)),
        };
        if goes {
            out.insert(&turn.id);
        }
    }
    let stays = |turn: &Turn| !out.contains(turn.id.as_str()) || turn.open() || s.turn_needs(turn);
    reading.items.retain(|item| match item {
        Item::Message(_) | Item::Deciding(_) | Item::Stopped(_) => true,
        Item::Turn(turn) => stays(turn),
        Item::Chain { cap, turns, .. } => stays(cap) || turns.iter().any(|turn| stays(turn)),
    });
}
