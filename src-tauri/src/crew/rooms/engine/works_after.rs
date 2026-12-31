//! What happens around the rounds of a job: when the person hears of it, and
//! how it goes on after a restart of the host or the limit of its AI.
//!
//! What follows a turn of a job is decided in one place
//! ([`decide`](crate::crew::rooms::works::decide)), and [`Telling`] is part of
//! that answer. While another round follows, neither a push nor the unread mark
//! says that a turn ended ([`tells_later`]). Once none does, the job sends both
//! ([`RoomsEngine::tell`]).
//!
//! A turn the host stopped in is never sent again. Before a job goes on after
//! a restart, it learns from what its chat saved what that turn did
//! ([`RoomsEngine::knows_what_was_left`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use troupe_protocol::ws::CrewWorkWhy;

use super::works::CUT_OFF;
use super::RoomsEngine;
use crate::acp::host_mcp::chat_reader::{saved_records, ReadChatError};
use crate::acp::session_persistence::{PersistedEventRecord, SessionPersistence};
use crate::crew::requests::Asked;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::TurnState;
use crate::crew::rooms::sink::EndedWork;
use crate::crew::rooms::works::{left, Left, Telling, TurnEnd, Work, WorkError};
use crate::crew::store::now_ms;
use crate::crew::CrewState;
use crate::web::push::events::{self, Event, Kind, TurnEnd as PushEnd};

/// How long a push waits for somebody who sends it. A host that starts opens
/// the queue before it can send any.
const PUSH_WAITS_MS: u64 = 60 * 1000;
/// The time between two looks for that.
const PUSH_LOOKS: Duration = Duration::from_secs(2);

/// How long a job waits to hear whether its chat goes on by itself after the
/// limit of its AI, when nothing of the host works on that.
pub(super) const LIMIT_IS_TOLD: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(20)
};
/// How long a job waits at most for a host that still works on that limit: it
/// reads the accounts, or moves the chat to another one.
const LIMIT_IS_DECIDED: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(10 * 60)
};
/// How long after the limit of its AI a job begins a round of its own. That is
/// only after a restart, when the chat does not go on by itself any more.
const AFTER_LIMIT_MS: u64 = if cfg!(test) { 50 } else { 30 * 1000 };

/// What the engine keeps for this module.
#[derive(Default)]
pub(super) struct After {
    /// The pushes that nobody took yet.
    unsent: Mutex<Vec<Event>>,
    /// The chats in which a job went on when the host before this one stopped,
    /// until their job knows what was left there.
    left: Arc<Mutex<HashMap<String, Reading>>>,
}

impl After {
    /// Whether the job of `chat` does not know yet what was left there.
    pub(super) fn is_open(&self, chat: &str) -> bool {
        self.left.lock().contains_key(chat)
    }
}

/// How far the host is with what a chat saved.
enum Reading {
    /// Not begun.
    From(Start),
    Runs,
    Read(Found),
}

/// Where a chat stood when this host started. Later turns are its own.
#[derive(Clone, Copy)]
struct Start {
    /// Epoch ms.
    at: u64,
    /// The newest record then, by its `seq`. `None` when that is not known.
    head: Option<u64>,
}

#[derive(Clone)]
enum Found {
    /// The chat has no turn, or this host keeps none.
    Nothing,
    /// It cannot be told.
    Unknown,
    Newest(Left),
}

/// Whether the push and the unread mark of the turn that ends in `chat` now
/// wait: it is one that a job there hears of, and the job says what the person
/// is told ([`RoomsEngine::work_turn_over`]).
pub(crate) fn tells_later(chat: &str) -> bool {
    installed().is_some_and(|rooms| rooms.tells_later(chat))
}

/// The person cancelled that `chat` goes on by itself after the limit of its AI.
/// The host drops that for other reasons too, and then a job goes on.
pub(crate) fn will_not_resume(chat: &str) {
    if let Some(rooms) = installed() {
        rooms.will_not_resume(chat);
    }
}

/// When the next round of `work` may begin.
pub(super) fn begins_at(work: &Work) -> Option<u64> {
    let is_limit = work.why == Some(CrewWorkWhy::AiLimit);
    let later = if is_limit { AFTER_LIMIT_MS } else { 0 };
    work.next_at.map(|at| at.saturating_add(later))
}

