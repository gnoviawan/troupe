//! A routine's message in a group: posted once for each run, answered by one
//! turn, and that turn's end is the end of the run. The queue does the rest as
//! for a message somebody typed, but the turn is the host's
//! ([`Turn::origin`]).

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{is_paused, now, target, RoomsEngine, Scope, ROUND};
use crate::crew::rooms::model::{self, ByRoutine, Entry, RoomError, Turn, TurnState};
use crate::crew::rooms::store::{command_of_run, Late, Sent, STILL_WORKING};
use crate::crew::routine_chat::{run_of, turn_of_run};
use crate::crew::CrewError;
use crate::web::push::events::{Kind, TurnEnd};

/// How long a run waits for the queue to open: both start with the host.
const OPENS_WITHIN: Duration = Duration::from_secs(60);
const LOOKS_EVERY: Duration = Duration::from_millis(200);

/// Why a run posted nothing.
#[derive(Debug)]
pub(in crate::crew) enum NotPosted {
    GroupGone,
    Archived,
    /// Nobody leads the group, or who should answer left it.
    NobodyAnswers,
    /// Who should answer, or the whole crew.
    Paused,
    /// The message was posted and taken back.
    TakenBack,
    /// Safe to log: it holds no words.
    Refused(RoomError),
}

impl From<RoomError> for NotPosted {
    fn from(error: RoomError) -> Self {
        Self::Refused(error)
    }
}

impl From<CrewError> for NotPosted {
    fn from(error: CrewError) -> Self {
        Self::Refused(error.into())
    }
}

impl From<rusqlite::Error> for NotPosted {
    fn from(error: rusqlite::Error) -> Self {
        Self::Refused(error.into())
    }
}

/// What stops the wait for an answer.
pub(in crate::crew) struct Stops {
    /// The run is over for the one who waits.
    pub cancel: CancellationToken,
    /// The host is going down. The turn is left then: the next start ends it and
    /// says so.
    pub host: CancellationToken,
}

