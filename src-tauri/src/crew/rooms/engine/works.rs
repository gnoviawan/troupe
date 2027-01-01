//! The rounds with which a member goes on with a job by itself until it is
//! done ([`crate::crew::rooms::works`]).
//!
//! A round is a turn in the queue like every other one the host begins: it goes
//! on with the turn before it, in the same chat and for the same request. So
//! who may act without asking, who goes first, what a restart does and what a
//! stop reaches is not said again here.
//!
//! Each look at the queue goes by what the store and the chats say then:
//! - [`RoomsEngine::job_hears`]: a turn of the chat ended, and the job hears how,
//! - [`RoomsEngine::follow_job`]: the card says what the job is on, and the next
//!   round begins, unless [`RoomsEngine::why_not_now`] knows a reason.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use troupe_protocol::ws::{CrewWorkPhase, CrewWorkState, CrewWorkWhy};

use super::hand_offs::{group_of, hop_cap};
use super::works_after::{begins_at, LIMIT_IS_TOLD};
use super::{log_turn, now, target, RoomsEngine, Scope, ROUND};
use crate::acp::chat_turn::live_owner;
use crate::acp::config::SessionId;
use crate::crew::post::is_paused;
use crate::crew::rooms::model::{chat_turn_id, is_engine_turn, End, Turn, TurnState, OWN_HOP_CAP};
use crate::crew::rooms::sink::{EndedWork, How};
use crate::crew::rooms::store::STILL_WORKING;
use crate::crew::rooms::works::{LastLook, Step, Telling, TurnEnd, Work, WorkError};
use crate::crew::rooms::{installed, text, watch};
use crate::crew::store::now_ms;
use crate::crew::CrewState;

/// The host stopped in the middle of a turn. What that turn did by then is not
/// known, so the person is asked. After a restart more may be known, see
/// [`RoomsEngine::knows_what_was_left`].
pub(super) const CUT_OFF: TurnEnd = TurnEnd::CutOff {
    may_have_acted: true,
};

/// Why the next round does not begin now.
struct NotNow {
    /// What the card says meanwhile.
    phase: Option<CrewWorkPhase>,
    /// When to look again, if nothing wakes the queue before.
    look_in: Duration,
}

impl NotNow {
    const fn because(phase: Option<CrewWorkPhase>) -> Self {
        Self {
            phase,
            look_in: ROUND,
        }
    }
}

impl RoomsEngine {
    /// Tells the job that goes on in the chat of `ended` how that turn ended.
    /// `false` when it cannot be told yet: the chat still works on it.
    pub(super) fn job_hears(&self, ended: &EndedWork) -> Result<bool, WorkError> {
        let Some(is_its) = self.job_takes(ended)? else {
            return Ok(false);
        };
        if !is_its && ended.held_back {
            // The job was over before it heard of it.
            let is_stop = ended.how == How::Cancelled || self.is_of_a_stopped_job(&ended.root)?;
            let how = match ended.how {
                _ if is_stop => TurnEnd::Stopped,
                _ if ended.at_limit.is_some() => TurnEnd::AiLimit { until: None },
                How::InCircles(times) => TurnEnd::InCircles(times),
                How::Failed | How::MoveFailed => TurnEnd::Failed,
                How::Done | How::Cancelled => TurnEnd::Finished,
            };
            self.tell(&ended.chat, ended.root.clone(), Telling::OfTheTurn, how);
        }
        Ok(true)
    }

    /// Whether `turn` was one of a job that a person stopped. Nobody has to hear
    /// that it finished then, however it ended.
    fn is_of_a_stopped_job(&self, turn: &str) -> rusqlite::Result<bool> {
        let is_its = |work: &Work| {
            let mut turns = work.round_turns.iter().chain([&work.turn_id]);
            turns.any(|its| its == turn)
        };
        let mut works = self.store.works()?.into_iter();
        Ok(works.any(|work| work.is_stopped() && is_its(&work)))
    }

