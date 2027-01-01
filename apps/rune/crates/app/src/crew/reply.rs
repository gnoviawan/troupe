//! A reply to one message of a teammate, in the chat they have with the person and in a group, in Crew
//! and in Code. The message goes out with a quote over it (`troupe_crew_words::quote`), and in a group
//! to its author. What the quote says is in the message, so nothing else of the app or of the host
//! knows of a reply.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use model::acp::types::{ChatMessage, Role};
use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_rooms::scope_group;
use model::crew_via::{self, Reply, split};
use rune::{El, Key, KeyEvent, Transition, Tx, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::chat::via::REPLY;
use ui::composer::doc::{Doc, Part};
use ui::markdown::{Beside, Replied};
use ui::pointer::TOUCH_TARGET;
use ui::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, IconActionButton, IconActionSize};

use super::group_runs;
use super::talk::{self, Look, Said};
use crate::State;
use crate::composer::Host;

/// For how many seconds the message that a quote leads to is marked.
const MARKED: f64 = 1.5;
/// How far the mark goes out over the words.
const AROUND: f32 = 6.0;

/// Which message the next one of a group answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ToOne {
    /// Who said it. Nobody, when that is not known any more.
    pub member: String,
    pub quote: Reply,
}

/// The ways from a quote to the message it is of.
#[derive(Default)]
pub(crate) struct Quotes {
    /// The message that a quote led to just now, and until when it is marked.
    marked: Option<(String, f64)>,
    /// Which message the reply `(talk, message)` is to, with the first message there was then.
    found: RefCell<BTreeMap<(String, String), (String, Option<String>)>>,
}

/// The box that writes to `talk`, which is a chat or the scope of a group.
fn box_of(talk: &str) -> Host {
    scope_group(talk).map_or_else(|| Host::Chat(talk.to_owned()), |group| Host::Group(group.to_owned()))
}

/// How a message of `name` begins, as it reads on the page: without the signs of its Markdown.
fn quoted(name: &str, words: &str) -> Option<Reply> {
    Reply::to(name, &ui::markdown::rendered_text(words).text).or_else(|| Reply::to(name, words))
}

/// The longest word of `text` without a sign in it. It stands in the Markdown as well.
fn longest_word(text: &str) -> &str {
    text.split(|c: char| !c.is_alphanumeric()).max_by_key(|word| word.len()).unwrap_or_default()
}

impl State {
    /// Whether a person can answer one message of `talk`. Work that is only to read and a chat that
    /// others have take none.
    fn takes_replies(&self, talk: &str) -> bool {
        match scope_group(talk) {
            Some(group) => self.groups_locked().is_none() && self.group_named(group).is_some_and(|group| !group.archived),
            None => self.crew_home_member(talk).is_some() && !self.only_reads(talk) && !self.session.chat.acp.is_older_chat(talk),
        }
    }

    /// Who said the message `id` of `talk`, and how it begins.
    pub(super) fn said_by(&self, talk: &str, id: &str) -> Option<ToOne> {
        if let Some(group) = scope_group(talk) {
            let turn = self.crew_ui.rooms.group(group)?.room.turn(id)?;
            let now = self.crew.members.iter().find(|m| m.id == turn.member_id);
            let name = now.map_or(turn.member_name.as_str(), |m| m.name.as_str());
            return Some(ToOne { member: turn.member_id.clone(), quote: quoted(name, turn.said()?)? });
        }
        let member = self.crew_home_member(talk)?;
        let messages = self.session.chat.acp.messages.get(talk)?;
        let message = messages.iter().rfind(|message| message.id == id && message.role == Role::Agent)?;
        Some(ToOne { member: member.id.clone(), quote: quoted(&member.name, &group_runs::words(message))? })
    }

    /// The next message answers the message `id` of `talk`. A second press replaces the first.
    pub(crate) fn reply_to(&mut self, talk: &str, id: &str, tx: &mut Tx) {
        let host = box_of(talk);
        if !self.takes_replies(talk) || self.composer_locked(&host) {
            return;
        }
        let Some(to) = self.said_by(talk, id) else { return };
        log::info!("[crew.reply] the next message in {talk} answers one");
        match &host {
            Host::Group(group) => self.crew_ui.rooms.group_mut(group).reply = Some(to),
            _ => self.draft_mut(&host).reply = Some(to.quote),
        }
        tx.focus(self.field_of(&host), false);
    }

    /// The key of the field in a box.
    pub(super) fn field_of(&self, host: &Host) -> String {
        match host {
            Host::Group(group) => self.group_field(group),
            _ => format!("{}-field", host.key()),
        }
    }

