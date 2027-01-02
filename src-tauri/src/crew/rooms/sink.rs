//! What each chat works on, from the events of every agent. A member whose
//! chat gets free is what a queued turn waits for.
//!
//! The host starts turns of its own to go on with earlier work: when a
//! sub-agent reports, or after it moved the chat to another account. Such a
//! turn belongs to the work of the turn before it ([`Work`]), so it uses the
//! limits of that turn and ends what that turn began.
//!
//! In a group's chat such work can go on after the turn the group waited for.
//! That is [`Late`] work, which gets an entry of its own in the group.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use parking_lot::Mutex;
use serde_json::Value;
use tokio::sync::oneshot;

mod for_jobs;
mod for_phone;
mod in_circles;

pub(super) use for_phone::{Later, SaidLater};

use super::engine::RoomsEngine;
use super::live::Live;
use super::model::{is_engine_turn, turn_of_chat_turn};
use super::works::Opened;
use crate::acp::events;
use crate::acp::limit_runtime::is_notice_turn;
use crate::acp::orchestrator::WAKE_TURN_PREFIX;
use crate::acp::session_persistence::is_upkeep_tool;
use crate::acp::work_turn::WorkTurn;
use crate::crew::circles::{ended_so, Circles};
use crate::crew::store::now_ms;
use crate::web::prompt_turn::TurnOrigin;
use crate::web::sink::{AcpEvent, EventSink};

/// How a turn ended in its chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    Done,
    /// Someone stopped it.
    Cancelled,
    Failed,
    /// The host stopped it: the member did the same step so many times.
    InCircles(u32),
    /// The host cut it off to go on with another account, and did not go on.
    MoveFailed,
}

/// Work of a member's chat that is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Over {
    /// Its last turn.
    pub(super) turn: String,
    pub(super) how: How,
}

/// The end of work of a member's chat, until the engine used it.
pub(super) struct EndedWork {
    pub(super) chat: String,
    /// The turn that began it.
    pub(super) root: String,
    pub(super) how: How,
    /// A person began it.
    pub(super) by_person: bool,
    /// The row of `root` has to hear of it.
    pub(super) followed: bool,
    /// The job that goes on in the chat heard of it.
    pub(super) heard: bool,
    /// The person did not hear of it: the job says when.
    pub(super) held_back: bool,
    /// The limit of the AI ended it, at this time (epoch ms).
    pub(super) at_limit: Option<u64>,
}

/// Work of a group's chat that no turn of the group waits for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Late {
    /// The entry that shows it. It gets one with its first words, or with what
    /// it asks the user.
    entry: Option<String>,
    /// The agent went on by itself, without a turn.
    unprompted: bool,
    /// It is of a job that a person stopped, and nobody hears its words.
    is_stopped: bool,
}

/// [`Late`] work as the engine needs it to make its entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LateWork {
    pub(super) chat: String,
    /// The turn that says for whom it is, like [`RoomsSink::work_of_member`].
    pub(super) works_for: String,
    /// The newest turn of it.
    pub(super) turn: String,
    pub(super) entry: Option<String>,
    pub(super) unprompted: bool,
}

/// Late work that is over.
pub(super) struct EndedLate {
    pub(super) work: LateWork,
    pub(super) how: How,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Runs,
    /// Its turn was cut off by a move of the chat, which goes on with it.
    Moves,
    Over(How),
}

/// One turn of a member's chat and those the host started to continue it.
struct Work {
    /// The turn that began it. The id of one that goes on with earlier work
    /// when the host does not know what: it restarted since.
    root: String,
    /// When that was (epoch ms).
    began_at: u64,
    /// The turn whose group says whether the member asks first, when that is
    /// not `root`: the host woke the chat for a sub-agent of that turn.
    asks_as: Option<String>,
    /// The newest turn of it.
    turn: String,
    stage: Stage,
    by_person: bool,
    /// This host saw no other work in the chat before it.
    is_first: bool,
    /// See [`EndedWork::followed`].
    followed: bool,
    /// See [`EndedWork::held_back`], for this turn of it.
    held_back: Option<(String, bool)>,
    /// See [`EndedWork::at_limit`].
    at_limit: Option<u64>,
    /// Its next turn is cancelled at once.
    stopping: bool,
    waiter: Option<oneshot::Sender<Over>>,
    late: Option<Late>,
    /// It took longer than a transcript waits for, so it holds up no other
    /// work any more. A next turn of it does again.
    outlived: bool,
    /// The newest turn whose words were read after an unprompted end, and all
    /// of them so far. The agent goes on behind these.
    told: Option<(String, String)>,
}

