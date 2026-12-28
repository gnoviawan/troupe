//! Runs the turns of every group. A turn is queued in the store, taken when
//! there is a place for it, run in the chat the member has for that group, and
//! ended with what the member said there. Who goes first and why somebody waits
//! is in [`who_first`], what is at work in [`places`], and what happens to a
//! taken turn, in order, in [`deliver`].
//!
//! The queue stays closed until the turns a stopped host left running have
//! ended in the store. Then nothing polls: it is looked at when a turn is
//! queued, a member's chat gets free or asks the user something, the crew
//! changes or a pause passes; a slow round catches the rest.
//!
//! Lock order: the crew's writer lock, then `active`, then the places, then
//! what the chats work on, or the store. The watch hub reads both the crew and
//! the store, so nothing is sent while `active` is held.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

mod clean_up;
mod deliver;
mod elsewhere;
pub(crate) use elsewhere::{news_for, News};
mod files;
pub use files::Upload;
mod hand_offs;
pub use hand_offs::HandOffError;
mod in_chat;
pub(crate) use in_chat::{
    asks_first, at_work_in, began_alone, cannot_tell_work, chat_turn_of, goes_on_with,
    helper_works, installed_work_for, is_for_a_group, member_turn_of, open_work_asks_for,
    reported_in, reports_to, turn_asks_for, wakes_for, work_turn, AsksFor, WorkFor,
};
mod late;
pub(crate) use late::shown_in;
mod look_back;
pub use look_back::{LookBack, LookBackError};
mod moves;
mod outside;
pub(crate) use outside::own_work_in;
mod places;
pub(crate) use places::{place_for, place_for_turn_in, Taken};
mod read_mark;
mod take_back;

use super::files::stand_in;
use super::live::{self, Live};
use super::model::{
    End, Entry, NewTurn, RoomError, Target, Turn, TurnState, Wait, Waiting, WaitsFor, MAX_MENTIONS,
    MAX_MESSAGE_BYTES,
};
use super::sink::RoomsSink;
use super::store::{RoomStore, Scope, Sent};
use super::{watch, who_first};
use crate::acp::AcpManager;
use crate::crew::post::{is_paused, OwnedResolver};
use crate::crew::seats::ended_chats;
use crate::crew::store::now_ms;
use crate::crew::{CrewError, CrewMember, CrewState, CrewStore, CrewView};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::WsRelaySink;

/// The least time between two deltas of all groups.
const GROUPS_EVERY: Duration = Duration::from_millis(500);
/// The longest the queue goes without a look while turns are open.
const ROUND: Duration = Duration::from_secs(30);
/// How long a turn may wait for its member.
const MAX_WAIT_MS: i64 = 24 * 60 * 60 * 1000;
/// How long the transcript waits for a turn; the chat goes on after it.
const MAX_RUN: Duration = Duration::from_secs(2 * 60 * 60);

/// A turn that is taken, until it is over or back in the queue.
struct Active {
    member: String,
    _place: Taken,
    /// Stops the turn in the member's chat. The row is ended by whoever
    /// cancels it.
    cancel: CancellationToken,
    /// The chat that took the turn, when that could not be saved.
    unsaved_chat: Option<String>,
}

/// What became of one try at a turn.
#[derive(Clone)]
enum Outcome {
    Ended(End),
    /// The chat never got it.
    Wait(Wait),
}

/// A try that is over.
struct Tried {
    turn: String,
    /// See [`Active::unsaved_chat`].
    chat: Option<String>,
    outcome: Outcome,
    at: i64,
}