    /// Whether nothing is typed in a box.
    pub(super) fn box_is_empty(&self, host: &Host) -> bool {
        let typed = match host {
            Host::Group(group) => self.crew_ui.rooms.group(group).map(|room| &room.draft),
            _ => self.draft(host).map(|draft| &draft.edit),
        };
        typed.is_some_and(|edit| edit.text.is_empty() && edit.preedit().is_none())
    }

    /// What the next message of a box answers.
    pub(crate) fn reply_in(&self, host: &Host) -> Option<&Reply> {
        match host {
            Host::Chat(_) => self.draft(host)?.reply.as_ref(),
            Host::Group(group) => self.crew_ui.rooms.group(group)?.reply.as_ref().map(|to| &to.quote),
            Host::Launcher(_) | Host::Today => None,
        }
    }

    fn answers_nothing(&mut self, host: &Host) {
        match host {
            Host::Group(group) => self.crew_ui.rooms.group_mut(group).reply = None,
            _ => self.draft_mut(host).reply = None,
        }
    }

    /// Escape in an empty box: its next message answers nothing any more.
    pub(super) fn reply_escape(&mut self, host: &Host, key: &KeyEvent) -> bool {
        if key.key != Key::Escape || !self.box_is_empty(host) || self.reply_in(host).is_none() {
            return false;
        }
        self.answers_nothing(host);
        true
    }

    /// The quote and the words of a message of the person that comes back into a box. In a chat that is
    /// no teammate's, all of it is what they typed.
    pub(crate) fn split_reply<'a>(&self, session: &str, words: &'a str) -> (Option<Reply>, &'a str) {
        if self.crew_home_member(session).is_some() { split(words) } else { (None, words) }
    }

    /// The same in a group: the author is who has that name there now.
    pub(super) fn split_group_reply<'a>(&self, group: &str, words: &'a str) -> (Option<ToOne>, &'a str) {
        let (quote, typed) = split(words);
        let quote = quote.map(|quote| {
            let people = self.shown_group(group).map(|group| self.group_people(&group).into_iter().find(|m| quote.is_of(&m.name)).map(|m| m.id.clone()));
            ToOne { member: people.flatten().unwrap_or_default(), quote }
        });
        (quote, typed)
    }

    /// What Send would send in a group: the words under what they answer, and who is asked. The author
    /// of the answered message is asked as if they were named, while they are in the group.
    pub(super) fn group_letter(&self, group: &CrewGroupView) -> (String, Vec<String>) {
        let (typed, mut named) = self.group_message(group);
        let Some(to) = self.crew_ui.rooms.group(&group.id).and_then(|room| room.reply.as_ref()) else { return (typed, named) };
        if group.members.contains(&to.member) && self.crew.members.iter().any(|m| m.id == to.member) {
            named.retain(|id| *id != to.member);
            named.insert(0, to.member.clone());
        }
        let is_empty = typed.is_empty() && self.group_attachments(&group.id).is_empty();
        (if is_empty { typed } else { to.quote.over(&typed) }, named)
    }

    /// The message of `talk` that the person's message `id` answers with `reply`: the newest before it
    /// that begins so, in a group first of who has the name in the quote, since others can say the same
    /// and a name can change. None when it is not in what is here of the talk.
    fn answered_by(&self, talk: &str, id: &str, reply: &Reply) -> Option<String> {
        let room = scope_group(talk).map(|group| self.crew_ui.rooms.group(group));
        let messages = self.session.chat.acp.messages.get(talk).map_or(&[][..], Vec::as_slice);
        let first = match &room {
            Some(room) => (*room)?.room.oldest_seq()?.to_string(),
            None => messages.first()?.id.clone(),
        };
        let key = (talk.to_owned(), id.to_owned());
        if let Some((_, found)) = self.crew_ui.talk.quotes.found.borrow().get(&key).filter(|(was, _)| *was == first) {
            return found.clone();
        }
        let word = longest_word(&reply.words);
        let begins_so = |words: &str| words.contains(word) && quoted(&reply.name, words).is_some_and(|quote| quote.words == reply.words);
        let found = match room {
            Some(room) => {
                let room = &room?.room;
                let at = room.message(id)?.seq;
                let said = room.turns().filter(|turn| turn.seq < at && turn.said().is_some_and(&begins_so));
                said.max_by_key(|turn| (reply.is_of(&turn.member_name), turn.seq)).map(|turn| turn.id.clone())
            }
            None => {
                let at = messages.iter().position(|message| message.id == id)?;
                let said = messages[..at].iter().rfind(|message| message.role == Role::Agent && begins_so(&group_runs::words(message)));
                said.map(|message| message.id.clone())
            }
        };
        self.crew_ui.talk.quotes.found.borrow_mut().insert(key, (first, found.clone()));
        found
    }

    /// The row of the message `id` of `talk` comes to the middle, and is marked for a moment.
    fn show_answered(&mut self, talk: &str, id: &str, tx: &mut Tx) {
        let row = match scope_group(talk) {
            Some(_) => format!("crew-group-turn-{id}"),
            None if self.crew_member_for_chat(talk).is_some() => format!("crew-message-{id}"),
            None => id.to_owned(),
        };
        tx.scroll_center_in(ui::chat::scroll_key(talk), row);
        self.mark_message(id, self.now + MARKED);
        tx.wake_after(Duration::from_secs_f64(MARKED));
    }

    pub(super) fn mark_message(&mut self, id: &str, until: f64) {
        self.crew_ui.talk.quotes.marked = Some((id.to_owned(), until));
    }

    /// The message that a quote led to a moment ago.
    pub(crate) fn marked_message(&self) -> Option<&str> {
        self.crew_ui.talk.quotes.marked.as_ref().filter(|(_, until)| *until > self.now).map(|(id, _)| id.as_str())
    }
}