impl Work {
    fn begin(root: &str) -> Self {
        Self {
            root: root.to_string(),
            began_at: now_ms(),
            asks_as: None,
            turn: root.to_string(),
            stage: Stage::Runs,
            by_person: false,
            is_first: false,
            followed: false,
            held_back: None,
            at_limit: None,
            stopping: false,
            waiter: None,
            late: None,
            outlived: false,
            told: None,
        }
    }

    /// Whether it is on a turn that others wait for.
    fn is_at_work(&self) -> bool {
        let is_unprompted = self.late.as_ref().is_some_and(|late| late.unprompted);
        self.is_open() && !self.outlived && !is_unprompted
    }

    fn works_for(&self) -> &str {
        self.asks_as.as_ref().unwrap_or(&self.root)
    }

    fn late_work(&self, chat: &str) -> Option<LateWork> {
        let late = self.late.as_ref()?;
        Some(LateWork {
            chat: chat.to_string(),
            works_for: self.works_for().to_string(),
            turn: self.turn.clone(),
            entry: late.entry.clone(),
            unprompted: late.unprompted,
        })
    }

    fn is_open(&self) -> bool {
        !matches!(self.stage, Stage::Over(_))
    }

    /// Answers what the engine has to hear of.
    fn end(&mut self, chat: &str, how: How) -> Option<EndedWork> {
        if !self.is_open() {
            return None;
        }
        self.stage = Stage::Over(how);
        if let Some(waiter) = self.waiter.take() {
            let _ = waiter.send(Over {
                turn: self.turn.clone(),
                how,
            });
        }
        Some(EndedWork {
            chat: chat.to_string(),
            root: self.root.clone(),
            how,
            by_person: self.by_person,
            followed: std::mem::take(&mut self.followed),
            heard: false,
            held_back: self.held_back.take().is_some_and(|(_, is)| is),
            at_limit: self.at_limit.take(),
        })
    }
}

/// The turn a member's chat runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Running {
    pub(super) turn: String,
    /// The turn it goes on with, or itself. `None` when the host does not
    /// know it: it restarted since.
    pub(super) root: Option<String>,
    /// When that began (epoch ms).
    pub(super) began_at: u64,
    /// Whether a person began it, with a message or a button.
    pub(super) by_person: bool,
    /// It is being cancelled.
    pub(super) stopping: bool,
}

#[derive(Default)]
struct Chats {
    /// The running turn's id by chat; `None` for a turn without one.
    running: HashMap<String, Option<String>>,
    /// The members' chats.
    works: HashMap<String, Work>,
    /// The wake turn about to start in a chat, and the turn whose sub-agent
    /// it is for.
    wakes: HashMap<String, (String, String)>,
    /// What sub-agents told the members' chats.
    reports: HashMap<String, Vec<Report>>,
    ended: Vec<EndedWork>,
    ended_late: Vec<EndedLate>,
    /// When a chat that reached the limit of its AI goes on by itself (epoch
    /// ms). It is forgotten once a turn begins there.
    resumes: HashMap<String, u64>,
    /// The chats whose last turn ended at that limit.
    limited: HashSet<String>,
    later: Vec<SaidLater>,
}

/// A sub-agent told a chat what it did for `turn`.
struct Report {
    turn: String,
    /// The chat began a turn since. The agent may hear of the end of a
    /// sub-agent only then.
    in_turn: bool,
}

impl Chats {
    fn end(&mut self, chat: &str, how: How) {
        let Some(work) = self.works.get_mut(chat).filter(|work| work.is_open()) else {
            return;
        };
        let late = work.late_work(chat);
        self.later.extend(SaidLater::of(work, chat, how));
        let is_stopped = work.late.take().is_some_and(|late| late.is_stopped);
        self.ended
            .extend(work.end(chat, how).map(|ended| EndedWork {
                // What an agent does without a turn says nothing of a job.
                heard: late.as_ref().is_some_and(|late| late.unprompted),
                ..ended
            }));
        // An agent that went on by itself says "over" also when it was stopped.
        let how = if is_stopped { How::Cancelled } else { how };
        self.ended_late
            .extend(late.map(|work| EndedLate { work, how }));
    }

