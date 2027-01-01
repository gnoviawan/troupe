//! The ways in to a job: the member's call, the end of a turn, a press, and
//! what the crew does to it. Each is one change of the store, sent to the
//! watchers after it.

use troupe_protocol::ws::{CrewWorkAnswer, CrewWorkPhase, CrewWorkState, CrewWorkWhy};

use super::told::{hear, Heard, Seat, Told, WorkRefused};
use super::{send_works, Telling, TurnEnd, Work, ROUNDS_TO_PICK, UNANSWERED_MS};
use crate::crew::place::Place;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::store::Works;
use crate::crew::rooms::{began_on_phone, RoomsEngine};
use crate::crew::store::now_ms;
use crate::crew::CrewError;

/// A press on the card of a job.
#[derive(Debug, Clone, Copy)]
pub struct Press<'a> {
    pub work: &'a str,
    /// The `rev` of the card that was pressed.
    pub rev: u64,
    pub answer: CrewWorkAnswer,
    pub rounds: Option<u32>,
    pub command: Option<&'a str>,
}

/// Why a job did not change.
#[derive(Debug)]
pub enum WorkError {
    Room(RoomError),
    NotFound,
    /// The card was an older one, or takes that press no more. With the job as
    /// it is.
    Changed(Box<Work>),
    /// With the job that goes on in the chat.
    OtherRuns(Box<Work>),
    Refused(WorkRefused),
}

impl From<RoomError> for WorkError {
    fn from(error: RoomError) -> Self {
        Self::Room(error)
    }
}

impl From<CrewError> for WorkError {
    fn from(error: CrewError) -> Self {
        Self::Room(error.into())
    }
}

impl From<rusqlite::Error> for WorkError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Room(error.into())
    }
}

impl From<WorkRefused> for WorkError {
    fn from(refused: WorkRefused) -> Self {
        Self::Refused(refused)
    }
}

impl WorkError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Room(error) => error.code(),
            Self::NotFound => "not_found",
            Self::Changed(_) => "CREW_WORK_CHANGED",
            Self::OtherRuns(_) => "CREW_WORK_OTHER_RUNS",
            Self::Refused(refused) => refused.code(),
        }
    }
}

impl std::fmt::Display for WorkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Room(error) => write!(f, "{error}"),
            Self::NotFound => f.write_str("work not found"),
            Self::Changed(_) => f.write_str("the work changed meanwhile"),
            Self::OtherRuns(_) => f.write_str("another work goes on in this chat"),
            Self::Refused(refused) => f.write_str(refused.code()),
        }
    }
}

impl RoomsEngine {
    /// The member offers a job or says how far it is, in a turn that still runs.
    /// The person's words start it at once; without them it is an offer. It
    /// goes on once [`Self::work_turn_over`] hears of the turn's end.
    pub fn tell_work(&self, told: Told) -> Result<Heard, WorkError> {
        self.takes_work()?;
        let member = self.crew().member_working_in(&told.chat);
        let member = member.ok_or_else(|| CrewError::UnknownMember("of this chat".to_string()))?;
        let place = self.crew().place_of(&told.chat);
        let seat = Seat {
            member_id: member.id,
            hire: i64::try_from(member.created_at).unwrap_or(i64::MAX),
            group_id: place.and_then(|place| place.group().map(str::to_string)),
        };
        let chat = told.chat.clone();
        let mut left_out = Vec::new();
        let since = Works::ChatSince(&chat, told.began_at);
        let work = self.change_work(since, |works, now| {
            let (at, missing) = hear(works, told, &seat, now)?;
            left_out = missing;
            Ok(Some(at))
        })?;
        let work = work.ok_or(WorkError::NotFound)?;
        if work.state == CrewWorkState::Ended {
            self.stop_job(&work, true)?;
        }
        Ok(Heard { work, left_out })
    }