impl RoomsEngine {
    fn tells_later(&self, chat: &str) -> bool {
        self.sink.is_held_back(chat, |root, by_person| {
            let works = self.store.open_works().unwrap_or_else(|error| {
                log::warn!("[crew-rooms] a turn is told without its work: {error}");
                Vec::new()
            });
            works
                .iter()
                .any(|work| work.chat_id == chat && work.hears_of(root, by_person))
        })
    }

    /// The person hears of the job in `chat`, or of its turn that ended as
    /// `how`: one push and one unread mark for all that was held back. `id` is
    /// that of the turn, whose local notifications have the same one, or
    /// [`Work::notice_id`] when the job itself has news.
    pub(in crate::crew::rooms) fn tell(
        &self,
        chat: &str,
        id: String,
        telling: Telling,
        how: TurnEnd,
    ) {
        let place = self.crew.place_of(chat);
        let is_personal = place.is_none_or(|place| place.is_personal());
        let kind = match telling {
            Telling::Later => return,
            // The group shows it, and no other chat of a member is in a list.
            Telling::OfTheTurn if !is_personal => return,
            Telling::OfTheTurn => (how != TurnEnd::Stopped).then_some(Kind::TurnFinished),
            Telling::Over => Some(Kind::TurnFinished),
            Telling::Asks => Some(Kind::QuestionWaiting),
        };
        self.relay.tell_turn_end(chat);
        let Some(kind) = kind else {
            return;
        };
        let title = self.crew.place_title(chat);
        let title = title.or_else(|| self.relay.saved_title(chat));
        let end = match how {
            TurnEnd::Failed | TurnEnd::CutOff { .. } => PushEnd::Failed,
            TurnEnd::AiLimit { .. } => PushEnd::Limit,
            TurnEnd::InCircles(times) => PushEnd::InCircles(times),
            _ => PushEnd::Done,
        };
        self.push_news(chat, id, title, kind, end);
    }

    /// Sends one push of what the chat `chat` came to, called `title` there. What
    /// it says is looked up when it goes ([`crate::crew::in_push`]).
    pub(super) fn push_news(
        &self,
        chat: &str,
        id: String,
        title: Option<String>,
        kind: Kind,
        end: PushEnd,
    ) {
        let event = Event {
            id,
            host_id: None,
            state_dir: self.relay.push_state_dir(),
            chat: Some(chat.to_string()),
            chat_title: title,
            kind,
            created: now_ms(),
            excluded_device: None,
            permission: None,
            end: (kind == Kind::TurnFinished).then_some(end),
        };
        events::tell(&event);
        self.after.unsent.lock().push(event);
        self.send_pushes();
    }

    /// Sends what [`Self::push_news`] has to push. Answers when to try again.
    pub(super) fn send_pushes(&self) -> Option<Duration> {
        let mut unsent = self.after.unsent.lock();
        if unsent.is_empty() {
            return None;
        }
        if events::somebody_pushes() {
            let all = std::mem::take(&mut *unsent);
            drop(unsent);
            all.into_iter().for_each(events::push_once);
            return None;
        }
        let now = now_ms();
        unsent.retain(|event| now.saturating_sub(event.created) < PUSH_WAITS_MS);
        (!unsent.is_empty()).then_some(PUSH_LOOKS)
    }

    /// `how` the work of `ended` ended, with what is known of the limit of its
    /// AI. `None` while the host may still say that the chat goes on by itself.
    pub(super) fn with_its_limit(&self, ended: &EndedWork, how: TurnEnd) -> Option<TurnEnd> {
        if how != TurnEnd::Failed {
            return Some(how);
        }
        if let Some(at) = self.sink.resumes_at(&ended.chat) {
            return Some(TurnEnd::AiLimit { until: Some(at) });
        }
        let Some(reached) = ended.at_limit else {
            return Some(how);
        };
        let chat = ended.chat.as_str();
        let at_most = if self.acp.decides_on_limit(chat) || self.is_moving(chat) {
            LIMIT_IS_DECIDED
        } else {
            LIMIT_IS_TOLD
        };
        let waited = Duration::from_millis(now_ms().saturating_sub(reached));
        (waited >= at_most).then_some(TurnEnd::AiLimit { until: None })
    }