pub struct RoomsEngine {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    crew: Arc<CrewStore>,
    store: RoomStore,
    sink: Arc<RoomsSink>,
    resolve: OwnedResolver,
    /// Held to read what a chat waits on and store it.
    questions: Mutex<()>,
    /// Held to give late work its entry.
    showing: Mutex<()>,
    prompts: Mutex<in_chat::Prompts>,
    /// The turns a stopped host left running have ended.
    open: AtomicBool,
    /// The queue may have a turn to start.
    due: Arc<Notify>,
    /// The list of groups changed since it was last sent.
    groups_due: Arc<Notify>,
    runtime: OnceLock<tokio::runtime::Handle>,
    /// By turn id.
    active: Mutex<HashMap<String, Active>>,
    places: places::Places,
    /// The ends that could not be saved. Each round tries again.
    unsaved: Mutex<Vec<Tried>>,
    /// The groups of the last crew change, to see which ones went.
    groups: Mutex<HashSet<String>>,
    /// The members' chats that were over at the last crew change, to see which
    /// ones ended since.
    ended: Mutex<HashSet<String>>,
    /// The chats that ended, until what works for them was stopped.
    to_stop: Mutex<HashSet<String>>,
    /// The groups that are gone but could not be cleared. Locked before
    /// `active`.
    uncleared: Mutex<HashSet<String>>,
    /// Deletes the chats of groups that are gone.
    deleting: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl RoomsEngine {
    /// An engine whose queue stays closed until [`Self::start_queue`].
    pub(crate) fn new(
        store: RoomStore,
        crew: Arc<CrewStore>,
        acp: Arc<AcpManager>,
        relay: Arc<WsRelaySink>,
        sink: Arc<RoomsSink>,
        resolve: OwnedResolver,
    ) -> Arc<Self> {
        let engine = Arc::new(Self {
            groups: Mutex::new(group_ids(&crew.state())),
            // Nothing works for these: the host just started.
            ended: Mutex::new(ended_chats(&crew.state())),
            to_stop: Mutex::default(),
            acp,
            relay,
            crew,
            store,
            sink,
            resolve,
            questions: Mutex::default(),
            showing: Mutex::default(),
            prompts: Mutex::default(),
            open: AtomicBool::new(false),
            due: Arc::default(),
            groups_due: Arc::default(),
            runtime: OnceLock::new(),
            active: Mutex::default(),
            places: places::Places::default(),
            unsaved: Mutex::default(),
            uncleared: Mutex::default(),
            deleting: Mutex::default(),
        });
        engine.sink.attach(&engine);
        let weak = Arc::downgrade(&engine);
        engine.crew.on_change(move |view| {
            if let Some(engine) = weak.upgrade() {
                engine.crew_changed(view);
            }
        });
        engine
    }

    /// Whether this host can read what a member said: a finished turn keeps
    /// it, and it comes from the chat's saved history.
    pub(super) fn can_read_replies(&self) -> bool {
        self.acp.persistence().is_some()
    }

    /// Takes messages and starts due turns from here on. With a crew that is
    /// kept as found nothing starts and nothing is lost.
    pub(crate) fn start_queue(self: &Arc<Self>, runtime: &tokio::runtime::Handle) {
        if self.crew.writable().is_ok() && self.runtime.set(runtime.clone()).is_ok() {
            self.open();
            runtime.spawn(keep_starting(Arc::downgrade(self), Arc::clone(&self.due)));
            runtime.spawn(keep_sending(
                Arc::downgrade(self),
                Arc::clone(&self.groups_due),
            ));
            runtime.spawn(live::keep_sending(
                Arc::downgrade(self),
                self.sink.live.due(),
            ));
        }
    }

    /// Ends the turns a stopped host left running, which opens the queue. One
    /// that only waited for a place waits again: no agent got anything of it.
    /// Nothing starts before that, so none of them is this host's.
    fn open(&self) -> bool {
        if self.is_open() {
            return true;
        }
        let cut_off = self.end_open(Scope::All, |turn| {
            let began = turn.state == TurnState::Running && turn.started_at.is_some();
            began.then_some(End::Failed("host_stopped"))
        });
        match cut_off.and_then(|_| self.queue_again()) {
            Ok(()) => self.open.store(true, Ordering::Release),
            Err(error) => log::error!("[crew-rooms] the queue stays closed: {error}"),
        }
        self.is_open()
    }

    /// Puts the turns that are taken and have not begun back in the queue.
    fn queue_again(&self) -> rusqlite::Result<()> {
        let mut changed = Vec::new();
        for turn in self.store.open_turns(Scope::All)? {
            if turn.state == TurnState::Running && turn.started_at.is_none() {
                changed.extend(self.store.requeue(&turn.id, Wait::for_the_host(0), now())?);
            }
        }
        for turn in &changed {
            log_turn("waits", turn);
        }
        self.send_changes(&changed);
        Ok(())
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn store(&self) -> &RoomStore {
        &self.store
    }

    pub(super) fn relay(&self) -> &WsRelaySink {
        &self.relay
    }

    pub(super) fn live(&self) -> &Live {
        &self.sink.live
    }

    pub(super) fn is_member_chat(&self, chat: &str) -> bool {
        self.crew.member_of_chat(chat).is_some()
    }

    /// Looks at the queue again.
    pub(super) fn wake(&self) {
        self.due.notify_one();
    }

    /// [`Self::send_with`] without files.
    #[cfg(test)]
    pub fn send(
        &self,
        group_id: &str,
        text: &str,
        mentions: &[String],
        command: Option<&str>,
    ) -> Result<Vec<Entry>, RoomError> {
        self.send_with(group_id, text, mentions, &[], command)
    }

    /// Posts a person's message with the files it has by id, and queues a turn
    /// for everyone it is for: those it mentions, or else who leads the group.
    /// Answers the message and its turns, also when `command` posted them
    /// before.
    pub fn send_with(
        &self,
        group_id: &str,
        text: &str,
        mentions: &[String],
        files: &[String],
        command: Option<&str>,
    ) -> Result<Vec<Entry>, RoomError> {
        // Before any refusal: the group may have changed since.
        if let Some(command) = command {
            let sent = self.store.sent(group_id, command)?;
            if !sent.is_empty() || self.store.is_taken_back(command)? {
                return Ok(sent);
            }
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let crew = self.crew.state();
        let group = crew
            .group(group_id)
            .ok_or_else(|| CrewError::UnknownGroup(group_id.to_string()))?;
        if group.archived {
            return Err(RoomError::Archived);
        }
        let text = text.trim();
        if text.is_empty() && files.is_empty() {
            return Err(RoomError::Invalid("the message is empty".to_string()));
        }
        if text.len() > MAX_MESSAGE_BYTES {
            return Err(RoomError::Invalid(format!(
                "a message may hold {MAX_MESSAGE_BYTES} bytes"
            )));
        }
        let mut mentioned: Vec<String> = Vec::new();
        for id in mentions {
            if !group.members.contains(id) {
                return Err(RoomError::Invalid(
                    "a mentioned member is not in the group".to_string(),
                ));
            }
            if !mentioned.contains(id) {
                mentioned.push(id.clone());
            }
        }
        if mentioned.len() > MAX_MENTIONS {
            return Err(RoomError::Invalid(format!(
                "a message may mention {MAX_MENTIONS} members"
            )));
        }
        let answering = if mentioned.is_empty() {
            vec![group.lead.clone().ok_or(RoomError::NeedsMention)?]
        } else {
            mentioned.clone()
        };
        let targets = answering
            .iter()
            .map(|id| target(&crew, id))
            .collect::<Result<Vec<_>, _>>()?;
        if !self.is_cleared(group_id) {
            return Err(RoomError::Unavailable);
        }

        let files = self.files_to_send(group_id, files)?;
        let only_files = text.is_empty();
        let words = if only_files {
            stand_in(&files)
        } else {
            text.to_string()
        };
        let sent = Sent {
            group: group_id,
            text: &words,
            mentions: &mentioned,
            files: &files,
            only_files,
            command,
        };
        let entries = self.store.post_message(sent, targets, now())?;
        self.keep_only_in_a_group(group_id)?;
        for entry in &entries {
            if let Entry::Turn(turn) = entry {
                log_turn("queued", turn);
            }
        }
        let ids: Vec<String> = entries.iter().map(|entry| entry.id().to_string()).collect();
        watch::send_entries(&self.relay, &self.store, group_id, &ids);
        self.groups_changed();
        self.wake();
        Ok(entries)
    }

    /// Queues the work of a turn that failed or was stopped again. Answers the
    /// new turn, also when `command` queued it before.
    pub fn retry(&self, id: &str, command: Option<&str>) -> Result<Turn, RoomError> {
        if let Some(command) = command {
            if let Some(retried) = self.store.retried(id, command)? {
                return Ok(retried);
            }
        }
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let turn = self.store.turn(id)?.ok_or(RoomError::TurnNotFound)?;
        if !matches!(turn.state, TurnState::Failed | TurnState::Stopped) {
            return Err(RoomError::TurnState(
                "only a turn that failed or was stopped can be tried again",
            ));
        }
        self.check_retry(&turn)?;
        let crew = self.crew.state();
        hand_offs::check_group(&crew, &turn)?;
        let again = NewTurn::again(&turn, target(&crew, &turn.member_id)?, command);
        let queued = self.store.queue(&again, now())?;
        if let Some(group_id) = &turn.group_id {
            self.keep_only_in_a_group(group_id)?;
        }
        log_turn("queued", &queued);
        self.send_changes(std::slice::from_ref(&queued));
        self.wake();
        Ok(queued)
    }

    /// Stops the turn `id` and every turn it led to. Answers how many were
    /// open.
    pub fn stop_turn(&self, id: &str) -> Result<usize, RoomError> {
        if self.store.turn(id)?.is_none() {
            return Err(RoomError::TurnNotFound);
        }
        Ok(self.stop(Scope::Turn(id))?)
    }

    /// Stops everything a message or turn began.
    pub fn stop_request(&self, id: &str) -> Result<usize, RoomError> {
        if !self.store.has_request(id)? {
            return Err(RoomError::TurnNotFound);
        }
        Ok(self.stop(Scope::Request(id))?)
    }

    /// What was just stored for a group that was deleted meanwhile goes.
    fn keep_only_in_a_group(&self, group: &str) -> Result<(), RoomError> {
        if self.crew.state().group(group).is_some() {
            return Ok(());
        }
        self.clear_group(&mut self.uncleared.lock(), group);
        Err(CrewError::UnknownGroup(group.to_string()).into())
    }

    /// Ends the open turns of `scope` that `end` has an end for, and stops
    /// the chats that run one, also when the end could not be saved. Holding
    /// `active` keeps a queued turn from starting in between.
    fn end_open(
        &self,
        scope: Scope<'_>,
        end: impl Fn(&Turn) -> Option<End>,
    ) -> rusqlite::Result<usize> {
        let mut ended = Vec::new();
        let mut result = Ok(());
        {
            let active = self.active.lock();
            for turn in self.store.open_turns(scope)? {
                let Some(end) = end(&turn) else {
                    continue;
                };
                match self.store.finish(&turn.id, turn.state, end, now()) {
                    Ok(changed) => ended.extend(changed),
                    Err(error) => result = Err(error),
                }
                if let Some(running) = active.get(&turn.id) {
                    running.cancel.cancel();
                }
            }
        }
        for turn in &ended {
            log_turn("ended", turn);
        }
        self.send_changes(&ended);
        result.map(|()| ended.len())
    }

    /// Follows a change of the crew. Runs under the crew's writer lock.
    fn crew_changed(&self, view: &CrewView) {
        let now_there = group_ids(&view.state);
        let before = std::mem::replace(&mut *self.groups.lock(), now_there.clone());
        {
            let mut uncleared = self.uncleared.lock();
            for group in before.difference(&now_there) {
                self.clear_group(&mut uncleared, group);
                watch::send_deleted(&self.relay, group);
            }
            for group in now_there.difference(&before) {
                // A group that had this id and went while no host ran.
                self.clear_group(&mut uncleared, group);
            }
        }
        self.end_let_go();
        self.note_ended_chats(&view.state);
        if before != now_there {
            self.groups_changed();
        }
        self.wake();
    }

    /// Starts every queued turn that can start now. Answers how long the
    /// queue may be left alone; `None` until something wakes it.
    fn start_due(self: &Arc<Self>) -> Option<Duration> {
        if self.is_shutting_down() || !self.open() {
            return Some(ROUND);
        }
        // First: a turn that is over because of the crew keeps that reason.
        let is_clean = self.clean_up();
        self.save_again();
        self.end_late();
        let followed = self.follow_up(&self.crew.state());
        let mut queued = match self.store.queued() {
            Ok(queued) => queued,
            Err(error) => {
                log::warn!("[crew-rooms] the queue could not be read: {error}");
                return Some(ROUND);
            }
        };
        let is_saved = is_clean && followed && self.unsaved.lock().is_empty();
        if queued.is_empty() && is_saved && self.active.lock().is_empty() {
            self.wake_refused();
            return None;
        }
        who_first::in_order(&mut queued, Turn::is_by_person);
        // Read after the queue: a turn made for a new hire has it.
        let crew = self.crew.state();
        let mut changed = Vec::new();
        for turn in &queued {
            match self.step(&crew, turn) {
                Ok(turn) => changed.extend(turn),
                Err(error) => {
                    log::warn!("[crew-rooms] turn {} could not be saved: {error}", turn.id);
                }
            }
        }
        if changed.iter().any(|turn| turn.finished_at.is_some()) {
            // What an ended turn leads to is for the next look.
            self.wake();
        }
        self.send_changes(&changed);
        self.wake_refused();
        let pause = crew
            .paused_until
            .and_then(|until| until.checked_sub(now_ms()))
            .map(|left| Duration::from_millis(left.saturating_add(1)));
        Some(pause.map_or(ROUND, |pause| pause.min(ROUND)))
    }

    /// Starts, ends or marks one queued turn. Answers the turn when it
    /// changed.
    fn step(self: &Arc<Self>, crew: &CrewState, turn: &Turn) -> rusqlite::Result<Option<Turn>> {
        let member = match seat(crew, turn) {
            Ok(member) => member,
            Err(reason) => return self.give_up(turn, reason),
        };
        if now().saturating_sub(turn.created_at) > MAX_WAIT_MS {
            return self.give_up(
                turn,
                match turn.waits_for {
                    Some(WaitsFor::Host) => "no_free_place",
                    Some(WaitsFor::Place(_)) | None => "waited_too_long",
                },
            );
        }
        if turn.cause.origin() == TurnOrigin::Host && is_paused(crew, &member.id) {
            return self.store.set_waiting(&turn.id, Waiting::Paused);
        }
        let place = self.place_for(turn)?;
        let cancel = CancellationToken::new();
        let taken = {
            let mut active = self.active.lock();
            // Under the lock: a let-go from here on finds the turn running
            // and stops it. The crew change that took the seat wakes the
            // queue, and the next look ends the turn.
            if seat(&self.crew.state(), turn).is_err() {
                return Ok(None);
            }
            let place = match self.take_place(crew, member, turn, &place) {
                Ok(place) => place,
                Err(wait) => return self.store.set_waiting(&turn.id, wait),
            };
            let Some(taken) = self.store.take(&turn.id, now())? else {
                return Ok(None);
            };
            if taken.state != TurnState::Running {
                return Ok(Some(taken));
            }
            active.insert(
                turn.id.clone(),
                Active {
                    member: turn.member_id.clone(),
                    _place: place,
                    cancel: cancel.clone(),
                    unsaved_chat: None,
                },
            );
            taken
        };
        tokio::spawn(Arc::clone(self).run(taken.clone(), cancel));
        Ok(Some(taken))
    }

    fn give_up(&self, turn: &Turn, reason: &'static str) -> rusqlite::Result<Option<Turn>> {
        let failed = self
            .store
            .finish(&turn.id, TurnState::Queued, End::Failed(reason), now())?;
        if let Some(failed) = &failed {
            log_turn("ended", failed);
        }
        Ok(failed)
    }

    /// Runs a taken turn to its end and frees its place.
    async fn run(self: Arc<Self>, turn: Turn, cancel: CancellationToken) {
        let freed = self.sink.times_freed();
        let outcome = self.deliver(&turn, &cancel).await;
        let look_again = match &outcome {
            Outcome::Ended(_) => true,
            // The chat got free while this tried, and that wake is spent.
            Outcome::Wait(wait) => match wait.waiting {
                Waiting::Busy => self.sink.times_freed() != freed,
                Waiting::Paused => !is_paused(&self.crew.state(), &turn.member_id),
            },
        };
        let (tried, saved) = {
            let mut active = self.active.lock();
            let was = active.remove(&turn.id);
            let tried = Tried {
                turn: turn.id,
                chat: was.and_then(|was| was.unsaved_chat),
                outcome,
                at: now(),
            };
            let saved = self.save(&tried);
            (tried, saved)
        };
        let saved = self.settle(tried, saved);
        if look_again || !saved {
            self.wake();
        }
    }

    fn save(&self, tried: &Tried) -> rusqlite::Result<Option<Turn>> {
        if let Some(chat) = &tried.chat {
            self.store.accepted(&tried.turn, chat)?;
        }
        match tried.outcome.clone() {
            Outcome::Ended(end) => {
                self.store
                    .finish(&tried.turn, TurnState::Running, end, tried.at)
            }
            Outcome::Wait(wait) => self.store.requeue(&tried.turn, wait, tried.at),
        }
    }

    /// Tells the watchers what was saved, or keeps what was not for the next
    /// round. Answers whether it was saved.
    fn settle(&self, tried: Tried, saved: rusqlite::Result<Option<Turn>>) -> bool {
        match saved {
            // Stopped meanwhile, or its group was deleted.
            Ok(None) => true,
            Ok(Some(turn)) => {
                let what = match turn.state {
                    TurnState::Queued => "waits",
                    _ => "ended",
                };
                log_turn(what, &turn);
                // One that never reached its chat was not stopped there.
                if matches!(tried.outcome, Outcome::Ended(_)) {
                    if let Err(error) = self.ended_here(&turn) {
                        log::warn!("[crew-rooms] hand-offs of turn {} go on: {error}", turn.id);
                    }
                }
                if turn.finished_at.is_some() {
                    self.wake();
                }
                self.send_changes(&[turn]);
                true
            }
            Err(error) => {
                log::error!(
                    "[crew-rooms] the end of turn {} was not saved: {error}",
                    tried.turn
                );
                self.unsaved.lock().push(tried);
                false
            }
        }
    }

    fn save_again(&self) {
        let unsaved = std::mem::take(&mut *self.unsaved.lock());
        for tried in unsaved {
            let saved = self.save(&tried);
            self.settle(tried, saved);
        }
    }

    /// The host is going down and takes its agents with it.
    fn is_shutting_down(&self) -> bool {
        self.acp
            .persistence()
            .is_some_and(|persistence| persistence.is_process_shutdown())
    }

    /// Sends turns that changed to the watchers of their groups.
    fn send_changes(&self, turns: &[Turn]) {
        if turns.is_empty() {
            return;
        }
        let mut by_group: HashMap<&str, Vec<String>> = HashMap::new();
        for turn in turns {
            if turn.state != TurnState::Running {
                self.live().end(&turn.id);
            }
            if let Some(group) = turn.group_id.as_deref() {
                by_group.entry(group).or_default().push(turn.id.clone());
            }
        }
        for (group, ids) in by_group {
            watch::send_entries(&self.relay, &self.store, group, &ids);
        }
        self.groups_changed();
    }

    /// The list of groups shows something new. While the queue is closed no
    /// task sends it.
    fn groups_changed(&self) {
        if self.runtime.get().is_some() {
            self.groups_due.notify_one();
        } else {
            watch::send_groups(&self.relay, &self.crew, &self.store);
        }
    }
}

/// Sends the list of groups after each change, a burst of changes as one
/// delta, until the engine is gone.
async fn keep_sending(engine: Weak<RoomsEngine>, due: Arc<Notify>) {
    loop {
        due.notified().await;
        let Some(engine) = engine.upgrade() else {
            return;
        };
        watch::send_groups(&engine.relay, &engine.crew, &engine.store);
        drop(engine);
        tokio::time::sleep(GROUPS_EVERY).await;
    }
}

/// Starts due turns until the engine is gone.
async fn keep_starting(engine: Weak<RoomsEngine>, due: Arc<Notify>) {
    loop {
        let left_alone = match engine.upgrade() {
            Some(engine) => engine.start_due(),
            None => return,
        };
        match left_alone {
            Some(left_alone) => {
                tokio::select! {
                    () = due.notified() => {}
                    () = tokio::time::sleep(left_alone) => {}
                }
            }
            None => due.notified().await,
        }
    }
}

/// The member `turn` was made for, unless that hire was let go.
fn hired<'a>(crew: &'a CrewState, turn: &Turn) -> Option<&'a CrewMember> {
    crew.member(&turn.member_id)
        .filter(|member| hire(member) == turn.hire)
}

/// The member `turn` was made for, or why it can no longer take it.
fn seat<'a>(crew: &'a CrewState, turn: &Turn) -> Result<&'a CrewMember, &'static str> {
    let member = hired(crew, turn).ok_or("member_gone")?;
    if let Some(id) = &turn.group_id {
        let group = crew.group(id).ok_or("group_deleted")?;
        if !group.members.contains(&member.id) {
            return Err("not_in_group");
        }
    }
    Ok(member)
}

fn hire(member: &CrewMember) -> i64 {
    i64::try_from(member.created_at).unwrap_or(i64::MAX)
}

fn target(crew: &CrewState, id: &str) -> Result<Target, RoomError> {
    let member = crew
        .member(id)
        .ok_or_else(|| CrewError::UnknownMember(id.to_string()))?;
    Ok(Target {
        member_id: member.id.clone(),
        name: member.name.clone(),
        hire: hire(member),
    })
}

fn group_ids(crew: &CrewState) -> HashSet<String> {
    crew.groups.iter().map(|group| group.id.clone()).collect()
}

fn now() -> i64 {
    i64::try_from(now_ms()).unwrap_or(i64::MAX)
}

fn log_turn(what: &str, turn: &Turn) {
    log::info!(
        "[crew-rooms] turn {} of {} {what} (state {:?}, cause {:?}, hop {}, request {}, reason {})",
        turn.id,
        turn.member_id,
        turn.state,
        turn.cause,
        turn.hop,
        turn.request_id,
        turn.reason.as_deref().unwrap_or("none"),
    );
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