    /// Ends what the agent of `chat` did without a turn.
    fn end_unprompted(&mut self, chat: &str) -> bool {
        let is_unprompted = |work: &Work| work.late.as_ref().is_some_and(|late| late.unprompted);
        let was = self.works.get(chat).is_some_and(is_unprompted);
        if was {
            self.end(chat, How::Done);
        }
        was
    }

    /// The turn that `chat` ran is over, and does not go on elsewhere.
    fn drop_reports(&mut self, chat: &str) {
        if let Some(reports) = self.reports.get_mut(chat) {
            reports.retain(|report| !report.in_turn);
            if reports.is_empty() {
                self.reports.remove(chat);
            }
        }
    }

    /// The turn whose sub-agent the turn `wake` of `chat` is for.
    fn wakes_for(&self, chat: &str, wake: &str) -> Option<String> {
        let (id, asks_as) = self.wakes.get(chat)?;
        (id == wake).then(|| asks_as.clone())
    }

    /// Ends the work of `chat` that other work takes the place of, when
    /// nothing said that it was over.
    fn end_replaced(&mut self, chat: &str) {
        let moves = self
            .works
            .get(chat)
            .is_some_and(|work| work.stage == Stage::Moves);
        self.end(chat, if moves { How::MoveFailed } else { How::Failed });
    }
}

/// Built before the agent manager, which takes it as a sink, and attached
/// once the engine is there.
#[derive(Default)]
pub struct RoomsSink {
    chats: Mutex<Chats>,
    /// How many times a member's chat got free.
    freed: AtomicU64,
    engine: OnceLock<Weak<RoomsEngine>>,
    /// What the running sub-agents inside the members' own agents work for,
    /// by chat. One that ended is dropped.
    helpers: Mutex<HashMap<String, Vec<Weak<WorkTurn>>>>,
    /// What the members say in their groups now.
    pub(super) live: Live,
    /// The addresses that the members' tools opened.
    pub(super) opened: Opened,
    circles: Circles,
}

impl RoomsSink {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(super) fn attach(&self, engine: &Arc<RoomsEngine>) {
        if self.engine.set(Arc::downgrade(engine)).is_err() {
            log::warn!("[crew-rooms] the event sink was already attached");
        }
    }

    pub(super) fn engine(&self) -> Option<Arc<RoomsEngine>> {
        self.engine.get().and_then(Weak::upgrade)
    }

    /// Whether `chat` runs a turn, or is being moved to go on with one.
    pub(super) fn is_busy(&self, chat: &str) -> bool {
        let chats = self.chats.lock();
        chats.running.contains_key(chat)
            || chats
                .works
                .get(chat)
                .is_some_and(|work| work.stage == Stage::Moves)
    }

    /// The id of the turn `chat` runs, when it runs one that has an id.
    pub(super) fn running_turn(&self, chat: &str) -> Option<String> {
        self.chats.lock().running.get(chat).cloned().flatten()
    }

    /// [`Self::running_turn`] and what it goes on with.
    pub(super) fn running(&self, chat: &str) -> Option<Running> {
        let chats = self.chats.lock();
        let turn = chats.running.get(chat).cloned().flatten()?;
        let work = chats
            .works
            .get(chat)
            .filter(|work| work.is_open() && work.turn == turn);
        Some(Running {
            root: work
                .map(|work| work.root.clone())
                .filter(|root| !goes_on(root)),
            began_at: work.map_or_else(now_ms, |work| work.began_at),
            by_person: work.is_some_and(|work| work.by_person),
            stopping: work.is_some_and(|work| work.stopping),
            turn,
        })
    }

    /// The turn that says for whom `chat` works: the first one of its newest
    /// work, also while the chat is moved and once the work is over. A turn
    /// that goes on with work when the host does not know which
    /// ([`goes_on`]).
    pub(super) fn works_for(&self, chat: &str) -> Option<String> {
        self.work_of_member(chat)
            .or_else(|| self.running_turn(chat))
    }

    /// [`Self::works_for`] when `chat` is a member's.
    pub(super) fn work_of_member(&self, chat: &str) -> Option<String> {
        let chats = self.chats.lock();
        Some(chats.works.get(chat)?.works_for().to_string())
    }