    /// The chat of `work` reached the limit of its AI and goes on by itself at
    /// `at`. The job waits for that and begins nothing before.
    pub(super) fn waits_for_limit(
        &self,
        crew: &CrewState,
        work: &Work,
        at: u64,
    ) -> Result<(), WorkError> {
        let chat = work.chat_id.as_str();
        if work.why == Some(CrewWorkWhy::AiLimit) {
            if work.next_at != Some(at) {
                self.work_waits_for_limit(&work.id, at)?;
            }
            return Ok(());
        }
        if self.sink.has_unheard(chat) {
            return Ok(());
        }
        let root = self.sink.open_root(chat);
        let round = work.open_round.as_ref();
        if let Some(round) = round.filter(|round| root.as_ref() != Some(*round)) {
            let row = self.turn_of(chat, round)?;
            if row.is_some_and(|row| row.state == TurnState::Queued) {
                self.take_round_back(work)?;
                self.wake();
                return Ok(());
            }
            return self.follow_round(crew, work, round);
        }
        let limit = TurnEnd::AiLimit { until: Some(at) };
        let is_by_person = self.sink.is_on_persons_work(chat);
        match root.filter(|root| work.hears_of(root, is_by_person)) {
            // Some agents hold the turn open until then.
            Some(root) => {
                let is_told = is_by_person || work.wish.is_some();
                self.work_turn_over(chat, &root, is_told, limit)?;
                Ok(())
            }
            None => self.work_hears(&work.id, limit),
        }
    }

    fn will_not_resume(&self, chat: &str) {
        // An agent that holds the turn open is still at it, and the job hears
        // how that ends.
        if self.sink.open_root(chat).is_some() {
            return;
        }
        let asks = self.store.open_works().map_err(WorkError::from);
        let asks = asks.and_then(|works| {
            let mut works = works.iter().filter(|work| work.chat_id == chat);
            let waits = works.find(|work| work.waits_for_limit());
            waits.map_or(Ok(()), |work| self.work_asks_after_limit(&work.id))
        });
        if let Err(error) = asks {
            log::warn!("[crew-rooms] a work goes on after a limit by itself: {error}");
        }
    }

    /// The limit of its AI stopped `work` and nobody knew until when. It goes on
    /// when its chat does.
    pub(super) fn follow_limit(&self, work: &Work) -> Result<(), WorkError> {
        if !work.halted_by_limit() {
            return Ok(());
        }
        let chat = work.chat_id.as_str();
        if let Some(at) = self.sink.resumes_at(chat) {
            self.work_waits_for_limit(&work.id, at)?;
        } else if let Some(ended) = &work.ended_turn {
            let running = self.sink.running(chat).and_then(|running| running.root);
            if running.as_ref() == Some(ended) {
                self.work_goes_on(&work.id, ended)?;
                self.wake();
            }
        }
        Ok(())
    }

    /// The jobs that go on were left by the host before this one.
    pub(super) fn note_what_was_left(&self) -> rusqlite::Result<()> {
        let works = self.store.open_works()?;
        for work in works.into_iter().filter(Work::is_running) {
            let head = self.relay.log_head(&work.chat_id);
            let start = Start {
                at: now_ms(),
                head: head.map(|head| head.head_seq),
            };
            let mut chats = self.after.left.lock();
            chats.insert(work.chat_id, Reading::From(start));
        }
        Ok(())
    }

    /// Whether `work` knows what became of the turn that the host before this
    /// one stopped in. When it hears of it now, or that is still being read, the
    /// next look goes on.
    pub(super) fn knows_what_was_left(&self, work: &Work) -> Result<bool, WorkError> {
        let chat = &work.chat_id;
        let found = {
            let mut chats = self.after.left.lock();
            match chats.get(chat) {
                None => return Ok(true),
                Some(Reading::Runs) => return Ok(false),
                Some(Reading::Read(found)) => found.clone(),
                Some(Reading::From(started)) => {
                    let started = *started;
                    match (self.acp.persistence(), self.runtime.get()) {
                        (Some(persistence), Some(runtime)) => {
                            chats.insert(chat.clone(), Reading::Runs);
                            drop(chats);
                            self.read_what_was_left(runtime, persistence, chat, started);
                            return Ok(false);
                        }
                        _ => Found::Nothing,
                    }
                }
            }
        };
        self.hears_what_was_left(work, &found)?;
        self.after.left.lock().remove(chat);
        self.wake();
        Ok(false)
    }