    /// The turn `turn` of `chat` ended as `how`, or waits for the person.
    /// Answers the job of the chat that goes on or halted with it; `None` when
    /// the turn is none of its business. Tell each end once: an offer that is
    /// pressed after it would take a second one for a turn of the job.
    ///
    /// Any turn of a member's chat may be told. `is_by_person` says that a
    /// message of a person began it, or came in the middle and the member told
    /// of the job after it. That also answers what the member asked.
    /// Whoever stops the answer to a message in between stops only that, and
    /// what the member asked is still open.
    ///
    /// The person hears here what the job made of the turn, and nowhere else.
    /// No round follows an answer to them while the member is paused, so that
    /// one is told as in any chat.
    pub fn work_turn_over(
        &self,
        chat: &str,
        turn: &str,
        is_by_person: bool,
        how: TurnEnd,
    ) -> Result<Option<Work>, WorkError> {
        let mut telling = Telling::Later;
        let mut is_answer = false;
        let on_phone = began_on_phone(turn);
        let work = self.change_work(Works::Chat(chat), |works, now| {
            let at = works
                .iter()
                .position(|work| match &work.open_round {
                    Some(round) => round == turn,
                    None => is_by_person && (work.is_running() || work.is_asking()),
                })
                .filter(|at| works[*at].ended_turn.as_deref() != Some(turn));
            if let Some(at) = at {
                let work = &mut works[at];
                let is_its_own = work.open_round.is_some() || work.turn_id == turn;
                let how = match how {
                    TurnEnd::Stopped if work.is_asking() && work.wish.is_none() => {
                        telling = Telling::OfTheTurn;
                        return Ok(Some(at));
                    }
                    TurnEnd::Stopped if !is_its_own => TurnEnd::Finished,
                    how => how,
                };
                let is_over = how != TurnEnd::NeedsYou;
                if is_over {
                    work.ended_turn = Some(turn.to_string());
                }
                // Before the end takes both back.
                let is_changed = work.wish.is_some() || work.is_asking();
                if on_phone && is_changed && work.open_round.is_none() {
                    work.changed_on_phone = Some((turn.to_string(), work.round_turns.len()));
                }
                let of_it = work.turn_over(how, now);
                if is_over {
                    telling = of_it;
                    is_answer = !is_its_own;
                }
            }
            Ok(at)
        })?;
        if let Some(work) = &work {
            if telling == Telling::Later && is_answer && work.is_paused(&self.crew().state()) {
                telling = Telling::OfTheTurn;
            }
            let id = match telling {
                Telling::Over | Telling::Asks => work.notice_id(),
                Telling::Later | Telling::OfTheTurn => turn.to_string(),
            };
            self.tell(chat, id, telling, how);
            // A stop of its own answer is one of the job. The job is over also
            // when not all of that could be saved.
            if work.is_stopped() {
                if let Err(error) = self.stop_job(work, false) {
                    log::warn!("[crew-rooms] what a stopped work began may go on: {error}");
                }
            }
        }
        Ok(work)
    }

    /// Between two rounds the job `id` learns `how`, which no turn of its chat
    /// told.
    pub(in crate::crew::rooms) fn work_hears(
        &self,
        id: &str,
        how: TurnEnd,
    ) -> Result<(), WorkError> {
        let mut telling = Telling::Later;
        let work = self.change_work(Works::OfWork(id), |works, now| {
            let at = position(works, id)?;
            if works[at].is_running() && works[at].open_round.is_none() {
                telling = works[at].turn_over(how, now);
            }
            Ok(Some(at))
        })?;
        // No turn ended here that has news of its own.
        if let Some(work) = work.filter(|_| telling != Telling::OfTheTurn) {
            self.tell(&work.chat_id, work.notice_id(), telling, how);
        }
        Ok(())
    }