    /// The newest turn of a member's chat, also once it is over.
    fn newest_turn(&self, chat: &str) -> Option<String> {
        let chats = self.chats.lock();
        Some(chats.works.get(chat)?.turn.clone())
    }

    /// Whether the group waits for what `chat` does now.
    pub(super) fn is_waited_for(&self, chat: &str) -> bool {
        let chats = self.chats.lock();
        let work = chats.works.get(chat);
        work.is_some_and(|work| work.is_open() && work.late.is_none())
    }

    /// The late work `chat` does now.
    pub(super) fn late(&self, chat: &str) -> Option<LateWork> {
        let chats = self.chats.lock();
        let work = chats.works.get(chat).filter(|work| work.is_open())?;
        work.late_work(chat)
    }

    /// `entry` shows `late` from now on. `false` when that is over.
    pub(super) fn show_late(&self, late: &LateWork, entry: &str) -> bool {
        let mut chats = self.chats.lock();
        let shown = chats
            .works
            .get_mut(&late.chat)
            .filter(|work| work.is_open() && work.works_for() == late.works_for)
            .and_then(|work| work.late.as_mut())
            .filter(|late| late.entry.is_none());
        let Some(shown) = shown else {
            return false;
        };
        shown.entry = Some(entry.to_string());
        true
    }

    /// The chats that run a turn or are moved to go on with one, without those
    /// whose turn takes too long ([`Self::lets_others_go`]).
    pub(super) fn at_work(&self) -> HashSet<String> {
        let chats = self.chats.lock();
        let works = chats.works.iter();
        let at_work = works.filter(|(_, work)| work.is_at_work());
        // A turn without an id has no work that is known.
        let unknown = chats.running.keys();
        let unknown = unknown.filter(|chat| !chats.works.contains_key(*chat));
        at_work
            .map(|(chat, _)| chat)
            .chain(unknown)
            .cloned()
            .collect()
    }

    /// The work `root` of `chat` goes on, and nobody has to wait for its place
    /// any longer.
    pub(super) fn lets_others_go(&self, chat: &str, root: &str) {
        self.with_open(chat, root, |work| work.outlived = true);
    }

    /// Nobody waits any more for the work `root` of `chat`, which goes on.
    pub(super) fn outlives_its_turn(&self, chat: &str, root: &str) {
        self.with_open(chat, root, |work| {
            work.waiter = None;
            work.late.get_or_insert_default();
        });
    }

    /// What the group has of the words that the agent of `chat` wrote by itself
    /// behind those of `turn`, with these. `None` when it has none yet.
    pub(super) fn told(&self, chat: &str, turn: &str) -> Option<String> {
        let chats = self.chats.lock();
        let told = chats.works.get(chat)?.told.as_ref();
        told.filter(|(of, _)| of == turn)
            .map(|(_, text)| text.clone())
    }

    pub(super) fn set_told(&self, chat: &str, turn: &str, text: &str) {
        if let Some(work) = self.chats.lock().works.get_mut(chat) {
            work.told = Some((turn.to_string(), text.to_string()));
        }
    }

    pub(super) fn take_ended_late(&self) -> Vec<EndedLate> {
        std::mem::take(&mut self.chats.lock().ended_late)
    }

    /// A sub-agent in `chat` works for `work` until that is dropped.
    pub(super) fn helper_works(&self, chat: &str, work: &Arc<WorkTurn>) {
        let mut helpers = self.helpers.lock();
        let of_chat = helpers.entry(chat.to_string()).or_default();
        of_chat.retain(|work| work.strong_count() > 0);
        of_chat.push(Arc::downgrade(work));
    }

    /// The turns the running sub-agents inside the agent of `chat` work for.
    pub(super) fn helpers_of(&self, chat: &str) -> Vec<String> {
        let helpers = self.helpers.lock();
        let works = helpers.get(chat).into_iter().flatten();
        works.filter_map(|work| work.upgrade()?.get()).collect()
    }

    /// A sub-agent told the member's chat `chat` what it did for `turn`.
    pub(super) fn reported(&self, chat: &str, turn: &str) {
        let mut chats = self.chats.lock();
        if !chats.works.contains_key(chat) {
            return;
        }
        let reports = chats.reports.entry(chat.to_string()).or_default();
        reports.retain(|report| report.turn != turn);
        self.circles.begins_anew(chat);
        let turn = turn.to_string();
        reports.push(Report {
            turn,
            in_turn: false,
        });
    }