/// `drawn` is the message `id`. It is marked for a moment after a quote led there.
pub(super) fn marked(s: &State, look: Look, id: &str, drawn: El) -> El {
    let mark = (s.marked_message() == Some(id)).then(|| {
        let ink = look.t.colors.foreground.alpha(ui::chat::FLASH);
        el().key("crew-marked").pin(Some(-AROUND), Some(-AROUND), Some(-AROUND), Some(-AROUND)).radius(8.0).fill(ink)
    });
    drawn.children(mark)
}

/// What the person's message `id` of `talk` answers, over their own words. A press goes to that message
/// when `is_shown` says that it is on the page.
pub(super) fn quote(s: &State, t: &'static Tokens, font: rune::TextStyle, said: (&str, &str), reply: &Reply, is_shown: impl Fn(&str) -> bool, phone: bool) -> (El, Option<String>) {
    let (talk, id) = said;
    let quote = ui::chat::via::answered(t, font, reply).key(format!("crew-quote-{id}"));
    let Some(to) = s.answered_by(talk, id, reply).filter(|to| is_shown(to)) else { return (quote, None) };
    // A finger has its room over and under one line.
    let around = if phone { (TOUCH_TARGET - font.line_height) / 2.0 } else { 0.0 };
    let (talk, answered) = (talk.to_owned(), to.clone());
    let quote = quote
        .role("button")
        .label(format!("Show what {} said: {}", reply.name, reply.words))
        .focusable(true)
        .focus_ring(2.0, 2.0, t.colors.focus_ring)
        .py(around)
        .my(-around)
        .on_press(move |s: &mut State, tx: &mut Tx| s.show_answered(&talk, &answered, tx));
    (quote, Some(to))
}

/// The same in Code's transcript of a teammate's chat.
pub(crate) fn quote_in_code(s: &State, session: Option<&str>) -> Option<Replied<State>> {
    let session = session?.to_owned();
    s.crew_home_member(&session)?;
    Some(Rc::new(move |s: &State, t: &'static Tokens, message: &ChatMessage, is_shown: &dyn Fn(&str) -> bool, phone| {
        if crew_via::is_elsewhere(message) {
            return None;
        }
        let reply = split(&ui::chat::message_text(message)).0?;
        Some(quote(s, t, ui::base::bubble::BUBBLE_TEXT, (session.as_str(), message.id.as_str()), &reply, is_shown, phone))
    }))
}

/// `reply` goes into the message that is written in `doc`, beside the words and not before what the send
/// puts around them.
pub(crate) fn quote_in(doc: &mut Doc, reply: &Reply) {
    let (before, after) = reply.around(&doc.display_text());
    doc.parts.insert(0, Part::Text(before));
    doc.parts.push(Part::Text(after));
}

fn label(name: &str) -> String {
    format!("Reply to {name}")
}

/// Copy under an answer of `name`, with Reply beside it. On a desktop Copy keeps its place at the end of
/// the line, and on a phone the one where the words begin.
pub(super) fn beside(s: &State, look: Look, said: Said<'_>, name: &str, copy: El) -> El {
    if !s.takes_replies(said.session) {
        return copy;
    }
    let (talk, id) = (said.session.to_owned(), said.id.to_owned());
    let glyph = icon(&REPLY, talk::GLYPH).color(look.t.colors.muted_foreground);
    let press = talk::quiet_icon(look, format!("crew-reply-{id}"), &label(name), glyph).on_press(move |s: &mut State, tx: &mut Tx| s.reply_to(&talk, &id, tx));
    let out = row().items_center().shrink_by(0.0);
    if look.phone { out.child(copy).child(press) } else { out.child(row().shrink_by(0.0).group_opacity(0.0, 1.0).child(press)).child(copy) }
}

