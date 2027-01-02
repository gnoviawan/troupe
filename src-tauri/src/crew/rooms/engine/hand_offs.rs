//! Members hand work to each other. A hand-off is a turn in the same queue
//! as every other one, so nothing waits for it: the asker finishes, and gets
//! the answers in a new turn once everyone it asked is done.
//!
//! What follows from an ended turn (the answers for its asker, the end of a
//! request that reached a limit) is read from the store on each look at the
//! queue. So it also happens after a restart, and once.

use super::moves::MOVE_FAILED;
use super::{hired, log_turn, now, target, RoomsEngine};
use crate::crew::rooms::model::{
    is_engine_turn, turn_of_chat_turn, Cause, End, HandedOff, Refused, RoomError, Target, Turn,
    TurnState, MAX_ASK_BYTES, MAX_TITLE_CHARS, OWN_HOP_CAP,
};
use crate::crew::rooms::sink::{EndedWork, How};
use crate::crew::rooms::store::{Ask, Scope};
use crate::crew::rooms::text;
use crate::crew::rooms::works::send_works;
use crate::crew::{CrewError, CrewGroup, CrewMember, CrewState};

/// Why a hand-off was not even looked at. One the limits turned down is a
/// [`HandedOff`] with the reason.
#[derive(Debug)]
pub enum HandOffError {
    NotAMemberChat,
    /// The chat runs no turn, or one that Troupe already ended.
    NoTurn,
    /// The chat's turn goes on with an earlier one, and which one is lost.
    LostTurn,
    /// It is, or may be, for a group that the new turn would not be in.
    GroupWork,
    /// A sub-agent that works for such a group, or for others who ask more
    /// strictly than the new turn would, runs in the chat's agent and
    /// may be who asks.
    GroupHelper,
    Room(RoomError),
}

impl HandOffError {
    /// The error code of the tool.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotAMemberChat => "not_a_member_chat",
            Self::NoTurn | Self::LostTurn => "no_turn",
            Self::GroupWork | Self::GroupHelper => "group_work",
            Self::Room(error) => error.code(),
        }
    }
}

impl std::fmt::Display for HandOffError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAMemberChat => f.write_str(
                "only a Troupe Crew member can hand work to another member, in its own chat",
            ),
            Self::NoTurn => {
                f.write_str("this turn is over, so nothing was handed off; finish your reply")
            }
            Self::LostTurn => f.write_str(
                "Troupe no longer knows which work this turn goes on with, so nothing was handed \
                 off; do it yourself or tell the user",
            ),
            Self::GroupWork => f.write_str(
                "this chat still does earlier work of a group, which hands nothing off from this \
                 turn, so nothing was handed off; do it yourself, or tell the user to ask in the \
                 group",
            ),
            Self::GroupHelper => f.write_str(
                "a sub-agent in this chat still does other work, and Troupe cannot tell \
                 whether it or you asked, so nothing was handed off; this works again once that \
                 sub-agent has ended, so try again then, do it yourself, or tell the user",
            ),
            Self::Room(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for HandOffError {}

impl From<RoomError> for HandOffError {
    fn from(error: RoomError) -> Self {
        Self::Room(error)
    }
}

impl From<CrewError> for HandOffError {
    fn from(error: CrewError) -> Self {
        Self::Room(error.into())
    }
}

impl From<rusqlite::Error> for HandOffError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Room(error.into())
    }
}