    /// The turns of [`Self::reported`] that `chat` may still go on with.
    pub(super) fn reported_in(&self, chat: &str) -> Vec<String> {
        let chats = self.chats.lock();
        let reports = chats.reports.get(chat).into_iter().flatten();
        reports.map(|report| report.turn.clone()).collect()
    }

    /// The first turn of what `chat` works on now, also while it is moved.
    pub(super) fn open_root(&self, chat: &str) -> Option<String> {
        let chats = self.chats.lock();
        let work = chats.works.get(chat).filter(|work| work.is_open())?;
        Some(work.root.clone())
    }

    /// The host is about to wake `chat` in the turn `wake` for a sub-agent of
    /// the turn `asks_as`, which may be of earlier work than the chat's newest.
    pub(super) fn wakes_for(&self, chat: &str, wake: &str, asks_as: String) {
        let mut chats = self.chats.lock();
        chats
            .wakes
            .insert(chat.to_string(), (wake.to_string(), asks_as));
    }

    /// [`Self::work_of_member`] for the turn `turn`, which is about to start
    /// there. The first of any other work is `turn` itself.
    pub(super) fn will_work_for(&self, chat: &str, turn: &str, origin: TurnOrigin) -> String {
        if origin == TurnOrigin::Host && goes_on(turn) {
            let wakes_for = self.chats.lock().wakes_for(chat, turn);
            if let Some(began) = wakes_for.or_else(|| self.work_of_member(chat)) {
                return began;
            }
        }
        turn.to_string()
    }

    /// [`Self::work_of_member`] while that work is not over.
    pub(super) fn open_work_of_member(&self, chat: &str) -> Option<String> {
        self.open_root(chat)?;
        self.work_of_member(chat)
    }

    /// The chat and the first turn of all work that is not over.
    pub(super) fn open_works(&self) -> Vec<(String, String)> {
        let chats = self.chats.lock();
        let open = chats.works.iter().filter(|(_, work)| work.is_open());
        open.map(|(chat, work)| (chat.clone(), work.root.clone()))
            .collect()
    }

    /// Whether `chat` is on work that a person began.
    pub(super) fn is_on_persons_work(&self, chat: &str) -> bool {
        let chats = self.chats.lock();
        let work = chats.works.get(chat);
        work.is_some_and(|work| work.is_open() && work.by_person)
    }

    /// Whether work of `chat` ended that its job has not heard of.
    pub(super) fn has_unheard(&self, chat: &str) -> bool {
        let chats = self.chats.lock();
        let mut ended = chats.ended.iter();
        ended.any(|ended| ended.chat == chat && !ended.heard)
    }

    /// The row of `root` hears of its end. `false` when `chat` is done with it.
    pub(super) fn follow(&self, chat: &str, root: &str) -> bool {
        self.with_open(chat, root, |work| work.followed = true)
            .is_some()
    }

    pub(super) fn take_ended(&self) -> Vec<EndedWork> {
        std::mem::take(&mut self.chats.lock().ended)
    }

    /// The job of `chat` goes on in `new`: it hears there what it did not yet.
    pub(super) fn job_moves(&self, chat: &str, new: &str) {
        let mut chats = self.chats.lock();
        let ended = chats.ended.iter_mut();
        for ended in ended.filter(|ended| ended.chat == chat && !ended.heard) {
            ended.chat = new.to_string();
        }
    }

    /// Puts back the ends that could not be used yet, before any newer one.
    pub(super) fn keep_ended(&self, ended: Vec<EndedWork>) {
        self.chats.lock().ended.splice(0..0, ended);
    }

    /// Answers the end of the work `root`, however many turns it takes.
    /// Nothing comes when `chat` is on other work.
    pub(super) fn end_of(&self, chat: &str, root: &str) -> oneshot::Receiver<Over> {
        let (tx, rx) = oneshot::channel();
        let mut chats = self.chats.lock();
        if let Some(work) = chats.works.get_mut(chat).filter(|work| work.root == root) {
            match work.stage {
                Stage::Over(how) => {
                    let _ = tx.send(Over {
                        turn: work.turn.clone(),
                        how,
                    });
                }
                Stage::Runs | Stage::Moves => work.waiter = Some(tx),
            }
        }
        rx
    }

