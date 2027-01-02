//! What the members answer to what the user wrote in a messenger on their phone
//! (`crate::crew::messenger`), as the messenger asks for it or gets it told.
//!
//! In a member's own chat the messenger waits for the turn, and hears here what
//! comes after that: what the member says when a sub-agent reported or the limit
//! of its AI passed ([`RoomsEngine::tell_phone`]). In a group nobody waits. The
//! messenger looks at what became of a message ([`RoomsEngine::in_group`]) until
//! nothing works for it any more, and for a while after that.

use std::sync::Arc;
use std::time::Duration;

use super::in_chat::before_edit;
use super::works_after::LIMIT_IS_TOLD;
use super::{now, RoomsEngine, Turn, TurnState};
use crate::acp::host_mcp::chat_reader::talks;
use crate::crew::asking::CannotAsk;
use crate::crew::from_phone::is_from_phone;
use crate::crew::made::TurnsOf;
use crate::crew::messenger::{self, store::ReadUpTo};
use crate::crew::rooms::model::{Entry, RoomError};
use crate::crew::rooms::sink::{Later, SaidLater};
use crate::crew::rooms::store::STILL_WORKING;

/// So long an answer waits until it is known what the turn made. The app waits
/// as long before it says that somebody is done.
pub(super) const WAITS_FOR_FILES: Duration =
    Duration::from_millis(if cfg!(test) { 300 } else { 2_000 });
const LONGEST_LOOK: Duration = Duration::from_secs(60);
/// How often to look for that.
const LOOKS_EVERY: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 50 });

/// How a turn from the phone ended in the member's own chat.
pub(crate) enum PhoneEnd {
    /// `None` when this host keeps no chats, so nobody can tell what was said.
    Said(Option<Said>),
    Stopped,
    /// The host goes down. The next start says so.
    HostStopped,
    /// Troupe stopped it: the member did the same step so many times.
    InCircles(u32),
    Failed,
}

/// What a member said in one turn of its own chat.
pub(crate) struct Said {
    /// The chat's turn it said it in.
    pub turn: String,
    /// The turns whose files go with it.
    pub said_in: TurnsOf,
    pub text: Option<String>,
    /// How far the user has read the chat with it. `None` when there is
    /// something before it that they have not read.
    pub read: Option<ReadUpTo>,
}

/// Whether the AI of a member is at its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    No,
    /// It is, and nobody knows until when, or not yet.
    Reached,
    /// The chat goes on by itself at this time (epoch ms).
    Until(u64),
}

/// What became of a message to a group.
#[derive(Default)]
pub(crate) struct InGroup {
    /// Something of it waits or works.
    pub is_open: bool,
    /// Somebody works on it now, and does not wait for the user.
    pub is_at_work: bool,
    /// The last answer of each member it was for.
    pub said: Vec<SaidInGroup>,
    /// What these said after that, when they went on by themselves.
    pub said_later: Vec<SaidInGroup>,
    pub failed: Vec<FailedInGroup>,
}

pub(crate) struct SaidInGroup {
    pub turn: String,
    pub said_in: TurnsOf,
    pub member: String,
    pub text: Option<String>,
    pub read: Option<ReadUpTo>,
}

pub(crate) struct FailedInGroup {
    pub turn: String,
    pub member: String,
    pub why: WhyNot,
}

/// Why there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WhyNot {
    HostStopped,
    /// It took longer than a group waits, and goes on.
    StillWorks,
    CannotAsk,
    /// The member is not on the crew or not in the group any more.
    Gone,
    WaitedTooLong,
    AtLimit(Option<u64>),
    InCircles(u32),
    Other,
}