impl RoomsEngine {
    /// The member whose chat is `chat` asks the member `to`, by id or
    /// name, to do `message`. Answers at once; a refused hand-off is an
    /// answer too.
    pub fn hand_off(
        &self,
        chat: &str,
        to: &str,
        title: &str,
        message: &str,
    ) -> Result<HandedOff, HandOffError> {
        let asker = self
            .crew
            .member_working_in(chat)
            .ok_or(HandOffError::NotAMemberChat)?;
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable.into());
        }
        let running = self.sink.running(chat).ok_or(HandOffError::NoTurn)?;
        let root = running.root.clone().ok_or(HandOffError::LostTurn)?;
        let goes_on = running.turn != root;
        let crew = self.crew.state();
        let asker = crew.member(&asker.id).ok_or(HandOffError::NotAMemberChat)?;
        let to = named(&crew, to.trim())?;
        if to.id == asker.id {
            return Err(invalid("you cannot hand work to yourself; do it now").into());
        }
        let title = title.trim();
        if title.is_empty()
            || title.chars().count() > MAX_TITLE_CHARS
            || title.contains(char::is_control)
        {
            return Err(invalid(format!(
                "the title must be one line of 1 to {MAX_TITLE_CHARS} characters"
            ))
            .into());
        }
        let message = message.trim();
        if message.is_empty() || message.len() > MAX_ASK_BYTES {
            return Err(
                invalid(format!("the message must hold 1 to {MAX_ASK_BYTES} bytes")).into(),
            );
        }

        let (from, handed) = {
            // A stop of the asking turn from here on finds the hand-off.
            let _active = self.active.lock();
            self.check_stays_in_group(chat, &root)?;
            if running.stopping || self.sink.running(chat).as_ref() != Some(&running) {
                return Err(HandOffError::NoTurn);
            }
            let known = self.turn_of(chat, &root)?;
            let opened = known.is_none();
            let from = match known {
                Some(turn) if turn.state == TurnState::Running => turn,
                // It ended, and the host goes on with it: the same limits.
                Some(turn)
                    if goes_on && matches!(turn.state, TurnState::Done | TurnState::Failed) =>
                {
                    turn
                }
                Some(_) => return Err(HandOffError::NoTurn),
                // A group's turn whose group is gone.
                None if is_engine_turn(&root) => return Err(HandOffError::NoTurn),
                None => self.store.open_own_turn(
                    target(&crew, &asker.id)?,
                    chat,
                    &root,
                    OWN_HOP_CAP,
                    now(),
                )?,
            };
            // Before anything else can fail: its end is not missed then.
            let over = (goes_on || from.is_own()) && !self.sink.follow(chat, &root);
            if opened && over {
                self.store
                    .finish(&from.id, TurnState::Running, End::Stopped, now())?;
                return Err(HandOffError::NoTurn);
            }
            let group = group_of(&crew, &from)?;
            let barred = barred(group, asker, to);
            // A turn that ended has no more reply that could say it instead,
            // and nobody outside the group gets one.
            let answers = from.state == TurnState::Running && barred != Some(Refused::NotInGroup);
            if answers && self.store.waits_for(&from)?.as_ref() == Some(&to.id) {
                log::info!(
                    "[crew-rooms] turn {} of {} may not go back to {}, who waits for it",
                    from.id,
                    asker.id,
                    to.id
                );
                return Ok(HandedOff {
                    turn: None,
                    refused: Some(Refused::WaitsForYou),
                    left: self.store.hand_offs_left(&from, hop_cap(group))?,
                    dropped: Vec::new(),
                });
            }
            let ask = Ask {
                target: target(&crew, &to.id)?,
                title,
                message,
                chat_turn: &running.turn,
                barred,
            };
            let handed = self.store.hand_off(&from, ask, hop_cap(group), now())?;
            (from, handed)
        };
        if let Some(group) = &from.group_id {
            self.keep_only_in_a_group(group)?;
        }
        if let Some(turn) = &handed.turn {
            log_turn("handed off", turn);
        }
        for turn in &handed.dropped {
            log_turn("dropped", turn);
        }
        let changed: Vec<Turn> = handed.turn.iter().chain(&handed.dropped).cloned().collect();
        self.send_changes(&changed);
        self.wake();
        Ok(handed)
    }

    /// Lets the members go on after the limit that the turn `id` told about.
    /// Answers the new turn, also when `command` queued it before.
    pub fn go_on(&self, id: &str, command: Option<&str>) -> Result<Turn, RoomError> {
        if let Some(command) = command {
            if let Some(turn) = self.store.went_on(id, command)? {
                return Ok(turn);
            }
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let cap = self.store.turn(id)?.ok_or(RoomError::TurnNotFound)?;
        let refused = RoomError::TurnState(
            "only a turn that reached the hand-off limit can go on, and only once",
        );
        if !cap.can_continue {
            return Err(refused);
        }
        let crew = self.crew.state();
        check_group(&crew, &cap)?;
        let member = target(&crew, &cap.member_id)?;
        let more = hop_cap(group_of(&crew, &cap)?);
        let Some(changed) = self.store.go_on(&cap, member, more, command, now())? else {
            // The same command may have come twice at once.
            let same = command.map(|command| self.store.went_on(id, command));
            return same.transpose()?.flatten().ok_or(refused);
        };
        if let Some(group) = &cap.group_id {
            self.keep_only_in_a_group(group)?;
        }
        let Some(turn) = changed.first().cloned() else {
            return Err(RoomError::TurnNotFound);
        };
        log_turn("queued", &turn);
        self.send_changes(&changed);
        if let Err(error) = self.jobs_may_hand_off(&cap.request_id) {
            log::warn!("[crew-rooms] a work still stands still after its limit: {error}");
        }
        self.wake();
        Ok(turn)
    }

    /// Stops the open turns in `scope` and what the chats still do for its
    /// ended ones, and nobody is told how the hand-offs below them ended.
    /// Answers how many turns were open. The chats are cancelled also when
    /// something could not be saved.
    pub(super) fn stop(&self, scope: Scope<'_>) -> rusqlite::Result<usize> {
        let works = self.stop_works(scope);
        let forgot = self.store.forget(scope);
        let stopped = self.end_open(scope, |_| Some(End::Stopped));
        for (chat, root) in works.iter().flatten() {
            self.cancel_work(chat, root);
        }
        self.wake();
        works?;
        forgot?;
        stopped
    }

    /// Marks the work in `scope` that [`Self::end_open`] does not cancel: that
    /// of the members' own turns, of turns that ended and go on, and late work.
    /// Answers its chats and first turns.
    fn stop_works(&self, scope: Scope<'_>) -> rusqlite::Result<Vec<(String, String)>> {
        if let Scope::Job { work, answers_on } = scope {
            return self.stop_works_of(work, answers_on);
        }
        let mut works = Vec::new();
        // Under the lock: what such a turn hands off is stored before this
        // and stops too, or is refused.
        let _active = self.active.lock();
        for (chat, root) in self.sink.open_works() {
            if self.is_late_in_scope(&chat, scope)? {
                self.sink.stop(&chat, &root);
                works.push((chat, root));
                continue;
            }
            let Some(turn) = self.turn_of(&chat, &root)? else {
                continue;
            };
            if !self.waits_for(&turn, &chat, &root) && self.store.is_in(scope, &turn)? {
                self.sink.stop(&chat, &root);
                works.push((chat, root));
            }
        }
        Ok(works)
    }

    /// Whether the engine waits for `turn`, which began the work `root` of
    /// `chat`, and so cancels it itself. Its end may not be saved yet while the
    /// chat goes on with it.
    pub(super) fn waits_for(&self, turn: &Turn, chat: &str, root: &str) -> bool {
        turn.state == TurnState::Running && !turn.is_own() && !self.sink.goes_on(chat, root)
    }

    /// The row of the turn `root` of `chat`: one of the engine's, or one that
    /// began in the member's own chat and handed work off.
    pub(super) fn turn_of(&self, chat: &str, root: &str) -> rusqlite::Result<Option<Turn>> {
        if let Some(id) = turn_of_chat_turn(root) {
            if let Some(turn) = self.store.turn(id)? {
                return Ok(Some(turn));
            }
        }
        self.store.own_turn(chat, root)
    }

    /// A retry is refused where nobody could be told about it: outside its
    /// request's limits, or in a member's own chat. Late work has no text that
    /// could be sent again, and what follows a round is on the card of its job.
    pub(super) fn check_retry(&self, turn: &Turn) -> Result<(), RoomError> {
        if turn.work_id.is_some() {
            return Err(RoomError::TurnState(
                "this is a round of a job; let the job go on from its card",
            ));
        }
        if turn.is_own() {
            return Err(RoomError::TurnState(
                "this turn began in the member's own chat; write there again",
            ));
        }
        if turn.follows.is_some() {
            return Err(RoomError::TurnState(
                "nobody asked for this; it only went on with an earlier turn",
            ));
        }
        if turn.quiet {
            return Err(RoomError::TurnState(
                "the member had only heard the message, and nothing of this turn is shown",
            ));
        }
        let capped = self.store.is_capped(&turn.request_id)?;
        match turn.cause {
            Cause::Handoff | Cause::Replies if capped => Err(RoomError::TurnState(
                "the members reached the hand-off limit; let them go on first",
            )),
            Cause::Cap if !capped => {
                Err(RoomError::TurnState("the members went on after this limit"))
            }
            _ => Ok(()),
        }
    }

    /// Stores and queues what the ended turns lead to. Answers whether it all
    /// was saved; the next round tries again.
    pub(super) fn follow_up(&self, crew: &CrewState) -> bool {
        let done = self
            .end_own_turns()
            .and_then(|()| self.tell_askers(crew))
            .and_then(|()| self.tell_limits(crew))
            .and_then(|()| self.see_to_answers(crew));
        if let Err(error) = &done {
            log::warn!("[crew-rooms] what follows the ended turns was not saved: {error}");
        }
        done.is_ok()
    }

    /// Ends the rows of the turns that ended in the members' own chats, stops
    /// what a cancelled turn asked for, and tells the jobs that go on there.
    fn end_own_turns(&self) -> rusqlite::Result<()> {
        let mut done = Ok(());
        let mut kept: Vec<EndedWork> = Vec::new();
        let mut left = self.sink.take_ended().into_iter();
        while let Some(mut ended) = left.next() {
            if ended.followed {
                match self.end_work(&ended) {
                    Ok(is_saved) => ended.followed = !is_saved,
                    Err(error) => done = Err(error),
                }
            }
            // The chat went on with it since: only its last end counts, unless a
            // person stopped it before.
            let mut later = left.as_slice().iter();
            let is_same = |other: &EndedWork| other.chat == ended.chat && other.root == ended.root;
            if ended.how != How::Cancelled && later.any(|other| !other.heard && is_same(other)) {
                ended.heard = true;
            }
            // In order: a job hears of no turn before it heard of the one before.
            let waits = |other: &EndedWork| other.chat == ended.chat && !other.heard;
            if !ended.heard && !kept.iter().any(waits) {
                ended.heard = self.job_hears(&ended).unwrap_or_else(|error| {
                    log::warn!("[crew-rooms] a work did not hear of a turn's end: {error}");
                    false
                });
            }
            if ended.followed || !ended.heard {
                kept.push(ended);
            }
        }
        self.sink.keep_ended(kept);
        done
    }

    /// Answers `false` when it has to wait for the end of the turn itself.
    fn end_work(&self, ended: &EndedWork) -> rusqlite::Result<bool> {
        let Some(turn) = self.turn_of(&ended.chat, &ended.root)? else {
            return Ok(true);
        };
        if turn.is_own() {
            let end = match ended.how {
                How::Done => End::Done(None),
                How::Cancelled => End::Stopped,
                How::Failed => End::Failed("turn_failed"),
                How::InCircles(times) => End::InCircles(times),
                How::MoveFailed => End::Failed(MOVE_FAILED),
            };
            let saved = self
                .store
                .finish(&turn.id, TurnState::Running, end, now())?;
            if let Some(turn) = &saved {
                log_turn("ended", turn);
            }
        } else if turn.state == TurnState::Running {
            // The engine saves the end of this one itself, and wakes the
            // queue then.
            return Ok(ended.how != How::Cancelled);
        }
        if ended.how == How::Cancelled {
            self.stop(Scope::Turn(&turn.id))?;
        }
        Ok(true)
    }

    /// `turn` was ended by its chat. When it was cancelled there, what it
    /// asked for stops as well.
    pub(super) fn ended_here(&self, turn: &Turn) -> rusqlite::Result<()> {
        if turn.state == TurnState::Stopped {
            self.stop(Scope::Turn(&turn.id))?;
        }
        Ok(())
    }

    fn tell_askers(&self, crew: &CrewState) -> rusqlite::Result<()> {
        loop {
            let mut skipped = false;
            for asker in self.store.to_tell()? {
                // First a job there hears how it ended: the answers are its
                // next round.
                let chat = asker.chat_id.as_ref();
                // The transcript waits two hours for a round, which may take
                // longer.
                let is_open = |chat: &String| {
                    asker.work_id.is_some() && self.sink.open_root(chat) == asker.chat_turn_id
                };
                if chat.is_some_and(|chat| is_open(chat) || self.sink.has_unheard(chat)) {
                    continue;
                }
                let Some(member) = still_there(crew, &asker) else {
                    self.store.tell_nobody(&asker.id)?;
                    skipped = true;
                    continue;
                };
                if let Some(turn) = self.store.queue_replies(&asker, member, now())? {
                    self.queued(&turn);
                }
            }
            // Who asked an asker that is gone does not wait for it any more.
            if !skipped {
                return Ok(());
            }
        }
    }

    /// The group's lead tells the user about a reached limit, or else who
    /// had the first turn.
    fn tell_limits(&self, crew: &CrewState) -> rusqlite::Result<()> {
        for first in self.store.caps_due()? {
            let lead = first
                .group_id
                .as_deref()
                .and_then(|id| crew.group(id)?.lead.as_deref())
                .and_then(|id| target(crew, id).ok());
            let member = lead.or_else(|| still_there(crew, &first));
            if let Some(turn) = self.store.queue_cap(&first, member, now())? {
                self.queued(&turn);
            }
        }
        Ok(())
    }

    pub(super) fn queued(&self, turn: &Turn) {
        log_turn("queued", turn);
        self.send_changes(std::slice::from_ref(turn));
        if let Some(work) = &turn.work_id {
            send_works(
                &self.relay,
                &self.store,
                std::slice::from_ref(work),
                Vec::new(),
            );
        }
    }

    /// What the agent reads in `chat`, and what its transcript keeps. The agent
    /// gets the whole request also when it is tried again, because nobody can
    /// know what it kept of the first try; the transcript has it already. A chat
    /// that did not get the first try, or has nothing of the work the turn goes
    /// on with, is told all of it.
    pub(super) fn texts(&self, turn: &Turn, chat: &str) -> Result<(String, String), &'static str> {
        let unreadable = |error: rusqlite::Error| {
            log::warn!("[crew-rooms] turn {} could not be read: {error}", turn.id);
            "turn_failed"
        };
        let crew = self.crew.state();
        let group = group_of(&crew, turn).map_err(|_| "group_deleted")?;
        let name = group.map(|group| group.name.as_str());
        let left = self
            .store
            .hand_offs_left(turn, hop_cap(group))
            .map_err(unreadable)?;
        let waits = self.store.waits_for(turn).map_err(unreadable)?;
        let mut others = askable(&crew, group, &turn.member_id);
        others.retain(|other| waits.as_ref() != Some(&other.id));
        let may_ask = text::may_ask(left, &others);
        let round = self.round_of(turn).map_err(unreadable)?;
        let job = (turn.cause == Cause::Message).then(|| self.job_text(chat));
        let (told, record) = match turn.cause {
            Cause::Message => {
                let message = self
                    .store
                    .message_text(&turn.request_id)
                    .map_err(unreadable)?
                    .ok_or("turn_failed")?;
                let record = match name {
                    Some(name) => text::message_text(name, &message),
                    None => message,
                };
                let by_routine = text::by_routine(turn);
                let who_answers = self
                    .who_answers_text(turn, chat, &crew, group)
                    .map_err(unreadable)?;
                let of_ai = self.of_ai(&turn.request_id).map_err(unreadable)?;
                let mut lines: Vec<&str> = by_routine.as_deref().into_iter().chain(of_ai).collect();
                lines.push(&may_ask);
                lines.extend(who_answers.as_deref());
                (text::hand_offs_block(&lines), record)
            }
            Cause::Handoff => (
                text::hand_offs_block(&[&text::asked_by(turn), &may_ask]),
                text::hand_off_text(name, turn),
            ),
            Cause::Replies => {
                let answers = self.store.reported_by(turn).map_err(unreadable)?;
                match &round {
                    // Nothing was handed off before it.
                    Some(round) if answers.is_empty() => (
                        text::hand_offs_block(&[&may_ask]),
                        text::round_text(name, &round.work),
                    ),
                    _ => (
                        format!(
                            "{}\n{}",
                            text::hand_offs_block(&[text::answers_are_in(group), &may_ask]),
                            text::answers(&answers)
                        ),
                        text::replies_text(name, &answers),
                    ),
                }
            }
            Cause::Cap => {
                let answers = self.store.reported_by(turn).map_err(unreadable)?;
                let asked = self.store.asked_in(&turn.request_id).map_err(unreadable)?;
                (
                    format!(
                        "{}\n{}",
                        text::hand_offs_block(&[&text::limit_reached(&asked)]),
                        text::answers(&answers)
                    ),
                    text::limit_text(name, &asked, &answers),
                )
            }
            Cause::Continue => (
                text::hand_offs_block(&[&may_ask]),
                text::go_on_text(name, turn.hop_cap.saturating_sub(turn.hop)),
            ),
        };
        let about = match group {
            Some(group) => {
                let topic = self.topic_text(turn, chat).map_err(unreadable)?;
                let missed = self
                    .store
                    .recent(turn, chat, text::MAX_RECENT)
                    .map_err(unreadable)?;
                let also_asked = if turn.may_pass {
                    // Who decides by itself is told more of them, below.
                    Vec::new()
                } else {
                    self.store.also_asked(turn, chat).map_err(unreadable)?
                };
                let block = text::group_block(group, &missed, &also_asked);
                format!("{topic}{block}\n")
            }
            None => String::new(),
        };
        let first = self.store.goes_on_with(turn, chat).map_err(unreadable)?;
        let first = match first {
            Some(first) => self.first_request(&first, name).map_err(unreadable)?,
            None => String::new(),
        };
        let job = round.as_ref().map(text::round_block).or(job.flatten());
        let job = job.map_or_else(String::new, |job| format!("{job}\n"));
        let content = format!("{about}{first}{job}{told}\n{record}");
        let tried_in = self.store.tried_in(turn).map_err(unreadable)?;
        if tried_in.as_deref() != Some(chat) {
            return Ok((content, record));
        }
        let again = text::hand_offs_block(&[text::TRY_AGAIN]);
        Ok((format!("{again}\n{content}"), text::tried_again_text(name)))
    }

    /// What `first`, which began the work, was asked, for a chat without it.
    /// Empty for work of the member's own chat, whose text is only there.
    fn first_request(&self, first: &Turn, group: Option<&str>) -> rusqlite::Result<String> {
        let asked = match first.cause {
            Cause::Handoff => {
                let from = text::asked_by(first);
                let block = text::hand_offs_block(&[text::NOT_IN_THIS_CHAT, &from]);
                format!("{block}\n{}\n", text::hand_off_text(group, first))
            }
            _ => match (self.store.message_text(&first.request_id)?, group) {
                (Some(message), Some(group)) => {
                    let of_ai = self.of_ai(&first.request_id)?;
                    let lines: Vec<&str> =
                        [text::NOT_IN_THIS_CHAT].into_iter().chain(of_ai).collect();
                    format!(
                        "{}\n{}\n",
                        text::hand_offs_block(&lines),
                        text::message_text(group, &message)
                    )
                }
                _ => String::new(),
            },
        };
        Ok(asked)
    }

    /// What the host says of the message `id`, if an AI wrote something of it.
    fn of_ai(&self, id: &str) -> rusqlite::Result<Option<&'static str>> {
        Ok(self.store.pressed_text(id)?.map(|_| text::OF_AI))
    }
}