    /// [`Self::job_hears`]. Answers whether `ended` was the business of a job;
    /// `None` when that is not known yet.
    fn job_takes(&self, ended: &EndedWork) -> Result<Option<bool>, WorkError> {
        let EndedWork { chat, root, .. } = ended;
        let works = self.store.open_works()?;
        let mut works = works.iter().filter(|work| work.chat_id == *chat);
        let Some(work) = works.find(|work| work.is_running() || work.is_asking()) else {
            return Ok(Some(false));
        };
        // What a sub-agent reports belongs to the same turn. A stop does not wait
        // for that: the person means the job.
        let is_stop =
            ended.how == How::Cancelled && (work.last_turn() == root || work.turn_id == *root);
        let is_open = self.sink.open_root(chat).as_ref() == Some(root) || has_helpers(self, chat);
        if is_open && !is_stop {
            return Ok(None);
        }
        // Who only heard a message of the group and left nothing behind gave no answer
        // to what the job asks. That is known once the engine saved the end.
        if work.wish.is_none() {
            let heard = self.turn_of(chat, root)?.filter(|turn| turn.may_pass);
            match heard.map(|turn| (turn.state, turn.quiet)) {
                Some((TurnState::Running, _)) => return Ok(None),
                Some((_, true)) => return Ok(Some(false)),
                _ => {}
            }
        }
        let mut is_round = work.open_round.as_ref() == Some(root);
        if let Some(round) = work.open_round.as_ref().filter(|_| !is_round) {
            if !ended.by_person {
                return Ok(Some(false));
            }
            let row = self.turn_of(chat, round)?;
            match row.map(|row| row.state) {
                // The person's message went first, and what came of it decides
                // about the round.
                Some(TurnState::Queued) => self.take_round_back(work)?,
                Some(TurnState::Running) if self.sink.open_root(chat).as_ref() != Some(round) => {
                    return Ok(None);
                }
                _ => return Ok(Some(false)),
            }
        } else if work.is_running() && work.ended_turn.as_ref() == Some(root) {
            // It went on after its end was told, and is over again.
            self.work_goes_on(&work.id, root)?;
            is_round = work.last_turn() == root;
        }
        // A person may have written into a turn that the host began, a routine's
        // for example. What the member then told of the job is of that turn.
        let is_told = ended.by_person || work.wish.is_some();
        if !is_round && !is_told {
            return Ok(Some(false));
        }
        let row = self.turn_of(chat, root)?;
        let how = self.how_it_ended(Some(ended.how), row.as_ref())?;
        let Some(how) = self.with_its_limit(ended, how) else {
            return Ok(None);
        };
        let heard = self.work_turn_over(chat, root, is_told, how)?;
        Ok(Some(heard.is_some()))
    }

    /// How a turn of a job ended: as its chat said, or without that as its
    /// `row` says. What else is known about an end belongs here.
    pub(super) fn how_it_ended(
        &self,
        how: Option<How>,
        row: Option<&Turn>,
    ) -> rusqlite::Result<TurnEnd> {
        let state = row.map(|row| row.state);
        let reason = row.and_then(|row| row.reason.as_deref());
        let end = match (how, state) {
            (Some(How::Done), _) | (None, Some(TurnState::Done)) => TurnEnd::Finished,
            (Some(How::Cancelled), _) | (None, Some(TurnState::Stopped)) => TurnEnd::Stopped,
            (Some(How::InCircles(times)), _) => TurnEnd::InCircles(times),
            (Some(How::Failed | How::MoveFailed), _) => TurnEnd::Failed,
            (None, None) => CUT_OFF,
            (None, Some(_)) if matches!(reason, Some("host_stopped" | STILL_WORKING)) => CUT_OFF,
            (None, Some(_)) => row
                .and_then(|row| row.times)
                .map_or(TurnEnd::Failed, TurnEnd::InCircles),
        };
        // The limit also stops the rounds that wait.
        let never_began = how.is_none() && row.is_some_and(|row| row.chat_turn_id.is_none());
        if end == TurnEnd::Finished || (end == TurnEnd::Stopped && never_began) {
            if let Some(row) = row {
                if self.store.is_capped(&row.request_id)? {
                    return Ok(TurnEnd::HandOffLimit);
                }
            }
        }
        Ok(end)
    }

