//! What a talk remembers while it is on screen: how far it was read, for the line where the new
//! begins, and that somebody works, so that the time beside it goes on. For a group the host says
//! where the new begins (`group_read`), and only an older one leaves that to this window.

use std::collections::BTreeMap;

use model::acp::types::{ChatMessage, Role, Session};
use model::crew::{CrewPage, MemberChat};
use model::crew_posts;
use model::crew_rooms::{self, Message, TurnState};
use rune::El;

use super::local_time;
use super::talk::{Look, day_line, new_line};
use crate::State;

/// How often a time beside "Mia is reading Gmail…" is written again, in seconds.
const BEAT: f64 = 10.0;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// On screen, and not loaded yet. `unread` is what the rail said then.
    Coming { unread: bool },
    /// What is newer than `after` was not read before. `upto` is the last word there was then.
    Open { after: Option<f64>, upto: f64 },
}

/// The talks on screen by the key of their scroller, and how far each was read, as long as this
/// window lives.
#[derive(Default)]
pub(crate) struct TalkUi {
    open: BTreeMap<String, Place>,
    pub(super) seen: BTreeMap<String, f64>,
    /// The chat whose oldest messages here are in view.
    pub(super) near_top: Option<String>,
    /// The first message there was when the ones before it were asked for last. An answer that
    /// brings none is no reason to ask again: the person comes back to the top for that.
    pub(super) older_than: Option<String>,
    /// The chat the person wrote in just now: it goes to its end, where their message stands.
    to_end: Option<String>,
    pub(super) apps: super::app_notice::Looks,
    pub(super) brains: super::ran_on::Brains,
    /// The list that is open in the "+" menu of a box is the one of who can be asked, and not the
    /// one of the skills.
    pub(super) asks: bool,
    pub(super) quotes: super::reply::Quotes,
    /// Whether a talk on screen was long when it opened (`crew_long_talk_tick`).
    pub(super) long: BTreeMap<crate::composer::Host, bool>,
    pub(super) steady: super::talk::steady::Steady,
    /// Whether this computer draws the signs of who reads a message (`ui::base::emoji::can_draw`).
    pub(super) draws_signs: std::cell::OnceCell<bool>,
    beat: f64,
}

/// A talk on screen.
struct Shown {
    key: String,
    unread: bool,
    busy: bool,
    /// The last word, once the talk is loaded and has one.
    last: Option<f64>,
    /// What began the last answer: a person or a routine.
    asked: Option<f64>,
    /// When the person last wrote.
    typed: Option<f64>,
}

fn last_of(messages: &[ChatMessage], of: impl Fn(&ChatMessage) -> bool) -> Option<f64> {
    messages.iter().rfind(|m| of(m)).map(|m| m.timestamp)
}

impl State {
    fn talks_on_screen(&self) -> Vec<Shown> {
        let mut out: Vec<Shown> = Vec::new();
        let own = match (&self.crew.crew_page, &self.crew.member_chat) {
            (CrewPage::Member { id }, MemberChat::Open { member_id, chat_id }) if id == member_id => Some(chat_id.clone()),
            (CrewPage::Chat { session_id }, _) => Some(session_id.clone()),
            (CrewPage::Group { .. }, _) => self.work_on_screen().map(str::to_owned),
            _ => None,
        };
        if let Some(chat_id) = &own.filter(|chat| self.crew_member_for_chat(chat).is_some()) {
            let chat = &self.session.chat;
            let messages = chat.acp.messages.get(chat_id).map_or(&[][..], Vec::as_slice);
            out.push(Shown {
                key: chat_id.clone(),
                unread: self.rail.live.activity.get(chat_id).is_some_and(|record| record.unread),
                busy: chat.acp.sessions.get(chat_id).is_some_and(Session::turn_busy),
                last: messages.last().filter(|_| chat.loaded.contains(chat_id)).map(|m| m.timestamp),
                asked: last_of(messages, |m| m.role == Role::User),
                typed: last_of(messages, |m| m.role == Role::User && !crew_posts::by_host(&m.id)),
            });
        }
        for id in self.groups_on_screen() {
            let Some(room) = self.crew_ui.rooms.group(&id).map(|group| &group.room) else { continue };
            let written = room.messages();
            let at = |message: Option<&&Message>| message.map(|message| message.at as f64);
            let typed = at(written.iter().rfind(|message| message.routine.is_none()));
            let said = room.turns().filter_map(|turn| turn.finished_at.or(turn.started_at)).max().map(|at| at as f64);
            out.push(Shown {
                key: crew_rooms::scope(&id),
                unread: false,
                busy: room.turns().any(|turn| turn.state == TurnState::Running),
                last: said.into_iter().chain(at(written.last())).reduce(f64::max).filter(|_| room.loaded),
                asked: None,
                typed,
            });
        }
        out
    }