    fn read_what_was_left(
        &self,
        runtime: &tokio::runtime::Handle,
        persistence: Arc<SessionPersistence>,
        chat: &str,
        started: Start,
    ) {
        let asked = self.crew.requests.asked_in(chat);
        let (chats, due) = (Arc::clone(&self.after.left), Arc::clone(&self.due));
        let chat = chat.to_string();
        runtime.spawn(async move {
            let found = find_what_was_left(&persistence, &chat, started, &asked).await;
            chats.lock().insert(chat, Reading::Read(found));
            due.notify_one();
        });
    }

    fn hears_what_was_left(&self, work: &Work, found: &Found) -> Result<(), WorkError> {
        let chat = work.chat_id.as_str();
        let round = work.open_round.as_deref();
        let row = round.map(|round| self.turn_of(chat, round)).transpose()?;
        let row = row.flatten();
        let waits = row
            .as_ref()
            .is_some_and(|row| row.state == TurnState::Queued);
        if let Some(round) = round.filter(|_| !waits) {
            let how = match (self.how_it_ended(None, row.as_ref())?, found) {
                (TurnEnd::CutOff { .. }, Found::Newest(newest)) if newest.root == round => {
                    newest.how
                }
                (how, _) => how,
            };
            self.work_turn_over(chat, round, false, how)?;
            return Ok(());
        }
        let newest = match found {
            Found::Newest(newest) => newest,
            Found::Nothing => return Ok(()),
            Found::Unknown => {
                self.take_round_back(work)?;
                return self.work_hears(&work.id, CUT_OFF);
            }
        };
        let root = newest.root.as_str();
        let how = if work.ended_turn.as_deref() == Some(root) {
            // Heard, but the chat went on with it since. One that the AI's limit
            // stopped only waits.
            if !newest.was_running || work.why == Some(CrewWorkWhy::AiLimit) {
                return Ok(());
            }
            self.work_goes_on(&work.id, root)?;
            newest.how
        } else if work.wish.is_some()
            || (newest.was_running && self.is_its_business(work, newest)?)
        {
            newest.how
        } else {
            return Ok(());
        };
        self.take_round_back(work)?;
        self.work_turn_over(chat, root, true, how)?;
        Ok(())
    }

    /// Whether `work` hears how a turn like `newest` of its chat ends: one that
    /// a person began, or the one that told of the job.
    fn is_its_business(&self, work: &Work, newest: &Left) -> rusqlite::Result<bool> {
        if newest.root == work.turn_id || !newest.is_from_host {
            return Ok(true);
        }
        let row = self.turn_of(&work.chat_id, &newest.root)?;
        Ok(row.is_none_or(|row| row.is_by_person()))
    }
}

async fn find_what_was_left(
    persistence: &Arc<SessionPersistence>,
    chat: &str,
    started: Start,
    asked: &[Asked],
) -> Found {
    let newest = match saved_records(persistence, chat).await {
        Ok(mut records) => {
            let was_there = |seq| started.head.is_some_and(|head| seq <= head);
            let is_later = |record: &PersistedEventRecord| record.recorded_at > started.at;
            // Then the times do not say which turns are this host's own.
            let was_set_back = records.iter().any(|r| was_there(r.seq) && is_later(r));
            records.retain(|record| !is_later(record));
            if was_set_back {
                Err("the clock was set back".to_string())
            } else {
                left(&records, asked).map_err(str::to_string)
            }
        }
        Err(ReadChatError::NotFound) => Err("it is gone".to_string()),
        Err(ReadChatError::Failed(error)) => Err(error),
    };
    match newest {
        Ok(Some(newest)) => Found::Newest(newest),
        Ok(None) => Found::Nothing,
        Err(error) => {
            log::warn!("[crew-rooms] what was left in the chat of a work is not known: {error}");
            Found::Unknown
        }
    }
}