    /// Has every job that goes on show what it is on, and begins the rounds
    /// that are due. Answers when to look again; `None` when no job goes on.
    pub(super) fn follow_jobs(&self, crew: &CrewState) -> Option<Duration> {
        let works = match self.store.open_works() {
            Ok(works) => works,
            Err(error) => {
                log::warn!("[crew-rooms] the works could not be read: {error}");
                return Some(ROUND);
            }
        };
        let look_in = works.iter().filter_map(|work| {
            let followed = if work.is_running() {
                self.follow_job(crew, work).map(Some)
            } else {
                // What the member asked may be answered, once the job hears it.
                self.follow_limit(work).map(|()| None)
            };
            let look_in = followed.unwrap_or_else(|error| {
                log::warn!("[crew-rooms] work {} does not go on: {error}", work.id);
                Some(ROUND)
            });
            let unheard = self.sink.has_unheard(&work.chat_id);
            let limit_is_told = unheard.then_some(LIMIT_IS_TOLD);
            look_in.into_iter().chain(limit_is_told).min()
        });
        look_in.chain(self.send_pushes()).min()
    }

    fn follow_job(&self, crew: &CrewState, work: &Work) -> Result<Duration, WorkError> {
        if !self.knows_what_was_left(work)? {
            return Ok(ROUND);
        }
        let chat = work.chat_id.as_str();
        if let Some(at) = self.sink.resumes_at(chat) {
            self.waits_for_limit(crew, work, at)?;
            return Ok(ROUND);
        }
        let again = self.sink.running(chat).and_then(|running| running.root);
        if again.is_some() && again == work.ended_turn {
            self.work_goes_on(&work.id, work.ended_turn.as_deref().unwrap_or_default())?;
            self.wake();
            return Ok(ROUND);
        }
        if let Some(round) = &work.open_round {
            self.follow_round(crew, work, round)?;
            return Ok(ROUND);
        }
        let is_held = work.state == CrewWorkState::Waiting && self.is_held(crew, work)?;
        if is_held != work.is_held {
            self.work_is_held(&work.id, is_held)?;
        }
        if let Some(not_now) = self.why_not_now(crew, work)? {
            self.work_is_in(&work.id, not_now.phase)?;
            return Ok(not_now.look_in);
        }
        if work.wish.is_some() {
            // The member spoke of the job in a turn that has no end: the host
            // stopped there.
            self.work_hears(&work.id, CUT_OFF)?;
        } else {
            self.begin_round(crew, work)?;
        }
        Ok(ROUND)
    }

    /// Says on the card what the round `round` of `work` is on, or ends it when
    /// its row did without a word from the chat.
    pub(super) fn follow_round(
        &self,
        crew: &CrewState,
        work: &Work,
        round: &str,
    ) -> Result<(), WorkError> {
        let chat = work.chat_id.as_str();
        // Read first: a turn that ended in its chat was heard there before.
        let row = self.turn_of(chat, round)?;
        let phase = if self.sink.open_root(chat).as_deref() == Some(round) {
            Some(if self.relay.waits_for_user(chat) {
                CrewWorkPhase::NeedsYou
            } else if work.last_look == LastLook::Due {
                CrewWorkPhase::LastLook
            } else {
                CrewWorkPhase::Round
            })
        } else {
            match row.as_ref().map(|row| row.state) {
                // It is taken back once the message is answered.
                Some(TurnState::Queued) if self.sink.is_on_persons_work(chat) => {
                    Some(CrewWorkPhase::YourMessage)
                }
                Some(TurnState::Queued) => {
                    (!is_paused(crew, &work.member_id)).then_some(CrewWorkPhase::FreePlace)
                }
                Some(TurnState::Running) => None,
                // Only a sub-agent still works on it, which is not the time that
                // the person allowed.
                _ if self.sink.has_unheard(chat) => {
                    let asks = self.relay.waits_for_user(chat);
                    asks.then_some(CrewWorkPhase::NeedsYou)
                }
                _ => {
                    let how = self.how_it_ended(None, row.as_ref())?;
                    self.work_turn_over(chat, round, false, how)?;
                    self.wake();
                    return Ok(());
                }
            }
        };
        self.work_is_in(&work.id, phase)
    }

