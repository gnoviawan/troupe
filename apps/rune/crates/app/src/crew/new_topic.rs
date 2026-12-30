//! A new topic in the talk that a person has with a teammate or in a group, in Crew and in Code. "New
//! topic" in the "+" of a message box puts a strip over the words, and nothing more happens until the
//! message goes out: the topic begins with it. The teammate answers without what was said before, and
//! all of it stays above the line in the talk.
//!
//! In a teammate's own chat another chat takes over behind the line, as with another AI (`another_ai`),
//! and the message goes into that one. In a group the message says it itself.

use model::acp::splice_origin;
use rune::{El, Transition, Tx, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::composer::skills::TOPIC_LABEL as LINE;
use ui::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

use super::about::brain_agent;
use super::another_ai::Press;
use super::reply;
use super::talk::Look;
use super::transcript::marker_row;
use crate::State;
use crate::composer::Host;

const BEGINS: &str = "Begins with your next message.";
const COMING: &str = "Beginning the new topic…";
/// The link was made anew, and who this chat belongs to is not known yet.
const AWAY: &str = "Waiting for your computer…";
/// The room beside the strip's words on a phone: before them, under the cross, and after that.
const START: f32 = 16.0;
const END: f32 = 4.0;
const BESIDE_CROSS: f32 = 12.0;

/// Why a new topic has to wait, in the words of the button that helps.
pub(super) fn still_at_work(name: &str) -> String {
    format!("{name} is still at work here. Press Stop or wait.")
}

/// Whether the second line of the strip holds `words` in one row, once the window was laid out.
fn fits_on_phone(words: &str) -> bool {
    let room = super::message_box::phone_width().map(|width| width - START - END - BESIDE_CROSS);
    room.is_none_or(|room| rune::text::advance(words, TEXT_TOUCH).ceil() < room)
}

impl State {
    /// Whether the next message of `host`'s box can begin a new topic. Not while nothing was said since
    /// the last one, and not on a computer that knows no topics.
    pub(super) fn takes_new_topic(&self, host: &Host) -> bool {
        if self.groups_locked().is_some() {
            return false;
        }
        match host {
            Host::Chat(chat) => {
                let own = self.crew.is_own_talk(chat);
                own && self.crew.takes.new_topic && !self.session.chat.acp.is_older_chat(chat) && self.was_said_in_topic(chat)
            }
            Host::Group(id) => {
                let is_open = self.group_named(id).is_some_and(|group| !group.archived);
                is_open && self.crew_ui.rooms.group(id).is_some_and(|room| room.room.takes_new_topic && !room.room.is_empty())
            }
            Host::Launcher(_) | Host::Today => false,
        }
    }

    /// Whether anything was said in the topic of now: in this chat, or in the one it goes on from with
    /// another AI.
    fn was_said_in_topic(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        let own = acp.messages.get(chat).into_iter().flatten().any(|message| splice_origin(&message.id).is_none());
        own || acp.agent_switches.get(chat).is_some_and(|records| !records.is_empty()) && !self.began_topic(chat)
    }

    /// Whether this chat took over from the one before it because a new topic began.
    pub(super) fn began_topic(&self, chat: &str) -> bool {
        let records = self.session.chat.acp.agent_switches.get(chat);
        records.and_then(|records| records.last()).is_some_and(|record| self.begins_topic(record))
    }

    /// Whether the crew is still on its way here. Until then nobody knows what a chat takes.
    fn crew_comes(&self) -> bool {
        !self.crew.loaded && self.crew.unavailable.is_none()
    }

    /// Whether the next message of `host`'s box begins a new topic. While the crew is on its way that
    /// stays as it was, so that the words don't go out as an ordinary message.
    pub(crate) fn topic_next(&self, host: &Host) -> bool {
        match host {
            Host::Chat(chat) => {
                self.draft(host).is_some_and(|draft| draft.new_topic) && (self.crew_comes() || self.takes_new_topic(host) || self.topic_comes(chat))
            }
            Host::Group(id) => self.crew_ui.rooms.group(id).is_some_and(|room| room.new_topic) && self.takes_new_topic(host),
            Host::Launcher(_) | Host::Today => false,
        }
    }

    /// The same, while the teammate is at work in this chat: there Send is Stop, whatever is written.
    pub(crate) fn topic_waits(&self, host: &Host) -> bool {
        matches!(host, Host::Chat(chat) if self.topic_next(host) && self.works_in(chat))
    }

    /// Whether the teammate works in this chat, waits there for the person, or goes on there by itself.
    /// What else goes on there, a helper say, only the computer knows.
    pub(super) fn works_in(&self, chat: &str) -> bool {
        self.chat_busy(chat) || self.chat_waiting(chat) > 0 || self.crew_ui.works.list.running_in(chat).is_some()
    }

    /// "New topic" was pressed for `host`'s box.
    pub(super) fn ask_new_topic(&mut self, host: &Host, tx: &mut Tx) {
        if !self.takes_new_topic(host) || self.composer_locked(host) {
            return;
        }
        log::info!("[crew] the next message begins a new topic");
        self.set_topic_next(host, true);
        tx.focus(self.field_of(host), true);
    }

    fn set_topic_next(&mut self, host: &Host, on: bool) {
        match host {
            Host::Group(id) => self.crew_ui.rooms.group_mut(id).new_topic = on,
            _ => self.draft_mut(host).new_topic = on,
        }
    }

    /// Escape in an empty box takes the strips over it away, the one next to the words first.
    pub(crate) fn strips_escape(&mut self, host: &Host, key: &rune::KeyEvent) -> bool {
        if self.reply_escape(host, key) {
            return true;
        }
        let leaves = key.key == rune::Key::Escape && self.topic_next(host) && !self.composer_locked(host) && self.box_is_empty(host);
        if leaves {
            self.set_topic_next(host, false);
        }
        leaves
    }

    /// Send was pressed in a teammate's chat, and its words begin a new topic. They stay in the box until
    /// the computer has the chat for it.
    pub(crate) fn send_with_new_topic(&mut self, chat: &str) {
        let host = Host::Chat(chat.to_owned());
        if self.goes_on_elsewhere(chat) || !self.draft(&host).is_some_and(|draft| !draft.edit.text.trim().is_empty() || !draft.attachments.is_empty()) {
            return;
        }
        // Before the crew is back the strip says what the words wait for.
        let Some(member) = self.crew.seat(chat).and_then(|seat| seat.member) else { return };
        let (name, agent) = (member.name.clone(), brain_agent(member).to_owned());
        if self.works_in(chat) {
            return self.stays_here(chat, still_at_work(&name), true);
        }
        // The app can end before the chat is here.
        self.save_composer_draft(&host);
        self.crew_left_words_tick();
        let words = self.topic_begins_with(chat).unwrap_or_default();
        self.go_over(chat, &agent, Press::Topic(words));
    }

    /// The words that begin the new topic of this chat, while they are to begin one.
    pub(super) fn topic_begins_with(&self, chat: &str) -> Option<String> {
        self.draft(&Host::Chat(chat.to_owned())).filter(|draft| draft.new_topic).map(|draft| draft.edit.text.clone())
    }

    /// The chat of the new topic is here, and the words are in its box: they go out.
    pub(super) fn send_first_of_topic(&mut self, chat: &str) {
        let host = Host::Chat(chat.to_owned());
        self.set_topic_next(&host, false);
        self.composer_send(&host);
    }

    /// Whether the line that this record draws is the one of a new topic. The record stands at the end of
    /// a chat that another one went on from, and the crew knows what for.
    pub(super) fn begins_topic(&self, record: &Value) -> bool {
        let from = record.get("id").and_then(Value::as_str).and_then(splice_origin);
        from.and_then(|from| self.crew.seat(&from.source_id)).is_some_and(|seat| seat.new_topic)
    }

    /// The records in the talk of `session` where a new topic began, by id, for Code's transcript.
    pub(crate) fn topics_in(&self, session: &str) -> Vec<String> {
        let records = self.session.chat.acp.agent_switches.get(session).into_iter().flatten();
        let topics = records.filter(|record| self.begins_topic(record));
        topics.filter_map(|record| record.get("id").and_then(Value::as_str).map(str::to_owned)).collect()
    }
}

/// The quiet line where a new topic begins.
pub(super) fn line(look: Look, key: String) -> El {
    marker_row(look, &i::MESSAGE_SQUARE_PLUS, LINE.to_owned(), false).key(key)
}

/// What stands over the words of `host`'s box: that they begin a new topic, or that they could, and what
/// they answer.
pub(crate) fn strips(s: &State, t: &'static Tokens, host: &Host, phone: bool) -> Option<El> {
    let is_narrow = match host {
        Host::Group(_) => Look::of(s, t, phone).narrow,
        _ => s.composer_narrow(host),
    };
    let stacked = phone || is_narrow;
    let answers = reply::strip(s, t, host, phone);
    let topic = strip(s, t, host, stacked, phone);
    let offer = || super::long_talk::strip(s, t, host, stacked, phone).filter(|_| answers.is_none());
    let topic = topic.or_else(offer);
    match (topic, answers) {
        (Some(topic), Some(answers)) => Some(col().w_full().child(topic).child(answers)),
        (topic, answers) => topic.or(answers),
    }
}

/// "New topic with Mia", and when that begins or what it waits for. A phone and a narrow pane have the
/// second part on a line of its own, which is always there, so nothing moves when its words change.
fn strip(s: &State, t: &'static Tokens, host: &Host, stacked: bool, phone: bool) -> Option<El> {
    if !s.topic_next(host) {
        return None;
    }
    let c = &t.colors;
    let coming = matches!(host, Host::Chat(chat) if s.topic_comes(chat));
    let (with, refused, waits) = match host {
        Host::Chat(_) if s.crew_comes() => (LINE.to_owned(), None, Some((AWAY.to_owned(), AWAY.to_owned()))),
        Host::Chat(chat) => {
            let name = &s.crew_home_member(chat)?.name;
            let refused = s.new_topic_refused(chat).filter(|_| !coming).map(str::to_owned);
            (format!("{LINE} with {name}"), refused, s.works_in(chat).then(|| (still_at_work(name), format!("Press Stop, or wait for {name}."))))
        }
        Host::Group(id) => (format!("{LINE} in {}", s.group_named(id)?.name), None, None),
        Host::Launcher(_) | Host::Today => return None,
    };
    let failed = refused.is_some();
    // Work begins and ends while this stands, so on a phone it keeps to one row as the line under the box,
    // also in red after Send.
    let in_short = |says: String| match &waits {
        Some((long, short)) if says == *long && phone && !fits_on_phone(long) => short.clone(),
        _ => says,
    };
    let waited = waits.as_ref().map(|(long, _)| long.clone());
    let says = if coming { COMING.to_owned() } else { refused.or(waited).map_or_else(|| BEGINS.to_owned(), in_short) };
    let (title_font, font) = if phone { (TEXT_TOUCH_MEDIUM, TEXT_TOUCH) } else { (TEXT_XS_MEDIUM, TEXT_XS) };
    let label = format!("{with}. {says}");
    let title = text(with).font(title_font).color(c.foreground).single_line().truncate().shrink().min_w(0.0);
    let says = text(says)
        .key("crew-topic-says")
        .role(if failed { "alert" } else { "status" })
        .font(font)
        .color(if failed { c.destructive } else { c.muted_foreground })
        .min_w(0.0);
    let glyph = icon(&i::MESSAGE_SQUARE_PLUS, 14.0).color(c.muted_foreground).a11y_hidden();
    let (leave, field) = (host.clone(), s.field_of(host));
    // On its way it cannot be taken back, and the cross keeps its room.
    let cross = reply::cross("Do not begin a new topic", phone).rest_ink(c.muted_foreground).disabled(coming).build(t).key("crew-topic-leave");
    let cross = cross.on_press(move |s: &mut State, tx: &mut Tx| {
        s.set_topic_next(&leave, false);
        tx.focus(field.clone(), false);
    });
    let head = row().w_full().gap(6.0).items_center().child(glyph).child(title);
    let (head, under) = if stacked {
        (head.child(row().grow(1.0)).child(cross), Some(row().w_full().pr(if phone { BESIDE_CROSS } else { 8.0 }).child(says.wrap().grow(1.0))))
    } else {
        (head.child(says.single_line().truncate().grow(1.0)).child(cross), None)
    };
    let strip = col().key("crew-topic-strip").label(label).w_full().pl(START).pr(if phone { END } else { 8.0 }).pt(6.0);
    // It comes with the press and goes with the message: nothing over the box may glide.
    Some(strip.transition(Transition::none()).child(head).children(under))
}

#[cfg(test)]
#[path = "new_topic_tests.rs"]
mod tests;