    /// The person wrote in `session`. A talk with a teammate goes to its end then, wherever they
    /// were reading. Code's other chats stay where they are, as their React ones do.
    pub(crate) fn wrote_in_chat(&mut self, session: &str) {
        if self.crew_chat_member(session).is_some() {
            self.crew_ui.talk.to_end = Some(session.to_owned());
            self.crew_ui.rooms.looks.person_is_here();
        }
    }

    /// Takes the talk that was written in to its end, at once.
    pub(crate) fn crew_talk_end_tick(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(session) = self.crew_ui.talk.to_end.take() else { return false };
        tx.scroll_to_bottom_instant(ui::chat::scroll_key(&session));
        true
    }

    /// Follows the talks on screen. The time is when to look again while somebody works.
    pub(crate) fn crew_talk_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        self.app_notice_tick();
        let shown = self.talks_on_screen();
        let looks = self.next_look_at_steps().map_or(f64::INFINITY, |wait| now + wait);
        let near = self.crew_ui.talk.near_top.clone().filter(|chat| self.crew_member_for_chat(chat).is_some());
        let mut changed = near.is_some_and(|chat| self.read_older_in(&chat));
        changed |= self.crew_brains_tick();
        let ui = &mut self.crew_ui.talk;
        ui.open.retain(|key, _| shown.iter().any(|talk| talk.key == *key));
        for talk in &shown {
            let place = ui.open.entry(talk.key.clone()).or_insert(Place::Coming { unread: talk.unread });
            let Some(last) = talk.last else { continue };
            let next = match *place {
                Place::Coming { unread } => {
                    let read = ui.seen.get(&talk.key).copied().or(talk.asked.filter(|_| unread));
                    Place::Open { after: read.filter(|read| *read < last), upto: last }
                }
                // They answered, so they have read it.
                Place::Open { upto, .. } if talk.typed.is_some_and(|at| at > upto) => Place::Open { after: None, upto: last },
                same => same,
            };
            changed |= next != *place;
            *place = next;
            ui.seen.insert(talk.key.clone(), last);
        }
        if !shown.iter().any(|talk| talk.busy) {
            return (changed, None);
        }
        if now >= ui.beat {
            ui.beat = now + BEAT;
            changed = true;
        }
        (changed, Some(ui.beat.min(looks)))
    }
}

/// The lines between the messages of one talk: a new day, and where the new begins.
pub(super) struct Marks {
    look: Look,
    now: i64,
    /// Whole days from today of what was drawn last.
    day: Option<i64>,
    after: Option<f64>,
}

impl Marks {
    pub fn of(s: &State, look: Look, talk: &str) -> Self {
        let after = match s.crew_ui.talk.open.get(talk) {
            Some(Place::Open { after, .. }) => *after,
            _ => None,
        };
        Self { look, now: crate::ids::now_ms() as i64, day: None, after }
    }

    /// Whether the last line of a day says the day of `at` (ms). Of today it is the clock that counts.
    pub fn say_the_day_of(&self, at: f64) -> bool {
        self.day.is_some_and(|day| day != 0 && day == local_time::days_from(at as i64, self.now))
    }

    /// What stands before a row from `at` (ms). `said` is when somebody other than the person
    /// said it, for a row that has words of theirs.
    pub fn before(&mut self, at: f64, said: Option<f64>) -> Vec<El> {
        let is_new = said.zip(self.after).is_some_and(|(said, after)| said > after);
        if is_new {
            self.after = None;
        }
        self.lines(at, is_new)
    }

    /// The same where the caller knows that the new begins at this row.
    pub fn lines(&mut self, at: f64, is_new: bool) -> Vec<El> {
        let mut out = Vec::new();
        // The first days of 1970 are a clock nobody set.
        if at >= DAY_MS {
            let day = local_time::days_from(at as i64, self.now);
            // A talk of today alone needs no word for it.
            let says = self.day.map_or(day != 0, |last| day > last);
            if says {
                out.push(day_line(self.look, local_time::day_name(at as i64, self.now)).key(format!("crew-talk-day-{}", crate::ids::day_start(at) as i64)));
            }
            self.day = Some(self.day.map_or(day, |last| last.max(day)));
        }
        if is_new {
            out.push(new_line(self.look));
        }
        out
    }
}