    /// Why the next round of `work` does not begin now. Every reason to hold it
    /// back is here, and the job goes on once there is none.
    fn why_not_now(&self, crew: &CrewState, work: &Work) -> Result<Option<NotNow>, WorkError> {
        let chat = work.chat_id.as_str();
        // A person's message comes first, also one that only waits.
        let is_answering = self.sink.is_on_persons_work(chat)
            && self.sink.open_root(chat).as_ref() != Some(&work.turn_id);
        if is_answering || self.is_person_waiting(work)? {
            return Ok(Some(NotNow::because(Some(CrewWorkPhase::YourMessage))));
        }
        let is_quiet = !self.sink.is_busy(chat)
            && self.sink.open_root(chat).is_none()
            && !self.sink.has_unheard(chat)
            && !has_helpers(self, chat);
        if !is_quiet || self.is_held(crew, work)? {
            return Ok(Some(NotNow::because(None)));
        }
        let due = begins_at(work);
        if let Some(left @ 1..) = due.and_then(|at| at.checked_sub(now_ms())) {
            return Ok(Some(NotNow {
                phase: None,
                look_in: Duration::from_millis(left),
            }));
        }
        Ok(None)
    }

    /// Whether `work` stands still until something else than the time changes.
    /// "Look now" is not offered then.
    fn is_held(&self, crew: &CrewState, work: &Work) -> rusqlite::Result<bool> {
        if work.is_paused(crew) {
            return Ok(true);
        }
        // What the job handed to others comes back as its next round.
        let Some(first) = self.turn_of(&work.chat_id, &work.turn_id)? else {
            return Ok(false);
        };
        Ok(!self.store.open_turns(Scope::Turn(&first.id))?.is_empty())
    }