    /// The chat of the job `id` goes on with `turn`, which was told to be over.
    pub(in crate::crew::rooms) fn work_goes_on(
        &self,
        id: &str,
        turn: &str,
    ) -> Result<(), WorkError> {
        self.change_work(Works::OfWork(id), |works, _| {
            let at = position(works, id)?;
            let may_go_on = may_go_on(works, at);
            let work = &mut works[at];
            if may_go_on && work.ended_turn.as_deref() == Some(turn) {
                work.goes_on_with(turn);
            }
            Ok(Some(at))
        })?;
        Ok(())
    }

    /// The job `id` stopped at the limit of its AI, and its chat goes on by
    /// itself at `until`.
    pub(in crate::crew::rooms) fn work_waits_for_limit(
        &self,
        id: &str,
        until: u64,
    ) -> Result<(), WorkError> {
        self.change_work(Works::OfWork(id), |works, _| {
            let at = position(works, id)?;
            if works[at].why == Some(CrewWorkWhy::AiLimit) && may_go_on(works, at) {
                works[at].state = CrewWorkState::Waiting;
                works[at].next_at = Some(until);
            }
            Ok(Some(at))
        })?;
        Ok(())
    }

    /// The person does not want the chat of the job `id` to go on by itself once
    /// the limit of its AI has passed. So the job asks before it does.
    pub(in crate::crew::rooms) fn work_asks_after_limit(&self, id: &str) -> Result<(), WorkError> {
        let mut is_new = false;
        let work = self.change_work(Works::OfWork(id), |works, now| {
            let at = position(works, id)?;
            is_new = works[at].waits_for_limit();
            if is_new {
                works[at].rest(CrewWorkState::Halted, Some(CrewWorkWhy::AiLimit), now);
            }
            Ok(Some(at))
        })?;
        if let Some(work) = work.filter(|_| is_new) {
            let how = TurnEnd::AiLimit { until: None };
            self.tell(&work.chat_id, work.notice_id(), Telling::Asks, how);
        }
        Ok(())
    }

    /// The person let the members hand off again, so the job `id` that stood
    /// still for that goes on.
    pub(in crate::crew::rooms) fn work_may_hand_off(&self, id: &str) -> Result<(), WorkError> {
        self.change_work(Works::OfWork(id), |works, now| {
            let at = position(works, id)?;
            if works[at].halted_by_hand_offs() {
                works[at].may_hand_off(now);
            }
            Ok(Some(at))
        })?;
        Ok(())
    }

    /// What the job `id` does now, while it is `working`. Time counts as work
    /// only in `round` and `last_look`.
    pub fn work_is_in(&self, id: &str, phase: Option<CrewWorkPhase>) -> Result<(), WorkError> {
        self.change_work(Works::OfWork(id), |works, now| {
            let at = position(works, id)?;
            if works[at].state == CrewWorkState::Working {
                works[at].is_in(phase, now);
            }
            Ok(Some(at))
        })?;
        Ok(())
    }

    /// Whether something else than the time holds the job `id` back that waits,
    /// so that "Look now" would change nothing.
    pub(in crate::crew::rooms) fn work_is_held(
        &self,
        id: &str,
        is_held: bool,
    ) -> Result<(), WorkError> {
        self.change_work(Works::OfWork(id), |works, _| {
            let at = position(works, id)?;
            works[at].is_held = is_held;
            Ok(Some(at))
        })?;
        Ok(())
    }

    /// Does what `press` says. Of two presses the first one wins, and the same
    /// command again, also after a restart, only answers the job.
    pub fn answer_work(&self, press: &Press<'_>) -> Result<Work, WorkError> {
        self.takes_work()?;
        if press.answer == CrewWorkAnswer::Unknown {
            return Err(RoomError::Invalid("unknown answer".to_string()).into());
        }
        let goes_on = matches!(press.answer, CrewWorkAnswer::GoOn | CrewWorkAnswer::LookNow);
        if goes_on {
            // It may have been stopped before its member or chat went.
            let work = self.store().work(press.work)?.ok_or(WorkError::NotFound)?;
            if let Some(why) = self.is_gone(&work) {
                let ended = self.close_work(&work.id, why)?;
                return Err(WorkError::Changed(Box::new(ended.unwrap_or(work))));
            }
        }
        let answered = self.change_work(Works::OfWork(press.work), |works, now| {
            press_on(works, press, now).map(Some)
        })?;
        let answered = answered.ok_or(WorkError::NotFound)?;
        if goes_on && answered.is_running() {
            self.lets_hand_off(&answered)?;
        }
        self.wake();
        if answered.is_stopped() {
            self.stop_job(&answered, false)?;
        }
        Ok(answered)
    }