impl RoomsEngine {
    /// What `chat` said in `turn`, which is over, once it is known what that made
    /// or that took too long. `is_read` says that the user has read all that was
    /// there before it.
    pub(super) async fn said_in(&self, chat: &str, turn: &str, is_read: bool) -> Option<Said> {
        if !self.can_read_replies() {
            return None;
        }
        let head = self.relay.log_head(chat).filter(|_| is_read);
        let read = head.map(|head| ReadUpTo::Chat {
            chat: chat.to_string(),
            log_epoch: head.log_epoch,
            seq: head.head_seq,
        });
        let text = self.reply(chat, turn.to_string()).await;
        // What the agent says later by itself stands behind this.
        let told = text.as_deref().unwrap_or_default();
        self.sink.set_told(chat, turn, told);
        let said_in = TurnsOf::one(chat, turn);
        self.files_are_known(&said_in, WAITS_FOR_FILES).await;
        Some(Said {
            turn: turn.to_string(),
            said_in,
            text,
            read,
        })
    }

    /// Waits until it is known what `turns` made, for `most` at the longest.
    pub(super) async fn files_are_known(&self, turns: &TurnsOf, most: Duration) {
        let looked = async {
            while self.crew.made.is_looked_for(turns) {
                tokio::time::sleep(LOOKS_EVERY).await;
            }
        };
        if tokio::time::timeout(most, looked).await.is_err() {
            log::info!("[crew-rooms] what a turn made is not known yet");
        }
    }

    /// Gives the messenger what the members said since the last look, when that
    /// is for the phone.
    pub(super) fn tell_phone(self: &Arc<Self>) {
        for later in self.sink.take_said_later() {
            let place = self.crew.place_of(&later.chat);
            let is_personal = place.is_some_and(|place| place.is_personal());
            if is_personal && messenger::is_used() {
                tokio::spawn(Arc::clone(self).tell_later(later));
            }
        }
    }

    async fn tell_later(self: Arc<Self>, later: SaidLater) {
        let SaidLater {
            chat,
            turn,
            root,
            of,
        } = later;
        // The job tells of all its rounds once.
        let row = self.turn_of(&chat, &root).ok().flatten();
        if row.is_some_and(|row| row.work_id.is_some()) {
            return;
        }
        let (root, before) = match of {
            Later::GoesOn(root) => (before_edit(root), None),
            Later::Alone(root) => (before_edit(root), self.sink.told(&chat, &turn)),
            Later::ByPerson => (before_edit(turn.clone()), None),
        };
        let asked_in = if is_from_phone(&root) {
            root
        } else {
            match self.answers_for_phone(&chat, &turn).await {
                Some(root) => root,
                None => return,
            }
        };
        let Some(mut said) = self.said_in(&chat, &turn, true).await else {
            return;
        };
        if let Some((before, text)) = before.zip(said.text.as_mut()) {
            let all = text.len();
            let new = text.strip_prefix(before.as_str()).unwrap_or(text);
            let new = new.trim_start().to_string();
            if new.is_empty() {
                said.text = None;
            } else {
                *text = new;
                // Another answer than that of the turn itself.
                said.turn = format!("{turn}:{all}");
            }
        }
        if said.text.is_none() {
            // Then only its files are news, and nobody waits for them.
            self.files_are_known(&said.said_in, LONGEST_LOOK).await;
        }
        messenger::said_later(&self, &asked_in, said);
    }

    /// The turn from the phone that the person's `turn` in `chat` answers
    /// instead: the member goes on with another AI there, and its first message
    /// is the one that the AI before did not get to. A new topic is no answer to
    /// anything, also when it begins with the same words.
    async fn answers_for_phone(&self, chat: &str, turn: &str) -> Option<String> {
        if self.crew.began_topic(chat) {
            return None;
        }
        let before = self.crew.chats_before(chat).into_iter().next()?;
        let history = self.acp.persistence()?;
        let new = talks(&history, chat).await.ok()?.into_iter().next()?;
        if new.turn.as_deref() != Some(turn) {
            return None;
        }
        let last = talks(&history, &before).await.ok()?.pop()?;
        let asked_in = last.turn.filter(|turn| is_from_phone(turn))?;
        (last.asked.trim() == new.asked.trim()).then_some(asked_in)
    }

    /// Whether the AI of the member `id` is at its limit in its own chat.
    pub(crate) fn own_limit(&self, id: &str) -> Limit {
        let crew = self.crew.state();
        let chat = crew.member(id).and_then(|member| member.chat_id.as_deref());
        chat.map_or(Limit::No, |chat| self.limit_of(chat))
    }