    fn is_person_waiting(&self, work: &Work) -> rusqlite::Result<bool> {
        let place = self.crew.place_of(&work.chat_id);
        for turn in self.store.queued()? {
            let is_its = turn.is_by_person() && turn.member_id == work.member_id;
            if is_its && Some(self.place_for(&turn)?) == place {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn begin_round(&self, crew: &CrewState, work: &Work) -> Result<(), WorkError> {
        // One that was let go: the next look ends the job.
        let Ok(member) = target(crew, &work.member_id) else {
            return Ok(());
        };
        let Some(before) = self.last_row(crew, work)? else {
            log::warn!("[crew-rooms] what work {} goes on with is gone", work.id);
            let why = CrewWorkWhy::ChatGone;
            if let Some(ended) = self.close_work(&work.id, why)? {
                let (id, telling) = (ended.notice_id(), Step::End(why).telling());
                self.tell(&ended.chat_id, id, telling, TurnEnd::Finished);
            }
            return Ok(());
        };
        if self.store.is_capped(&before.request_id)? {
            return self.work_hears(&work.id, TurnEnd::HandOffLimit);
        }
        let Some(turn) = self.store.queue_round(&work.id, &before, member, now())? else {
            return Ok(());
        };
        if let Some(group) = &turn.group_id {
            self.keep_only_in_a_group(group)?;
        }
        self.queued(&turn);
        // The look after this one says whether it waits for a place.
        self.wake();
        Ok(())
    }

    /// The row of the turn that the next round of `work` goes on with. A turn
    /// that began in the member's own chat gets one here, as with a hand-off.
    fn last_row(&self, crew: &CrewState, work: &Work) -> Result<Option<Turn>, WorkError> {
        let (chat, last) = (work.chat_id.as_str(), work.goes_on_from());
        if let Some(turn) = self.turn_of(chat, last)? {
            return Ok(Some(turn));
        }
        if work.group_id.is_some() {
            // An edited draft, for example, which the group knows by its answer.
            return Ok(self.store.newest_in(chat)?);
        }
        if is_engine_turn(last) {
            return Ok(None);
        }
        let member = target(crew, &work.member_id)?;
        let _active = self.active.lock();
        let opened = self
            .store
            .open_own_turn(member, chat, last, OWN_HOP_CAP, now())?;
        let ended = self
            .store
            .finish(&opened.id, TurnState::Running, End::Done(None), now())?;
        Ok(ended)
    }

    pub(super) fn take_round_back(&self, work: &Work) -> Result<(), WorkError> {
        let Some(turn) = self.store.take_round_back(&work.id, now())? else {
            return Ok(());
        };
        log_turn("taken back", &turn);
        if let Some(group) = turn.group_id.clone() {
            let id = turn.id.clone();
            watch::send_removed(&self.relay, &group, &id, vec![turn]);
            self.groups_changed();
        }
        Ok(())
    }

    /// A person stopped `work`: nothing works on it any more, neither its member
    /// nor a teammate it handed work to, nor a helper of one of them. While
    /// `answers_on`, the member heard of the stop in the turn that its chat runs,
    /// and finishes that; so does the first answer, which told of the job.
    pub(in crate::crew::rooms) fn stop_job(
        &self,
        work: &Work,
        answers_on: bool,
    ) -> rusqlite::Result<()> {
        // First, so that no helper's report begins a turn once the turns are over.
        self.stop_helpers(work);
        let answers_on = answers_on || self.is_in_first_answer(work)?;
        self.stop(Scope::Job { work, answers_on })?;
        Ok(())
    }

    /// Whether the turn that told of `work` still runs.
    fn is_in_first_answer(&self, work: &Work) -> rusqlite::Result<bool> {
        let (chat, first) = (work.chat_id.as_str(), work.turn_id.as_str());
        if work.last_turn() != first {
            return Ok(false);
        }
        Ok(match self.turn_of(chat, first)? {
            Some(row) => row.state == TurnState::Running,
            None => self.sink.running_turn(chat).as_deref() == Some(first),
        })
    }

    /// [`Self::stop_works`] for the job `work`. Also work that goes on with a
    /// turn of something else, when it is for one of the job.
    pub(super) fn stop_works_of(
        &self,
        work: &Work,
        answers_on: bool,
    ) -> rusqlite::Result<Vec<(String, String)>> {
        let mut works = Vec::new();
        // Under the lock, as there.
        let _active = self.active.lock();
        let mut job = turns_by_chat(work, self.store.turns_of_job(work)?);
        if answers_on {
            job.remove(&work.chat_id);
        }
        for (chat, root) in self.sink.open_works() {
            let its = job.get(&chat).zip(self.sink.works_for(&chat));
            let is_its = its.is_some_and(|(turns, works_for)| turns.contains(&works_for));
            let row = self.turn_of(&chat, &root)?;
            let is_waited_for = row.is_some_and(|row| self.waits_for(&row, &chat, &root));
            if is_its && !is_waited_for {
                self.sink.stop_with_job(&chat, &root);
                works.push((chat, root));
            }
        }
        Ok(works)
    }

    /// Stops the sub-agents that began in a turn of `work`, or got more to do
    /// there. Those that the person had begin elsewhere in the chats work on.
    fn stop_helpers(&self, work: &Work) {
        let turns = self.store.turns_of_job(work).unwrap_or_else(|error| {
            log::warn!("[crew-rooms] whom a stopped work asked is not known: {error}");
            Vec::new()
        });
        let subagents = crate::acp::orchestrator::installed();
        for (chat, turns) in turns_by_chat(work, turns) {
            if let Some(subagents) = &subagents {
                subagents.stop_work(&chat, &turns);
            }
            let Some(runtime) = self.runtime.get() else {
                continue;
            };
            let (acp, chat) = (self.acp.clone(), SessionId(chat));
            runtime.spawn(async move {
                let Some(agent) = live_owner(&acp, &chat).await else {
                    return;
                };
                acp.stop_subagents_in(&agent, chat.0, turns);
            });
        }
    }

    /// A person lets `work` go on, also past a hand-off limit that a stop left
    /// untold: there is no other place to allow more.
    pub(in crate::crew::rooms) fn lets_hand_off(&self, work: &Work) -> Result<(), WorkError> {
        let Some(last) = self.turn_of(&work.chat_id, work.goes_on_from())? else {
            return Ok(());
        };
        let more = hop_cap(group_of(&self.crew.state(), &last)?);
        if self.store.lift_untold_cap(&last.request_id, more)? {
            // The queue may have looked in between.
            self.jobs_may_hand_off(&last.request_id)?;
        }
        Ok(())
    }

    /// The jobs that stand still because `request` reached its hand-off limit go
    /// on, now that a person allowed more.
    pub(super) fn jobs_may_hand_off(&self, request: &str) -> Result<(), WorkError> {
        for work in self.store.open_works()? {
            if !work.halted_by_hand_offs() {
                continue;
            }
            let last = self.turn_of(&work.chat_id, work.goes_on_from())?;
            if last.is_some_and(|last| last.request_id == request) {
                self.work_may_hand_off(&work.id)?;
            }
        }
        Ok(())
    }

    /// The job that the round `turn` is of. `None` when that is not in it any
    /// more: it was stopped, and the host before its round was.
    pub(super) fn job_of(&self, id: &str, turn: &Turn) -> rusqlite::Result<Option<Work>> {
        let round = chat_turn_id(&turn.id);
        let work = self.store.work(id)?;
        Ok(work.filter(|work| work.open_round.as_ref() == Some(&round)))
    }

    /// The round that `turn` is and what the member has to know of the one
    /// before. `None` when `turn` is no round.
    pub(super) fn round_of(&self, turn: &Turn) -> rusqlite::Result<Option<text::Round>> {
        let Some(id) = &turn.work_id else {
            return Ok(None);
        };
        let Some(work) = self.store.work(id)? else {
            return Ok(None);
        };
        Ok(Some(text::Round {
            was_cut_off: work.was_cut_off,
            work,
        }))
    }
}

/// The ids that the turns of `work` have in their chats, by chat: those that it
/// names and `rows`.
fn turns_by_chat(work: &Work, rows: Vec<Turn>) -> BTreeMap<String, HashSet<String>> {
    let named = work.round_turns.iter().chain([&work.turn_id]);
    let mut chats: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    chats.insert(work.chat_id.clone(), named.cloned().collect());
    for row in rows {
        if let (Some(chat), Some(turn)) = (row.chat_id, row.chat_turn_id) {
            chats.entry(chat).or_default().insert(turn);
        }
    }
    chats
}

/// Whether a sub-agent of `chat` works, or its report is about to come.
fn has_helpers(engine: &RoomsEngine, chat: &str) -> bool {
    let subagents = crate::acp::orchestrator::installed();
    subagents.is_some_and(|subagents| subagents.has_work_for(chat))
        || !engine.sink.helpers_of(chat).is_empty()
}

/// What a member that a person writes to in `chat` is told of the job that goes
/// on there. `None` for a turn of the queue, whose texts say it already.
pub(crate) fn job_in(chat: &str, turn: Option<&str>) -> Option<String> {
    if turn.is_some_and(is_engine_turn) {
        return None;
    }
    installed()?.job_text(chat)
}

/// Whether a job of `chat` works or waits. One that stands still does neither.
pub(crate) fn has_job_that_goes_on(chat: &str) -> bool {
    let works = installed().map(|engine| engine.store.open_works());
    let works = works.transpose().unwrap_or_else(|error| {
        log::warn!("[crew-rooms] whether a chat has a job is not known: {error}");
        None
    });
    let mut works = works.into_iter().flatten();
    works.any(|work| work.chat_id == chat && work.is_running())
}

impl RoomsEngine {
    /// See [`job_in`].
    pub(super) fn job_text(&self, chat: &str) -> Option<String> {
        // Asked for each message of every chat, and most are no member's.
        self.crew.place_of(chat)?;
        let works = self.store.open_works().inspect_err(|error| {
            log::warn!("[crew-rooms] a chat is not told of its work: {error}");
        });
        let mut works = works.ok()?.into_iter().filter(|work| work.chat_id == chat);
        let work = works.find(|work| work.is_running() || work.is_asking())?;
        Some(text::job_block(&work))
    }
}
