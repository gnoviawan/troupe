//! "This talk is long, and answers can get slower.": the offer of a new topic over the words in the box.
//! The computer says which talk is long. The offer waits for a day in which nobody wrote, stands only
//! while nothing is worked on and nothing waits, and comes once for each topic: its cross puts it away on
//! this device. Troupe never begins a topic by itself.

use model::crew_rooms::scope;
use rune::{El, Transition, Tx, col, row, text};
use theme::Tokens;
use ui::type_::{TEXT_TOUCH, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use super::reply;
use super::works_today::Whose;
use crate::State;
use crate::composer::Host;
use crate::ids::now_ms;

const WORDS: &str = "This talk is long, and answers can get slower.";
const START: &str = "Start a new topic";
/// For how long nobody wrote.
const QUIET_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// A talk, and the topic it is at as far as this window knows. A message in a group began the topic, and
/// in a teammate's chat it is the chat.
struct At {
    talk: String,
    topic: Option<String>,
}

impl State {
    fn talk_at(&self, host: &Host) -> Option<At> {
        match host {
            Host::Chat(chat) => Some(At { talk: self.crew_home_member(chat)?.id.clone(), topic: Some(chat.clone()) }),
            Host::Group(id) => {
                let topic = self.crew_ui.rooms.group(id)?.room.topic();
                Some(At { talk: scope(id), topic: topic.map(|message| message.id.clone()) })
            }
            Host::Launcher(_) | Host::Today => None,
        }
    }

    /// Whether the offer was put away in this topic. While its first message is not read again, nobody
    /// knows that it is another one.
    fn long_talk_put_away(&self, host: &Host) -> bool {
        let Some(At { talk, topic }) = self.talk_at(host) else { return true };
        let was = self.crew.long_talks_put_away.get(&talk);
        was.is_some_and(|was| topic.is_none_or(|topic| topic == *was))
    }

    fn put_long_talk_away(&mut self, host: &Host) {
        let Some(At { talk, topic }) = self.talk_at(host) else { return };
        self.crew.long_talks_put_away.insert(talk, topic.unwrap_or_default());
        self.persist_crew();
    }

    /// When somebody last wrote in the talk of `host`'s box.
    fn last_written(&self, host: &Host) -> Option<f64> {
        match host {
            Host::Chat(chat) => Some(self.session.chat.acp.messages.get(chat)?.last()?.timestamp),
            Host::Group(id) => self.crew_ui.rooms.last_at(id).map(|at| at as f64),
            Host::Launcher(_) | Host::Today => None,
        }
    }

    /// Whether something is worked on in the talk of `host`'s box, or waits there for the person.
    fn talk_works(&self, host: &Host) -> bool {
        let (whose, works) = match host {
            Host::Chat(chat) => {
                let Some(member) = self.crew_home_member(chat) else { return true };
                (Whose::Member(&member.id), self.works_in(chat))
            }
            Host::Group(id) => {
                let open = self.crew_ui.rooms.group(id).is_some_and(|room| room.room.turns().any(model::crew_rooms::Turn::open));
                (Whose::Group(id), open || self.group_works(id))
            }
            Host::Launcher(_) | Host::Today => return true,
        };
        works || self.job_running(whose).is_some() || self.jobs_waiting(Some(whose)) > 0
    }

    /// Whether the computer says that the talk is long. It can say so a while after it started, and take
    /// it back.
    fn is_long_talk(&self, host: &Host) -> bool {
        match host {
            Host::Chat(chat) => self.crew.is_long_talk(chat),
            Host::Group(id) => self.crew_ui.rooms.is_long(id),
            Host::Launcher(_) | Host::Today => false,
        }
    }

    fn talk_rests(&self, host: &Host) -> bool {
        self.last_written(host).is_some_and(|at| now_ms() - at >= QUIET_MS) && !self.talk_works(host)
    }

    fn offers_new_topic(&self, host: &Host) -> bool {
        let is_long = self.crew_ui.talk.long.get(host).copied().unwrap_or_else(|| self.is_long_talk(host));
        is_long && self.takes_new_topic(host) && !self.composer_locked(host) && !self.long_talk_put_away(host) && self.talk_rests(host)
    }

    /// A talk opens with the offer or without it. It does not come while somebody reads there, because
    /// it would push up what they read, and it goes when the talk goes on.
    pub(crate) fn crew_long_talk_tick(&mut self) {
        let own = self.viewing().into_iter().filter(|chat| self.crew.is_own_talk(chat)).map(Host::Chat);
        let shown: Vec<Host> = own.chain(self.groups_on_screen().into_iter().map(Host::Group)).collect();
        let mut long = std::mem::take(&mut self.crew_ui.talk.long);
        long.retain(|host, _| shown.contains(host));
        for host in shown {
            let is_here = match &host {
                Host::Chat(chat) => self.session.chat.loaded.contains(chat),
                Host::Group(id) => self.crew_ui.rooms.group(id).is_some_and(|room| room.room.loaded),
                Host::Launcher(_) | Host::Today => false,
            };
            if is_here {
                let rests = self.talk_rests(&host);
                let opened = long.entry(host).or_insert_with_key(|host| rests && self.is_long_talk(host));
                *opened &= rests;
            }
        }
        self.crew_ui.talk.long = long;
    }
}

/// The offer, when `host`'s talk has one. A phone and a narrow pane have the button on a line of its own.
pub(super) fn strip(s: &State, t: &'static Tokens, host: &Host, stacked: bool, phone: bool) -> Option<El> {
    if !s.offers_new_topic(host) {
        return None;
    }
    let c = &t.colors;
    let (start, leave, field) = (host.clone(), host.clone(), s.field_of(host));
    let words = text(WORDS).font(if phone { TEXT_TOUCH } else { TEXT_XS }).color(c.muted_foreground).wrap().grow(1.0).min_w(0.0);
    let words = words.key("crew-long-talk-words").pt(if phone { 6.0 } else { 0.0 });
    let button = Button::new(START)
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .key("crew-long-talk-start")
        .on_press(move |s: &mut State, tx: &mut Tx| s.ask_new_topic(&start, tx));
    let cross = reply::cross("Not now", phone).rest_ink(c.muted_foreground).build(t).key("crew-long-talk-leave");
    let cross = cross.on_press(move |s: &mut State, tx: &mut Tx| {
        s.put_long_talk_away(&leave);
        tx.focus(field.clone(), false);
    });
    let head = row().w_full().gap(4.0).items_center().child(words);
    let (head, under) = if stacked {
        // The button's words stand under those over it.
        let aside = if phone { -16.0 } else { -8.0 };
        // The cross stands at the first line of the words, as it does over a new topic.
        (head.items_start().child(cross), Some(row().w_full().child(button.ml(aside))))
    } else {
        (head.child(button).child(cross), None)
    };
    let strip = col().key("crew-long-talk").role("status").label(WORDS).w_full().pl(16.0).pr(if phone { 4.0 } else { 8.0 }).pt(6.0);
    Some(strip.transition(Transition::none()).child(head).children(under))
}

#[cfg(test)]
#[path = "long_talk_tests.rs"]
mod tests;