    /// Whether `chat` waits for the limit of its AI.
    pub(crate) fn limit_of(&self, chat: &str) -> Limit {
        match self.sink.resumes_at(chat) {
            Some(at) => Limit::Until(at),
            None if self.sink.is_limited(chat) => Limit::Reached,
            None => Limit::No,
        }
    }

    /// What became of the message that `command` posted in `group`.
    pub(crate) fn in_group(&self, group: &str, command: &str) -> Result<InGroup, RoomError> {
        let mut asked: Vec<String> = Vec::new();
        let mut message = None;
        for entry in self.store.sent(group, command)? {
            match entry {
                Entry::Message(sent) => message = Some(sent.id),
                Entry::Turn(turn) if !asked.contains(&turn.member_id) => {
                    asked.push(turn.member_id.clone());
                }
                Entry::Turn(_) => {}
            }
        }
        let mut found = InGroup::default();
        // It was taken back, or the group is gone.
        let Some(message) = message else {
            return Ok(found);
        };
        // The user hears nothing of who passed.
        let (quiet, turns): (Vec<Turn>, Vec<Turn>) = self
            .store
            .turns_for(&message)?
            .into_iter()
            .partition(|turn| turn.quiet);
        // The rounds of a job are not waited for: the job says when it is over.
        let (later, turns): (Vec<Turn>, Vec<Turn>) = turns
            .into_iter()
            .filter(|turn| turn.work_id.is_none())
            .partition(|turn| turn.follows.is_some());
        // Somebody answers also when all who heard it passed.
        found.is_open = self.store.is_answer_due(&message)? || turns.iter().any(is_open);
        let works = |turn: &Turn| turn.state == TurnState::Running && turn.question.is_none();
        found.is_at_work = turns.iter().any(works);
        for member in &asked {
            let mut of_member = turns.iter().rev().filter(|turn| turn.member_id == *member);
            let Some(last) = of_member.next() else {
                continue;
            };
            if last.state == TurnState::Stopped {
                continue;
            }
            // It may have said something, and then failed in what came of it.
            let answer = [last]
                .into_iter()
                .chain(of_member)
                .find(|turn| has_words(turn));
            match answer {
                Some(turn) => {
                    found.said.push(self.said_there(group, turn));
                    if turn.id != last.id && self.has_only_made(last) {
                        found.said.push(self.said_there(group, last));
                    }
                }
                None if last.state == TurnState::Done && self.can_read_replies() => {
                    found.said.push(self.said_there(group, last));
                }
                None => {}
            }
            if last.state == TurnState::Failed {
                let why = self.why_not(last);
                // The host may still find out until when.
                let ended = last.finished_at.unwrap_or(0);
                let is_told_soon = why == WhyNot::AtLimit(None)
                    && u128::from((now() - ended).unsigned_abs()) < LIMIT_IS_TOLD.as_millis();
                found.is_open |= is_told_soon;
                found.failed.push(FailedInGroup {
                    turn: last.id.clone(),
                    member: member.clone(),
                    why,
                });
            }
        }
        let later = later.iter().filter(|turn| asked.contains(&turn.member_id));
        let later: Vec<&Turn> = later.collect();
        let tells = |turn: &&&Turn| has_words(turn) || self.has_only_made(turn);
        let told = later.iter().filter(tells);
        found.said_later = told.map(|turn| self.said_there(group, turn)).collect();
        let mut all = turns.iter().chain(later);
        found.is_open |= all.any(|turn| self.is_looked_for(turn));
        let is_stopped = turns.iter().any(|turn| turn.state == TurnState::Stopped);
        let has_more = is_stopped || !found.said.is_empty() || !found.failed.is_empty();
        if !found.is_open && !has_more {
            // A reaction was the whole answer, unless the user stopped the rest. The
            // lead's stands first.
            let reacted = quiet.iter().find(|turn| turn.reaction.is_some());
            found.said = reacted
                .map(|turn| self.said_there(group, turn))
                .into_iter()
                .collect();
        }
        Ok(found)
    }