impl RoomsEngine {
    /// Posts the `text` of a routine in `group_id` for `answers`, or for who
    /// leads the group. Answers the turn that replies, also when the run posted
    /// it before. Everything that is in the way is looked at first, so a message
    /// nobody can answer is never there.
    pub(in crate::crew) fn post_routine(
        &self,
        group_id: &str,
        answers: Option<&str>,
        text: &str,
        by: &ByRoutine,
    ) -> Result<Turn, NotPosted> {
        let command = command_of_run(&by.run_id);
        if let Some(turn) = turn_in(self.store.sent(group_id, &command)?) {
            return Ok(turn);
        }
        if self.store.is_taken_back(&command)? {
            return Err(NotPosted::TakenBack);
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable.into());
        }
        let crew = self.crew.state();
        let group = crew.group(group_id).ok_or(NotPosted::GroupGone)?;
        if group.archived {
            return Err(NotPosted::Archived);
        }
        let answers = answers
            .or(group.lead.as_deref())
            .filter(|id| group.members.iter().any(|member| member == id))
            .and_then(|id| target(&crew, id).ok())
            .ok_or(NotPosted::NobodyAnswers)?;
        if is_paused(&crew, &answers.member_id) {
            return Err(NotPosted::Paused);
        }
        if !self.is_cleared(group_id) {
            return Err(RoomError::Unavailable.into());
        }
        let sent = Sent {
            group: group_id,
            text,
            mentions: &[],
            files: &[],
            only_files: false,
            command: Some(&command),
            via: None,
            routine: Some(by),
            new_topic: false,
            of_ai: false,
            is_for_all: false,
        };
        let posted = self.put_in(sent, vec![answers])?;
        turn_in(posted).ok_or(NotPosted::TakenBack)
    }

    /// Waits until the turn `id` is over, `None` when it is gone with its message
    /// or its group. `started` gets the member's chat as soon as that took the
    /// turn. A cancel stops the turn, and what it led to.
    pub(in crate::crew) async fn routine_ended(
        &self,
        id: &str,
        started: impl FnOnce(&str) + Send,
        stops: Stops,
    ) -> Option<Turn> {
        let mut started = Some(started);
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            // Before the turn is read, so no change is missed in between.
            changed.as_mut().enable();
            match self.store.turn(id) {
                Ok(None) => return None,
                Ok(Some(turn)) => {
                    if let Some(chat) = &turn.chat_id {
                        if let Some(started) = started.take() {
                            started(chat);
                        }
                    }
                    if !matches!(turn.state, TurnState::Queued | TurnState::Running) {
                        return Some(turn);
                    }
                }
                Err(error) => log::warn!("[crew-rooms] turn {id} could not be read: {error}"),
            }
            tokio::select! {
                () = &mut changed => {}
                () = tokio::time::sleep(ROUND) => {}
                () = stops.cancel.cancelled() => {
                    if !stops.host.is_cancelled() {
                        self.stop_routine(id);
                    }
                    return None;
                }
            }
        }
    }

    fn stop_routine(&self, id: &str) {
        if let Err(error) = self.stop(Scope::Turn(id)) {
            log::warn!("[crew-rooms] turn {id} of a routine was not stopped: {error}");
        }
    }

    /// The person hears that the run of each of `ended` is over: one push for each.
    /// A run whose teammate goes on after the queue stopped waiting is told once that
    /// is over too.
    /// Not of one that somebody stopped, that no teammate began, or that went
    /// with the host, as for a routine in a teammate's own chat. A group that
    /// keeps to itself tells nothing.
    pub(super) fn tell_runs(&self, ended: &[Turn]) {
        for turn in ended.iter().filter_map(|turn| self.end_of_run(turn)) {
            let how = match turn.state {
                TurnState::Done => TurnEnd::Done,
                TurnState::Failed => TurnEnd::Failed,
                _ => continue,
            };
            let (Some(by), Some(chat)) = (&turn.routine, turn.chat_id.as_deref()) else {
                continue;
            };
            let how = match (how, turn.times) {
                (TurnEnd::Failed, Some(times)) => TurnEnd::InCircles(times),
                (TurnEnd::Failed, _) if turn.reason.as_deref() == Some("host_stopped") => continue,
                (TurnEnd::Failed, _) if self.sink.is_limited(chat) => TurnEnd::Limit,
                (how, _) => how,
            };
            let crew = self.crew.state();
            let group = turn.group_id.as_deref().and_then(|id| crew.group(id));
            if let Some(group) = group.filter(|group| !group.keeps_to_itself) {
                let title = Some(group.name.clone());
                self.push_news(
                    chat,
                    turn_of_run(&by.run_id),
                    title,
                    Kind::TurnFinished,
                    how,
                );
            }
        }
    }

    /// The turn that ended the run of the ended `turn`: itself, or what its teammate
    /// did after it took too long. `None` when `turn` ends no run.
    fn end_of_run(&self, turn: &Turn) -> Option<Turn> {
        let by = turn.routine.as_ref()?;
        if turn.retry_of.is_some() || turn.finished_at.is_none() {
            return None;
        }
        let is_first = turn.follows.is_none();
        if is_first && turn.reason.as_deref() != Some(STILL_WORKING) {
            return Some(turn.clone());
        }
        let end = self.turn_of_run(&by.run_id)?;
        (end.id == turn.id || is_first).then_some(end)
    }

    /// The turn in a group whose end the news `notice` tells of
    /// ([`Self::tell_runs`]).
    pub(crate) fn run_told(&self, notice: &str) -> Option<Turn> {
        self.turn_of_run(run_of(notice)?)
    }

    fn turn_of_run(&self, run: &str) -> Option<Turn> {
        self.store.turn_of_run(run).unwrap_or_else(|error| {
            log::warn!("[crew-rooms] the turn of a run cannot be read: {error}");
            None
        })
    }

    /// Whether `turn` is of a run that took too long, and nothing followed it yet.
    pub(super) fn is_outlived_run(&self, turn: &Turn) -> bool {
        if !is_of_a_run(turn) || turn.reason.as_deref() != Some(STILL_WORKING) {
            return false;
        }
        let open = self.store.outlived_runs().unwrap_or_else(|error| {
            log::warn!("[crew-rooms] the long runs could not be read: {error}");
            Vec::new()
        });
        open.iter().any(|it| it.id == turn.id)
    }

    /// Ends the runs whose teammates still worked when the host before this one
    /// stopped. Nobody else would: what they did had no entry yet.
    pub(super) fn end_outlived_runs(&self) -> rusqlite::Result<()> {
        let crew = self.crew.state();
        for turn in self.store.outlived_runs()? {
            let (Some(group), Some(chat)) = (&turn.group_id, &turn.chat_id) else {
                continue;
            };
            let is_there = crew
                .group(group)
                .is_some_and(|it| it.members.contains(&turn.member_id));
            let Some(member) = target(&crew, &turn.member_id).ok().filter(|_| is_there) else {
                continue;
            };
            let late = Late {
                group,
                member,
                follows: Some(&turn),
                chat,
                chat_turn: turn.chat_turn_id.as_deref().unwrap_or_default(),
            };
            let late = self.store.open_late(late, now())?;
            let end = model::End::Failed("host_stopped");
            let ended = self.store.finish(&late.id, late.state, end, now())?;
            self.send_changes(ended.as_slice());
        }
        Ok(())
    }

    /// Waits until the queue opened. One that stays closed refuses the message.
    pub(in crate::crew) async fn until_open(&self) {
        let opened = async {
            while !self.is_open() {
                tokio::time::sleep(LOOKS_EVERY).await;
            }
        };
        let _ = tokio::time::timeout(OPENS_WITHIN, opened).await;
    }
}

/// Whether the turn is a routine's first try. The run it is for ended with the
/// host, so nobody waits for its answer any more. One that a person tried again
/// is that person's.
pub(super) fn is_of_a_run(turn: &Turn) -> bool {
    turn.routine.is_some() && turn.retry_of.is_none() && turn.follows.is_none()
}

fn turn_in(entries: Vec<Entry>) -> Option<Turn> {
    entries.into_iter().find_map(|entry| match entry {
        Entry::Turn(turn) => Some(*turn),
        Entry::Message(_) => None,
    })
}