    /// Whether the host goes on with the work `root` after its first turn.
    pub(super) fn goes_on(&self, chat: &str, root: &str) -> bool {
        self.with_open(chat, root, |work| {
            work.stage == Stage::Moves || work.turn != work.root
        })
        .unwrap_or(false)
    }

    /// The work `root` is to stop. Answers the turn of it that runs now; one
    /// that starts later is cancelled then.
    pub(super) fn stop(&self, chat: &str, root: &str) -> Option<String> {
        self.with_open(chat, root, |work| {
            work.stopping = true;
            (work.stage == Stage::Runs).then(|| work.turn.clone())
        })
        .flatten()
    }

    /// [`Self::stop`] of the work `root` with the job it is for: what `chat`
    /// says late in it is not shown either.
    pub(super) fn stop_with_job(&self, chat: &str, root: &str) {
        self.with_open(chat, root, |work| {
            work.stopping = true;
            if let Some(late) = &mut work.late {
                late.is_stopped = true;
            }
        });
    }

    /// The move that cut off `turn` is over. When no turn followed, its work
    /// has ended.
    pub(super) fn move_over(&self, chat: &str, turn: &str) {
        {
            let mut chats = self.chats.lock();
            let cut_off = |work: &&mut Work| work.is_open() && work.turn == turn;
            if chats.works.get_mut(chat).filter(cut_off).is_none() {
                return;
            }
            chats.end(chat, How::MoveFailed);
        }
        self.member_chat_freed(chat);
    }

    fn with_open<T>(&self, chat: &str, root: &str, f: impl FnOnce(&mut Work) -> T) -> Option<T> {
        let mut chats = self.chats.lock();
        let work = chats.works.get_mut(chat)?;
        (work.root == root && work.is_open()).then(|| f(work))
    }

    pub(super) fn times_freed(&self) -> u64 {
        self.freed.load(Ordering::Acquire)
    }

    /// `turn` ended in `chat`. A late end of an earlier turn leaves the
    /// running one alone.
    fn ended(&self, chat: &str, turn: Option<&str>, how: How) {
        let engine = self.engine();
        // Before the lock: only the host cuts a turn off to move its chat.
        let moves = how != How::Done && engine.as_ref().is_some_and(|e| e.is_moving(chat));
        let mut cut_off = None;
        {
            let mut chats = self.chats.lock();
            let other = match (chats.running.get(chat), turn) {
                (Some(Some(running)), Some(ended)) => running != ended,
                _ => false,
            };
            if other {
                return;
            }
            chats.running.remove(chat);
            let runs = |work: &&mut Work| work.stage == Stage::Runs;
            if !moves {
                chats.end(chat, how);
                chats.drop_reports(chat);
            } else if let Some(work) = chats.works.get_mut(chat).filter(runs) {
                work.stage = Stage::Moves;
                cut_off = Some(work.turn.clone());
            }
        }
        if let (Some(engine), Some(turn)) = (engine, cut_off) {
            engine.watch_move(chat, &turn);
        }
        self.member_chat_freed(chat);
    }

    fn member_chat_freed(&self, chat: &str) {
        if let Some(engine) = self.engine() {
            if engine.is_member_chat(chat) {
                self.freed.fetch_add(1, Ordering::AcqRel);
                engine.wake();
            }
        }
    }

    /// A member's chat took the turn `turn`: work of its own, or the next
    /// turn of the work before it. Answers the work to stop at once.
    fn began(
        &self,
        chat: &str,
        turn: Option<&str>,
        origin: TurnOrigin,
        is_groups: bool,
    ) -> Option<String> {
        self.live.began(chat);
        let mut chats = self.chats.lock();
        chats.end_unprompted(chat);
        chats.resumes.remove(chat);
        chats.limited.remove(chat);
        chats
            .running
            .insert(chat.to_string(), turn.map(str::to_string));
        let goes_on_with = turn.filter(|id| origin == TurnOrigin::Host && goes_on(id));
        if goes_on_with.is_none() {
            // Nothing said that the turn before it was over.
            chats.drop_reports(chat);
        }
        let reports = chats.reports.get_mut(chat).into_iter().flatten();
        reports.for_each(|report| report.in_turn = true);
        // Another turn may get in before the wake that was announced.
        let woken_for = turn.and_then(|id| chats.wakes_for(chat, id));
        if woken_for.is_some() {
            chats.wakes.remove(chat);
        }
        if let Some(id) = goes_on_with {
            // The group heard the end of it already, or never waited.
            let was_over = chats.works.get(chat).is_none_or(|work| !work.is_open());
            let work = chats
                .works
                .entry(chat.to_string())
                .or_insert_with(|| Work::begin(id));
            // A stop is for the work it found open, not for what comes later.
            work.stopping &= work.is_open();
            if is_groups && was_over {
                work.late.get_or_insert_default();
            }
            work.turn = id.to_string();
            work.stage = Stage::Runs;
            work.outlived = false;
            if woken_for.is_some() {
                work.asks_as = woken_for;
            }
            return work.stopping.then(|| work.root.clone());
        }
        chats.end_replaced(chat);
        match turn {
            Some(turn) => {
                let mut work = Work::begin(turn);
                work.by_person = origin == TurnOrigin::User;
                work.is_first = !chats.works.contains_key(chat);
                // A draft that the user edited, for example.
                work.late = (is_groups && !is_engine_turn(turn)).then(Late::default);
                chats.works.insert(chat.to_string(), work)
            }
            None => chats.works.remove(chat),
        };
        None
    }