fn invalid(message: impl Into<String>) -> RoomError {
    RoomError::Invalid(message.into())
}

/// The one member with the id or the exact name `to`.
fn named<'a>(crew: &'a CrewState, to: &str) -> Result<&'a CrewMember, RoomError> {
    if let Some(member) = crew.member(to) {
        return Ok(member);
    }
    let mut with_name = crew.members.iter().filter(|member| member.name == to);
    match (with_name.next(), with_name.next()) {
        (Some(member), None) => Ok(member),
        (Some(_), Some(_)) => Err(invalid(
            "more than one crew member has that name; use the member's id",
        )),
        (None, _) => Err(invalid(
            "no crew member has that id or name; use an id you were given",
        )),
    }
}

/// The group `turn` belongs to, if any.
pub(super) fn group_of<'a>(
    crew: &'a CrewState,
    turn: &Turn,
) -> Result<Option<&'a CrewGroup>, CrewError> {
    let Some(id) = &turn.group_id else {
        return Ok(None);
    };
    let group = crew.group(id);
    group
        .map(Some)
        .ok_or_else(|| CrewError::UnknownGroup(id.clone()))
}

/// Refuses new work for `turn`'s member in a group that takes none, or that
/// the member left.
pub(super) fn check_group(crew: &CrewState, turn: &Turn) -> Result<(), RoomError> {
    let Some(group) = group_of(crew, turn)? else {
        return Ok(());
    };
    if group.archived {
        return Err(RoomError::Archived);
    }
    if !group.members.contains(&turn.member_id) {
        return Err(invalid("the member is no longer in the group"));
    }
    Ok(())
}