/// The presses in the line of Copy in Code's transcript of a teammate's chat.
pub(crate) fn in_code(s: &State, session: Option<&str>) -> Option<Beside<State>> {
    let session = session?.to_owned();
    let name = s.crew_home_member(&session)?.name.clone();
    let replies = s.takes_replies(&session);
    Some(Rc::new(move |s: &State, t: &'static Tokens, id: &str, last: bool, phone: bool| {
        let teach = if last && !phone { super::skill_press::in_code(s, t, &session, id) } else { None };
        let reply = replies.then(|| {
            let size = if phone { IconActionSize::Default } else { IconActionSize::Sm };
            let (session, id) = (session.clone(), id.to_owned());
            let button = IconActionButton::new(&REPLY, label(&name)).size(size).build(t).key(format!("crew-reply-{id}"));
            button.on_press(move |s: &mut State, tx: &mut Tx| s.reply_to(&session, &id, tx))
        });
        [reply, teach]
    }))
}

/// The row under Copy in the sheet that a long press opens on a phone. So every answer can be replied to
/// there, also one that is not the last.
pub(crate) fn sheet_row(s: &State, t: &'static Tokens, session: &str, id: &str) -> Option<El> {
    let to = s.said_by(session, id).filter(|_| s.takes_replies(session))?;
    let (session, id) = (session.to_owned(), id.to_owned());
    let line = ui::mobile::sheet_row(t, &REPLY, &label(&to.quote.name), false).key("message-sheet-reply");
    Some(line.on_press(move |s: &mut State, tx: &mut Tx| {
        s.close(crate::chat_select::MESSAGE_SHEET);
        s.reply_to(&session, &id, tx);
    }))
}

/// The cross that takes a strip over the words in a box away.
pub(super) fn cross(label: &str, phone: bool) -> Button {
    Button::icon_only(&i::X, label, ButtonSize::IconSm)
        .variant(ButtonVariant::Ghost)
        .side(if phone { 36.0 } else { 24.0 })
        .reach(if phone { TOUCH_TARGET } else { 32.0 })
        .glyph(14.0)
}

/// What the next message answers, over the words in the box: whose, how it begins, and the way to answer
/// nothing.
pub(crate) fn strip(s: &State, t: &'static Tokens, host: &Host, phone: bool) -> Option<El> {
    let reply = s.reply_in(host)?;
    let c = &t.colors;
    let by_id = |id: &str| s.crew.members.iter().find(|m| m.id == id);
    let author: Option<&CrewMemberView> = match host {
        Host::Chat(chat) => s.crew_home_member(chat),
        Host::Group(group) => s.crew_ui.rooms.group(group).and_then(|room| by_id(&room.reply.as_ref()?.member)),
        Host::Launcher(_) | Host::Today => None,
    };
    let (name_font, font) = if phone { (TEXT_TOUCH_MEDIUM, TEXT_TOUCH) } else { (TEXT_XS_MEDIUM, TEXT_XS) };
    let leave = host.clone();
    let field = s.field_of(host);
    let close = cross("Do not reply to this", phone).rest_ink(c.muted_foreground).build(t).key("crew-reply-leave").on_press(move |s: &mut State, tx: &mut Tx| {
        s.answers_nothing(&leave);
        tx.focus(field.clone(), false);
    });
    let words = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(text(reply.name.clone()).font(name_font).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .child(text(reply.words.clone()).key("crew-reply-words").font(font).color(c.muted_foreground).single_line().truncate().grow(1.0).min_w(0.0));
    let line = row()
        .key("crew-reply-strip")
        .role("status")
        .label(format!("{}: {}", label(&reply.name), reply.words))
        .w_full()
        .pl(16.0)
        .pr(if phone { 4.0 } else { 8.0 })
        .pt(6.0)
        .gap(6.0)
        .items_center()
        // It comes with the press and goes with the message: nothing over the box may glide.
        .transition(Transition::none())
        .children(author.map(|m| super::member_view::avatar(s, m, 16.0, ui::crew_face::Motion::Still)))
        .child(words)
        .child(close);
    Some(line)
}

/// A person's words under what they answer. Only files can go with a quote, and then there are none.
pub(super) fn over(quote: El, typed: &str, words: El) -> El {
    ui::chat::via::over(quote, (!typed.trim().is_empty()).then_some(words))
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