    /// The agent of `chat` began or ended work without a turn.
    fn works_alone(&self, chat: &str, working: bool) {
        if !working {
            let mut chats = self.chats.lock();
            if chats.end_unprompted(chat) || chats.went_on_alone(chat) {
                drop(chats);
                self.member_chat_freed(chat);
            }
            return;
        }
        if !self.engine().is_some_and(|engine| engine.is_groups(chat)) {
            return;
        }
        let mut chats = self.chats.lock();
        if chats.running.contains_key(chat) {
            return;
        }
        if let Some(work) = chats.works.get_mut(chat).filter(|work| !work.is_open()) {
            work.stage = Stage::Runs;
            work.stopping = false;
            work.late = Some(Late {
                entry: None,
                unprompted: true,
                is_stopped: false,
            });
        }
    }

    /// The agent of `chat` said something: late work that did is shown, and
    /// the words go to those who watch the group.
    fn said(&self, chat: &str, event: &Value) {
        // A sub-agent did.
        if event.get("parentToolCallId").is_some() {
            return;
        }
        if event["role"] == "thought" {
            self.live.pause(chat);
        }
        let text = event["content"]["text"].as_str();
        let Some(text) = text.filter(|_| event["role"] == "agent") else {
            return;
        };
        // What the agent says without a turn may be the end of what it said in
        // the turn before. That is seen once it is over.
        let is_hidden = |late: LateWork| late.entry.is_none() && !late.unprompted;
        let is_shown = !self.late(chat).is_some_and(is_hidden);
        let Some(text) = self.live.to_show(chat, text, is_shown) else {
            return;
        };
        if !is_shown {
            if let Some(engine) = self.engine() {
                engine.late_entry(chat);
            }
        }
        if let Some(turn) = self.shown_turn(chat) {
            let group_of = |turn: &str| self.engine()?.group_of_running(turn);
            self.live.add(chat, &turn, &text, group_of);
        }
    }

    /// The turn of the transcripts that shows what `chat` says now.
    fn shown_turn(&self, chat: &str) -> Option<String> {
        let chats = self.chats.lock();
        let work = chats.works.get(chat)?;
        if work.stage != Stage::Runs {
            return None;
        }
        match &work.late {
            None => turn_of_chat_turn(&work.root)
                .filter(|_| is_engine_turn(&work.root))
                .map(str::to_string),
            Some(late) => late.entry.clone().filter(|_| !late.unprompted),
        }
    }

    /// `chat` began to use a tool. The words after that are a new text, in the
    /// saved answer too. When a sub-agent did, those before it stay until then.
    fn used_tool(&self, chat: &str, tool: &Value) {
        if tool["_meta"]["claudeCode"]["parentToolUseId"].is_string() {
            self.live.pause(chat);
        } else {
            self.live.clear(chat);
            self.counts_as_work(chat, tool);
        }
    }

    /// Keeps that the turn on screen used `tool`, unless the member only got itself ready
    /// with it.
    fn counts_as_work(&self, chat: &str, tool: &Value) {
        if tool.as_object().is_some_and(is_upkeep_tool) {
            return;
        }
        let Some((engine, turn)) = self.engine().zip(self.shown_turn(chat)) else {
            return;
        };
        if let Err(error) = engine.store().used_a_tool(&turn) {
            log::warn!("[crew-rooms] that turn {turn} used a tool was not saved: {error}");
        }
    }
}