/// How many hand-offs in a row a request takes.
pub(super) fn hop_cap(group: Option<&CrewGroup>) -> u32 {
    group.map_or(OWN_HOP_CAP, |group| u32::from(group.hop_cap))
}

/// In a group anyone may ask anyone in it; elsewhere a member asks its
/// teammates.
fn barred(group: Option<&CrewGroup>, asker: &CrewMember, to: &CrewMember) -> Option<Refused> {
    match group {
        Some(group) => (!group.members.contains(&to.id)).then_some(Refused::NotInGroup),
        None => (!asker.can_ask.contains(&to.id)).then_some(Refused::NotTeammate),
    }
}

/// Whom `member` may ask in a turn of `group`, or outside one.
fn askable<'a>(
    crew: &'a CrewState,
    group: Option<&CrewGroup>,
    member: &str,
) -> Vec<&'a CrewMember> {
    let ids = match (group, crew.member(member)) {
        (Some(group), _) => group.members.as_slice(),
        (None, Some(member)) => member.can_ask.as_slice(),
        (None, None) => &[],
    };
    ids.iter()
        .filter(|id| *id != member)
        .filter_map(|id| crew.member(id))
        .collect()
}

/// The member of `turn`, unless that hire was let go or left the group.
pub(super) fn still_there(crew: &CrewState, turn: &Turn) -> Option<Target> {
    let member = hired(crew, turn)?;
    let group = group_of(crew, turn).ok()?;
    if group.is_some_and(|group| !group.members.contains(&member.id)) {
        return None;
    }
    target(crew, &member.id).ok()
}