    /// Whether it ended a moment ago, and what it made is not known yet.
    fn is_looked_for(&self, turn: &Turn) -> bool {
        let since = now() - turn.finished_at.unwrap_or(0);
        let is_new = u128::from(since.unsigned_abs()) < WAITS_FOR_FILES.as_millis();
        turn.state == TurnState::Done && is_new && self.crew.made.is_looked_for(&said_in(turn))
    }

    /// Whether `turn` ended without words and made something.
    fn has_only_made(&self, turn: &Turn) -> bool {
        let made = &self.crew.made;
        let turns = said_in(turn);
        turn.state == TurnState::Done
            && !has_words(turn)
            && !made.is_looked_for(&turns)
            && !made.under(&turns).is_nothing()
    }

    fn said_there(&self, group: &str, turn: &Turn) -> SaidInGroup {
        SaidInGroup {
            turn: turn.id.clone(),
            said_in: said_in(turn),
            member: turn.member_id.clone(),
            // Who only reacted said the emoji.
            text: turn
                .text
                .clone()
                .filter(|text| !text.trim().is_empty())
                .or_else(|| turn.reaction.clone()),
            read: turn.said_rev.map(|rev| ReadUpTo::Group {
                group: group.to_string(),
                rev,
            }),
        }
    }

    fn why_not(&self, turn: &Turn) -> WhyNot {
        if let Some(times) = turn.times {
            return WhyNot::InCircles(times);
        }
        match turn.reason.as_deref().unwrap_or_default() {
            "host_stopped" => return WhyNot::HostStopped,
            STILL_WORKING => return WhyNot::StillWorks,
            CannotAsk::REASON => return WhyNot::CannotAsk,
            "member_gone" | "not_in_group" => return WhyNot::Gone,
            "waited_too_long" | "no_free_place" => return WhyNot::WaitedTooLong,
            _ => {}
        }
        let limit = turn.chat_id.as_deref().map(|chat| self.limit_of(chat));
        match limit {
            Some(Limit::Until(at)) => WhyNot::AtLimit(Some(at)),
            Some(Limit::Reached) => WhyNot::AtLimit(None),
            Some(Limit::No) | None => WhyNot::Other,
        }
    }

    /// Stops what the message that `command` posted in `group` began. Answers
    /// whether anything of it was open.
    pub(crate) fn stop_sent(&self, group: &str, command: &str) -> Result<bool, RoomError> {
        let sent = self.store.sent(group, command)?;
        let message = sent.iter().find_map(|entry| match entry {
            Entry::Message(message) => Some(message.id.as_str()),
            Entry::Turn(_) => None,
        });
        let stopped = message.map(|message| self.stop_request(message));
        Ok(stopped.transpose()?.unwrap_or(0) > 0)
    }

    /// The user has read this on their phone.
    pub(crate) fn read_on_phone(&self, read: &ReadUpTo) {
        match read {
            ReadUpTo::Chat {
                chat,
                log_epoch,
                seq,
            } => {
                let Some(head) = self.relay.log_head(chat) else {
                    return;
                };
                let reads = self.relay.chat_reads();
                reads.mark(chat, &head, Some(log_epoch), *seq);
                self.relay.refresh_chat_activity(chat);
            }
            ReadUpTo::Group { group, rev } => {
                if let Err(error) = self.mark_read(group, *rev) {
                    log::info!(
                        "[crew-rooms] a group is not marked as read: {}",
                        error.code()
                    );
                }
            }
        }
    }
}

/// The turn of the member's chat that `turn` is there.
pub(super) fn said_in(turn: &Turn) -> TurnsOf {
    TurnsOf {
        chat: turn.chat_id.clone().unwrap_or_default(),
        turns: turn.chat_turn_id.iter().cloned().collect(),
    }
}

fn is_open(turn: &Turn) -> bool {
    matches!(turn.state, TurnState::Queued | TurnState::Running)
}

fn has_words(turn: &Turn) -> bool {
    let text = turn.text.as_deref().unwrap_or_default();
    turn.state == TurnState::Done && !text.trim().is_empty()
}