/// Whether a turn the host starts goes on with what the chat did before.
/// Every other one brings work of its own.
pub(crate) fn goes_on(turn: &str) -> bool {
    turn.starts_with(WAKE_TURN_PREFIX) || is_notice_turn(turn)
}

/// How the turn ended whose `acp:prompt_complete` is `end`.
fn how(end: &Value) -> How {
    if let Some(times) = ended_so(end) {
        return How::InCircles(times);
    }
    match end["stopReason"].as_str() {
        Some("cancelled") => How::Cancelled,
        // The host's own terminators.
        Some("error" | "timeout" | "crashed") => How::Failed,
        _ => How::Done,
    }
}

/// Reads what a tool gave on a thread that may wait: it can be a whole page,
/// and the connection of the agent waits for this one.
fn hear_beside(engine: Arc<RoomsEngine>) {
    let hear = move || engine.crew().known.catch_up();
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => {
            runtime.spawn_blocking(hear);
        }
        Err(_) => hear(),
    }
}

impl EventSink for RoomsSink {
    fn emit(&self, event: &AcpEvent) {
        let Some(chat) = event.sid.as_deref() else {
            return;
        };
        let tool = match event.type_ {
            events::EVENT_TOOL_CALL => &event.payload["toolCall"],
            events::EVENT_TOOL_CALL_UPDATE => &event.payload["update"],
            _ => &Value::Null,
        };
        if crate::acp::session_trace::is_carrier(tool) {
            return;
        }
        crate::crew::told::hears(chat, event);
        crate::crew::remembered::hears(chat, event, || self.newest_turn(chat));
        crate::crew::made::hears(chat, event, || self.newest_turn(chat));
        self.opened.hears(chat, event, || {
            let engine = self.engine();
            engine.is_some_and(|engine| engine.is_member_chat(chat))
        });
        self.hears_steps(chat, event);
        if let Some(engine) = self.engine() {
            engine.hears_size(chat, event);
            crate::crew::requests::look_after(engine.crew(), chat, event);
            let known = &engine.crew().known;
            if known.hears(chat, event, || engine.is_member_chat(chat)) {
                hear_beside(engine);
            }
        }
        match event.type_ {
            events::EVENT_PROMPT_COMPLETE => {
                let text = |key: &str| event.payload.get(key).and_then(Value::as_str);
                let turn = text("turnId").filter(|id| !id.is_empty());
                self.note_limit(chat, turn, &event.payload);
                self.ended(chat, turn, how(&event.payload));
            }
            events::EVENT_CLAUDE_LIMIT_ACTION
            | events::EVENT_CODEX_LIMIT_ACTION
            | events::EVENT_ANTIGRAVITY_LIMIT_ACTION => self.limit_action(chat, &event.payload),
            events::EVENT_SESSION_CLOSED => self.ended(chat, None, How::Failed),
            events::EVENT_MESSAGE_CHUNK => self.said(chat, &event.payload),
            events::EVENT_TOOL_CALL => self.used_tool(chat, &event.payload["toolCall"]),
            events::EVENT_AGENT_WORKING => {
                self.works_alone(chat, event.payload["working"] == true);
            }
            _ => {}
        }
    }

    fn note_prompt_accepted(&self, session_id: &str, turn_id: Option<&str>, origin: TurnOrigin) {
        let engine = self.engine();
        if !engine
            .as_ref()
            .is_some_and(|engine| engine.is_member_chat(session_id))
        {
            let mut chats = self.chats.lock();
            chats
                .running
                .insert(session_id.to_string(), turn_id.map(str::to_string));
            chats.end_replaced(session_id);
            chats.works.remove(session_id);
            chats.reports.remove(session_id);
            return;
        }
        let is_groups = engine
            .as_ref()
            .is_some_and(|engine| engine.is_groups(session_id));
        let to_stop = self.began(session_id, turn_id, origin, is_groups);
        let Some(engine) = engine else {
            return;
        };
        if let Some(root) = to_stop {
            engine.cancel_work(session_id, &root);
        }
        // The card of a job says what its chat is on.
        engine.wake();
    }

    fn note_turn_claim_released(&self, session_id: &str) {
        self.member_chat_freed(session_id);
    }
}
