//! What just came in: for whom each message is, and what is done with a command,
//! a press and a changed message.

use std::collections::BTreeSet;
use std::time::Duration;

use super::super::letter::{message, typed_in};
use super::super::routing::{is_only_a_name, whom, Asked, Choice, To, Whom};
use super::super::store::{self, About, Inbound, Parcel, PressFor, Say};
use super::super::{
    words, Button, Command, Does, Mark, MessageRef, Out, Press, Unreadable, What, Written,
};
use super::{answers, marks, say, Round};
use crate::crew::post::is_paused;
use crate::crew::rooms::Own;

/// The parts of an album come one by one. So long the next one is waited for.
const ALBUM_MS: i64 = 2_000;
/// A messenger may say only in which second something was written.
const THE_SECOND_MS: i64 = 999;

impl Round<'_> {
    /// Goes through all that nobody looked at yet, in the order it came. Answers
    /// how long to wait for the rest of an album.
    pub(super) fn sort(&self) -> store::Result<Option<Duration>> {
        let new = self.store.new_ones()?;
        // The message that waits for an answer to "For whom is this?". Those
        // that are not clear either wait behind it: the answer may do for them.
        let mut open: Option<&[Inbound]> = None;
        let mut left = &new[..];
        while let Some(one) = left.first() {
            let mut parts = 1;
            match &one.what {
                What::Message(written) => {
                    parts = of_one_album(left);
                    if let Some(wait) = self.may_get_more(&left[..parts]) {
                        return Ok(Some(wait));
                    }
                    open = self.message(&left[..parts], written, open)?;
                }
                What::Changed(written) => {
                    // Nobody got the first version, so this is the message.
                    if !self.was_read_before(one, written)? {
                        open = self.message(&left[..1], written, open)?;
                    }
                }
                What::Command(Command::Stop, message) => self.stop(one.mark, message)?,
                What::Command(Command::Crew, message) => self.who_is_there(one.mark, message)?,
                What::Pressed(press) => self.pressed(one.mark, press)?,
                What::Hello(_) | What::Blocked | What::Unblocked | What::InAGroup => {
                    self.store.finish(one.mark)?;
                }
            }
            left = &left[parts..];
        }
        Ok(None)
    }

    /// How long to wait for more parts of the album `parts`.
    fn may_get_more(&self, parts: &[Inbound]) -> Option<Duration> {
        let last = parts.last()?;
        message(&last.what)?.album.as_ref()?;
        let left = last.kept_at + ALBUM_MS - self.now;
        // A clock that was set back does not hold it up for longer.
        let left = left.min(ALBUM_MS);
        (left > 0).then(|| Duration::from_millis(left.unsigned_abs()))
    }

    /// `parts` are one message, which begins with `first`. Answers what is `open`
    /// after it.
    fn message<'a>(
        &self,
        parts: &'a [Inbound],
        first: &Written,
        open: Option<&'a [Inbound]>,
    ) -> store::Result<Option<&'a [Inbound]>> {
        let written = || parts.iter().filter_map(|part| message(&part.what));
        let typed = written().find_map(typed_in).unwrap_or_default();
        let is_asked = self.store.was_posted(&whom_id(parts[0].mark))?;
        let answered = written().find_map(|part| part.answers.as_ref());
        let answered = answered.map(|message| self.about(message)).transpose()?;
        // What is asked about waits for the answer to that, and not for the next
        // one the person writes to.
        let last = self.store.link()?.and_then(|link| link.last_to);
        let last = last.filter(|_| !is_asked);
        let since = match &last {
            Some((_, at)) => self.store.wrote_since(*at)?,
            None => Vec::new(),
        };
        let asked = Asked {
            typed,
            at: parts[0].at,
            answers: answered.flatten(),
            last: last.map(|(key, at)| (To::of_key(&key), at)),
            since: since.iter().map(|key| To::of_key(key)).collect(),
        };
        let is_bare = written().all(|part| part.files.is_empty() && part.forwarded.is_none());
        match whom(&asked, &self.crew) {
            Whom::One(to) => {
                let answers_open = is_bare && is_only_a_name(typed, &self.crew);
                if let Some(open) = open.filter(|_| answers_open) {
                    // "Mia", after "For whom is this?"
                    self.assign(open, &to)?;
                    self.store.finish_with(&marks(parts), None, self.now)?;
                    return Ok(None);
                }
                self.message_for(parts, &to)?;
                Ok(open)
            }
            Whom::Ask(_) if open.is_some() => Ok(open),
            Whom::Ask(choices) => {
                if !is_asked {
                    self.ask_for_whom(parts[0].mark, &first.message, &choices)?;
                }
                Ok(Some(parts))
            }
            Whom::None(nobody) => {
                let id = format!("nobody:{}", parts[0].mark.0);
                let say = say(id, &words::nobody(&nobody), None, Some(&first.message));
                self.store
                    .finish_with(&marks(parts), Some(&say), self.now)?;
                Ok(open)
            }
        }
    }

    /// Whom `message` was about: one of ours, or one the person wrote before.
    fn about(&self, message: &MessageRef) -> store::Result<Option<To>> {
        let ours = self.store.about(message)?.and_then(|about| about.to);
        let to = match ours {
            Some(to) => Some(to),
            None => self.store.went_to(message)?.map(|(to, _)| to),
        };
        Ok(to.as_deref().map(To::of_key))
    }

    /// `parts` are for `to`, as far as anybody can read them.
    fn message_for(&self, parts: &[Inbound], to: &To) -> store::Result<()> {
        let written = || parts.iter().filter_map(|part| message(&part.what));
        let unread = written().find_map(|part| part.unreadable);
        let says = |what: Unreadable| {
            let id = format!("unread:{}", parts[0].mark.0);
            let words = words::cannot_read(&self.name(to), what);
            say(id, &words, Some(to), answers(parts))
        };
        let unread = unread.map(says);
        self.has_seen(parts, to)?;
        if written().all(|part| part.text.trim().is_empty() && part.files.is_empty()) {
            self.store
                .finish_with(&marks(parts), unread.as_ref(), self.now)?;
            return self.store.wrote_to(&to.key(), parts[0].at);
        }
        if let Some(say) = &unread {
            self.post(say)?;
        }
        self.assign(parts, to)
    }

    /// Whoever answers news has seen them. `parts` answer a message, or else the
    /// last one that came from where `to` is.
    fn has_seen(&self, parts: &[Inbound], to: &To) -> store::Result<()> {
        let mut written = parts.iter().filter_map(|part| message(&part.what));
        let about = match written.find_map(|part| part.answers.as_ref()) {
            Some(answered) => self.store.about(answered)?,
            None => {
                let before = self.store.shown_until(parts[0].at + THE_SECOND_MS)?;
                let is_theirs = |about: &About| {
                    let from = about.to.as_deref().map(To::of_key);
                    from.is_some_and(|from| from.is_beside(to))
                };
                before.into_iter().find(is_theirs)
            }
        };
        if let Some(seen) = about.and_then(|about| about.seen) {
            self.rooms.read_on_phone(&seen);
        }
        Ok(())
    }

    /// All of `parts` wait for `to` from now on.
    fn assign(&self, parts: &[Inbound], to: &To) -> store::Result<()> {
        let key = to.key();
        for part in parts {
            self.store.assign(part.mark, &key)?;
        }
        self.store.wrote_to(&key, parts[0].at)
    }

    fn ask_for_whom(
        &self,
        mark: Mark,
        message: &MessageRef,
        choices: &[Choice],
    ) -> store::Result<()> {
        let press = |choice: &Choice| PressFor::Whom {
            mark,
            to: choice.to.key(),
        };
        let presses: Vec<PressFor> = choices.iter().map(press).collect();
        let codes = self.store.offer(&presses, self.now)?;
        let buttons = choices.iter().zip(codes).map(|(choice, code)| Button {
            words: choice.words.clone(),
            does: Does::Press(code.into()),
        });
        let has_more = choices.len() == words::MAX_NAMES;
        let mut question = say(
            whom_id(mark),
            words::for_whom(has_more),
            None,
            Some(message),
        );
        if let Parcel::Message(out) = &mut question.parcel {
            out.buttons = buttons.collect();
        }
        self.post(&question)
    }

    /// Whether somebody has the first version of a message that was changed. The
    /// person is told so, once for each message.
    fn was_read_before(&self, one: &Inbound, written: &Written) -> store::Result<bool> {
        let Some((to, true)) = self.store.went_to(&written.message)? else {
            return Ok(false);
        };
        let to = To::of_key(&to);
        let id = format!("changed:{}", written.message.0);
        let words = words::was_read_before(&self.name(&to));
        let say = say(id, &words, Some(&to), Some(&written.message));
        self.store.finish_with(&[one.mark], Some(&say), self.now)?;
        Ok(true)
    }

    /// Stops what the last one written to does for the person, or else what
    /// everybody does. What waits for them is dropped: it would begin next.
    fn stop(&self, mark: Mark, message: &MessageRef) -> store::Result<()> {
        let last = self.store.link()?.and_then(|link| link.last_to);
        let last = last.map(|(key, _)| To::of_key(&key));
        let (mut who, mut dropped) = (BTreeSet::new(), 0);
        let mut stop = |to: &To| -> store::Result<bool> {
            let (stopped, count) = self.stop_one(to)?;
            if stopped || count > 0 {
                who.insert(self.name(to));
            }
            dropped += count;
            Ok(stopped || count > 0)
        };
        let is_done = match &last {
            Some(last) => stop(last)?,
            None => false,
        };
        if !is_done {
            for member in &self.crew.members {
                stop(&To::Member(member.id.clone()))?;
            }
            for group in self.crew.groups.iter().filter(|group| !group.archived) {
                let id = group.id.clone();
                let members = Vec::new();
                stop(&To::Group { id, members })?;
            }
        }
        let who: Vec<String> = who.into_iter().collect();
        let words = words::stopped(&who, dropped);
        let say = say(format!("stop:{}", mark.0), &words, None, Some(message));
        self.store.finish_with(&[mark], Some(&say), self.now)?;
        Ok(())
    }

    /// Stops all that was begun from here where `to` is. Answers whether there
    /// was anything, and how many messages that waited were dropped.
    fn stop_one(&self, to: &To) -> store::Result<(bool, usize)> {
        let mut dropped = 0;
        let mut stopped = false;
        // First, or the end of the turn would let them begin.
        for key in self.store.awaited()? {
            if To::of_key(&key).is_beside(to) {
                let waiting = self.store.waiting_for(&key)?;
                self.store.finish_with(&marks(&waiting), None, self.now)?;
                dropped += waiting.len();
            }
        }
        for key in self.queue().keys() {
            if To::of_key(&key).is_beside(to) {
                stopped |= self.queue().cancel(&key);
            }
        }
        stopped |= match to {
            To::Member(id) => self.rooms.stop_own(id),
            To::Group { id, .. } => self.rooms.stop_in_group(id).unwrap_or(0) > 0,
        };
        Ok((stopped, dropped))
    }

    fn who_is_there(&self, mark: Mark, message: &MessageRef) -> store::Result<()> {
        let mates = self.crew.members.iter().map(|member| {
            let does = match self.rooms.own_chat_of(&member.id) {
                Own::WaitsForUser => words::WAITS_FOR_YOU,
                Own::AtLimit(_) => words::AT_LIMIT,
                Own::AtWork => words::IS_AT_WORK,
                Own::Free if self.rooms.is_at_work(&member.id) => words::IS_AT_WORK,
                Own::Free if is_paused(&self.crew, &member.id) => words::IS_PAUSED,
                Own::Free => words::IS_FREE,
            };
            words::Mate {
                name: member.name.clone(),
                title: member.title.clone(),
                does,
            }
        });
        let mates: Vec<words::Mate> = mates.collect();
        let groups = self.crew.groups.iter();
        let groups = groups.filter(|group| !group.archived && !group.keeps_to_itself);
        let groups: Vec<String> = groups.map(|group| group.name.clone()).collect();
        let words = words::crew(&mates, &groups);
        let say = say(format!("crew:{}", mark.0), &words, None, Some(message));
        self.store.finish_with(&[mark], Some(&say), self.now)?;
        Ok(())
    }

    /// Does what a button says, and ends the waiting that the press shows on the
    /// phone. Doing it twice is as good as once.
    fn pressed(&self, mark: Mark, press: &Press) -> store::Result<()> {
        let notice = match self.store.button(&press.code)? {
            Some(PressFor::Request {
                request_id,
                option_id,
            }) => {
                self.asks().answer_request(press, &request_id, &option_id)?;
                return self.store.finish(mark).map(drop);
            }
            Some(PressFor::Question {
                question_id,
                answer,
            }) => {
                self.asks().answer_question(press, &question_id, &answer)?;
                return self.store.finish(mark).map(drop);
            }
            Some(PressFor::Whom { mark, to }) => self.picked(mark, &To::of_key(&to), press)?,
            Some(PressFor::Stop { turn_id }) => self.stop_turn(&turn_id)?,
            None => words::NOT_WAITING.to_string(),
        };
        self.store.finish(mark)?;
        let (courier, press) = (self.inbox.courier.clone(), press.press.clone());
        self.inbox.messenger.host.runtime.spawn(async move {
            if let Err(failed) = courier.answer_press(&press, Some(&notice)).await {
                log::info!("[crew-messenger] a press got no notice: {failed}");
            }
        });
        Ok(())
    }

    /// The message `mark` is for `to`, as the person says.
    fn picked(&self, mark: Mark, to: &To, press: &Press) -> store::Result<String> {
        let new = self.store.new_ones()?;
        let at = new.iter().position(|one| one.mark == mark);
        let Some(at) = at else {
            // Somebody has it, or it was given up.
            return Ok(words::NOT_WAITING.to_string());
        };
        let parts = &new[at..][..of_one_album(&new[at..])];
        self.assign(parts, to)?;
        self.store.press(&press.code)?;
        let words = words::is_for(&self.name(to));
        if let Some(question) = &press.on {
            let out = Out {
                answers: None,
                ..super::plain(&words)
            };
            self.post(&Say {
                id: format!("picked:{}", mark.0),
                parcel: Parcel::Change(question.clone(), out),
                about: About::default(),
            })?;
        }
        // Those behind it may be clear now.
        self.queue().look();
        Ok(words)
    }

    /// The button **Stop** under the news that a turn takes long. It does what
    /// `/stop` does, for whom that turn is.
    fn stop_turn(&self, turn_id: &str) -> store::Result<String> {
        let Some((to, _)) = self.store.asked_in(turn_id)? else {
            return Ok(words::NOT_WAITING.to_string());
        };
        let to = To::of_key(&to);
        let (stopped, dropped) = match &to {
            // Not what somebody began there since.
            To::Member(_) if !self.queue().has_turn(turn_id) => (false, 0),
            To::Member(_) => self.stop_one(&to)?,
            // A group may do more than one thing for the person.
            To::Group { id, .. } => (self.rooms.stop_sent(id, turn_id).unwrap_or(false), 0),
        };
        Ok(if stopped {
            words::stopped(&[self.shown_name(&to)], dropped)
        } else {
            words::NOT_WAITING.to_string()
        })
    }
}

fn whom_id(mark: Mark) -> String {
    format!("whom:{}", mark.0)
}

/// So many of `all` are parts of the album that the first one is in.
fn of_one_album(all: &[Inbound]) -> usize {
    let album = |one: &Inbound| message(&one.what).and_then(|written| written.album.clone());
    let Some(first) = all.first().and_then(album) else {
        return 1;
    };
    let same = |one: &&Inbound| album(one).as_ref() == Some(&first);
    all.iter().take_while(same).count()
}