    /// A screen that draws the card is connected.
    pub fn works_are_shown(&self) {
        let shown = self.store().works_are_shown(now_ms());
        if let Err(error) = shown {
            log::warn!("[crew-rooms] that a screen shows works was not kept: {error}");
        }
    }

    /// Ends the jobs whose member or chat is gone, and those that nobody
    /// answered for a week. One whose member has a new chat in the group goes on
    /// there. After a new topic it moves as it is: the AI and its limit are the
    /// same, and one that stands still goes on from its card. Answers whether none
    /// is left.
    ///
    /// Their rounds end as every turn does then: with the member that was let
    /// go, and before it begins in a group the member left. One that runs in
    /// such a group is posted first.
    pub(in crate::crew::rooms) fn end_works_left(&self) -> bool {
        let now = now_ms();
        let is_left =
            |work: &Work| !work.is_running() && now.saturating_sub(work.changed_at) > UNANSWERED_MS;
        let ended = self.store().open_works().map_err(WorkError::from);
        let ended = ended.and_then(|works| {
            for work in works {
                let unanswered = || is_left(&work).then_some(CrewWorkWhy::Declined);
                if let Some(why) = self.is_gone(&work).or_else(unanswered) {
                    self.close_work(&work.id, why)?;
                } else if let Some(chat) = self.chat_of(&work).filter(|to| *to != work.chat_id) {
                    let has_other_ai = !self.crew().ended_for_topic(&work.chat_id);
                    self.sink().job_moves(&work.chat_id, &chat);
                    self.change_work(Works::OfWork(&work.id), |works, _| {
                        let at = position(works, &work.id)?;
                        works[at].chat_id = chat;
                        // Of the AI that the member had before.
                        if has_other_ai && works[at].waits_for_limit() {
                            works[at].next_at = Some(now);
                        } else if has_other_ai
                            && works[at].group_id.is_none()
                            && works[at].halted_by_limit()
                            && may_go_on(works, at)
                        {
                            // The person picked the other AI to go on here.
                            works[at].start(None, now);
                        }
                        Ok(Some(at))
                    })?;
                }
            }
            Ok(())
        });
        if let Err(error) = &ended {
            log::warn!("[crew-rooms] works that are over are left: {error}");
        }
        ended.is_ok()
    }

    fn takes_work(&self) -> Result<(), WorkError> {
        self.crew().writable()?;
        if self.is_open() {
            Ok(())
        } else {
            Err(RoomError::Unavailable.into())
        }
    }

    fn is_gone(&self, work: &Work) -> Option<CrewWorkWhy> {
        let crew = self.crew().state();
        let hire = u64::try_from(work.hire).unwrap_or(0);
        let is_gone = match crew.member(&work.member_id) {
            Some(member) => member.created_at != hire,
            None => self.was_let_go(&work.member_id),
        };
        if !is_gone && self.chat_of(work).is_some() {
            return None;
        }
        // Without a chat in its group the member is no longer in it.
        let left = is_gone || work.group_id.is_some();
        Some(if left {
            CrewWorkWhy::Left
        } else {
            CrewWorkWhy::ChatGone
        })
    }

    /// The chat in which the member of `work` goes on with it. It is a new one
    /// once the member got another AI, or a group's agent lost the old one.
    fn chat_of(&self, work: &Work) -> Option<String> {
        if !self.crew().is_over(&work.chat_id) {
            return Some(work.chat_id.clone());
        }
        let group = work.group_id.clone().map(|id| Place::Group { id });
        let crew = self.crew().state();
        let member = crew.member(&work.member_id)?;
        let chat = crew.chat_in(member, &group.unwrap_or(Place::Personal));
        chat.map(str::to_string)
    }

    pub(in crate::crew::rooms) fn close_work(
        &self,
        id: &str,
        why: CrewWorkWhy,
    ) -> Result<Option<Work>, WorkError> {
        self.change_work(Works::OfWork(id), |works, now| {
            let at = position(works, id)?;
            works[at].end(why, now);
            Ok(Some(at))
        })
    }

    /// Changes the jobs `which` at once and tells the watchers. Answers the
    /// one `change` names, as it is saved.
    fn change_work(
        &self,
        which: Works<'_>,
        change: impl FnOnce(&mut Vec<Work>, u64) -> Result<Option<usize>, WorkError>,
    ) -> Result<Option<Work>, WorkError> {
        let now = now_ms();
        let (work, changed) = self
            .store()
            .change_works(which, now, |works| change(works, now))?;
        for work in &changed {
            log::info!(
                "[crew-rooms] work {} of {} is {:?} (why {:?}, round {} of {})",
                work.id,
                work.member_id,
                work.state,
                work.why,
                work.rounds,
                work.rounds_max
            );
        }
        // Whether a group is unread goes by its jobs too.
        if changed.iter().any(|work| work.group_id.is_some()) {
            self.groups_changed();
        }
        let changed: Vec<String> = changed.into_iter().map(|work| work.id).collect();
        send_works(self.relay(), self.store(), &changed, Vec::new());
        Ok(work)
    }
}

fn position(works: &[Work], id: &str) -> Result<usize, WorkError> {
    let at = works.iter().position(|work| work.id == id);
    at.ok_or(WorkError::NotFound)
}

/// Whether the job at `at` goes on once its chat does: it runs, or only the
/// limit of its AI stopped it and no other job took its place.
fn may_go_on(works: &[Work], at: usize) -> bool {
    works[at].is_running() || (works[at].halted_by_limit() && !works.iter().any(Work::is_running))
}

fn press_on(works: &mut [Work], press: &Press<'_>, now: u64) -> Result<usize, WorkError> {
    let at = position(works, press.work)?;
    let work = &works[at];
    let is_its = |command: &Option<String>| command.as_deref() == press.command;
    if press.command.is_some() && (is_its(&work.command_id) || is_its(&work.stopped_by)) {
        return Ok(at);
    }
    let is_stop = press.answer == CrewWorkAnswer::Stop;
    if is_stop && work.state == CrewWorkState::Ended {
        return Ok(at);
    }
    let is_current = work.rev == press.rev && work.answers().contains(&press.answer);
    if !is_stop && !is_current {
        return Err(WorkError::Changed(Box::new(work.clone())));
    }
    match press.answer {
        CrewWorkAnswer::GoOn => {
            if press.rounds.is_some_and(|n| !ROUNDS_TO_PICK.contains(&n)) {
                return Err(RoomError::Invalid("rounds must be 5, 10 or 25".to_string()).into());
            }
            for (_, other) in works.iter_mut().enumerate().filter(|(i, _)| *i != at) {
                if other.is_running() {
                    return Err(WorkError::OtherRuns(Box::new(other.clone())));
                }
                other.end(CrewWorkWhy::Replaced, now);
            }
            works[at].start(press.rounds, now);
        }
        CrewWorkAnswer::LookNow => works[at].look_now(now),
        CrewWorkAnswer::No => works[at].end(CrewWorkWhy::Declined, now),
        CrewWorkAnswer::Stop | CrewWorkAnswer::Unknown => {
            works[at].end(CrewWorkWhy::Stopped, now);
        }
    }
    works[at].command_id = press.command.map(str::to_string);
    if is_stop {
        works[at].stopped_by = works[at].command_id.clone();
    }
    Ok(at)
}
