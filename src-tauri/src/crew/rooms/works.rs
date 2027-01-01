//! Work until it is done: a job that a member goes on with, round after round,
//! until all its parts are there. The store keeps each job as one [`Work`],
//! and its card is an entry of the `works` scope of the `crew` watch.
//!
//! Three things change a job, and each has one way in:
//! - the member offers it or says how far it is: `RoomsEngine::tell_work`,
//! - a turn of its chat ended, a round or a person's: `RoomsEngine::work_turn_over`,
//! - a person presses a button of the card: `RoomsEngine::answer_work`.
//!
//! What follows a turn is in `decide` and nowhere else. A round is counted
//! with [`Work::begin_round`], and the time at work goes by [`Work::is_in`].
//!
//! A round is a turn that the engine begins in the job's chat: who starts it,
//! and why not yet, is in `super::engine::works`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use troupe_protocol::ws::{
    CrewWork, CrewWorkAnswer, CrewWorkPart, CrewWorkPhase, CrewWorkState, CrewWorkWhy,
    CrewWorksWatchDelta, CrewWorksWatchState,
};

mod changes;
mod decide;
mod left;
mod opened;
mod proofs;
mod told;
pub use changes::{Press, WorkError};
pub use decide::{counts_after, decide, Step, Telling, TurnEnd};
pub(super) use left::{left, Left};
pub(super) use opened::Opened;
pub(in crate::crew) use opened::{is_hosts_own, names_of, repeats};
pub(in crate::crew) use proofs::{also_named, file_in, in_home};
pub(super) use proofs::{Judged, Look};
pub(super) use told::find;
pub use told::{Heard, Seat, TakesAway, Told, TurnBy, WorkRefused};

use super::store::RoomStore;
use crate::crew::post::is_paused;
use crate::crew::CrewState;
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

/// Every job that is not over and the newest ones that are.
pub const WORKS_SCOPE: &str = "works";
/// The rounds of a job when the person picked no number.
pub const ROUNDS: u32 = 10;
/// The numbers of rounds a person can pick.
const ROUNDS_TO_PICK: [u32; 3] = [5, 10, 25];
/// Time at work that one yes allows.
const WORK_MS: u64 = 3 * 60 * 60 * 1000;
/// So much time of a round may be lost when the host is killed in it.
const SAVED_EVERY_MS: u64 = 5 * 60 * 1000;
/// How long the chat is left alone before the next round. What a person wrote
/// meanwhile waits in the app and goes first.
const PAUSE_MS: u64 = if cfg!(test) { 50 } else { 5 * 1000 };
/// How long a chat that is to go on by itself is waited for after its time.
pub(super) const MAX_LATE_MS: u64 = 2 * 60 * 1000;
/// How long a job that needs an answer waits for it.
const UNANSWERED_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// What the member said with its last call in a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    GoOn,
    Done,
    /// It asked the person something in its reply.
    AskUser,
    /// It waits for something outside, for [`Work::wait_ms`].
    Wait,
    Cannot,
    /// The person told it to stop.
    UserStopped,
    /// The word of a newer host.
    #[serde(other)]
    Unknown,
}

/// The round in which the member checks once more what it calls done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastLook {
    /// The round that comes next or runs is the last look.
    Due,
    Made,
    /// Also for the word of a newer host.
    #[default]
    #[serde(other)]
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Counts {
    /// Rounds in a row without a newly done part.
    pub since_new: u32,
    /// Times the member wanted to wait since the last newly done part.
    pub looks: u32,
    /// Rounds in a row that ended with an error.
    pub failed: u32,
}

/// A job as the store keeps it. A new field needs `#[serde(default)]`: the rows
/// are JSON, so they need no migration for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub rev: u64,
    pub chat_id: String,
    pub group_id: Option<String>,
    pub member_id: String,
    pub hire: i64,
    /// The turn of the chat whose answer the card stands under.
    pub turn_id: String,
    /// When that turn began. What a proof shows has to be newer.
    #[serde(default)]
    pub began_at: u64,
    pub goal: String,
    pub total: Option<u32>,
    pub parts: Vec<CrewWorkPart>,
    /// The parts as they were when the last turn ended. Every call of a turn is
    /// compared with them, so a second one replaces the first.
    pub before: Vec<CrewWorkPart>,
    pub state: CrewWorkState,
    pub phase: Option<CrewWorkPhase>,
    pub why: Option<CrewWorkWhy>,
    pub said: Option<String>,
    pub words: Option<String>,
    /// `None` until the member calls in the turn that runs.
    pub wish: Option<Wish>,
    pub wait_ms: Option<u64>,
    pub rounds: u32,
    pub rounds_max: u32,
    pub round_turns: Vec<String>,
    /// The turn of the chat that is the running round.
    pub open_round: Option<String>,
    /// The turn of the chat that was the last to count, so none counts twice.
    pub ended_turn: Option<String>,
    pub worked_ms: u64,
    pub worked_max_ms: u64,
    pub working_since: Option<u64>,
    pub counts: Counts,
    pub last_look: LastLook,
    /// The host stopped in the middle of the last turn that counted.
    #[serde(default)]
    pub was_cut_off: bool,
    /// Troupe stopped the last turn that counted, because the member did the same
    /// step again and again.
    #[serde(default)]
    pub in_circles: bool,
    /// The last round ended without a word about the job.
    #[serde(default)]
    pub was_silent: bool,
    /// It waits, and would not go on sooner for a person who says so.
    #[serde(default)]
    pub is_held: bool,
    pub next_at: Option<u64>,
    /// The command of the last press.
    pub command_id: Option<String>,
    /// The command of the last stop. It may come again after a person let the
    /// job go on, and is not for that.
    #[serde(default)]
    pub stopped_by: Option<String>,
    /// The turn in which the user changed the job from their phone, and how many
    /// rounds there were before it.
    #[serde(default)]
    pub changed_on_phone: Option<(String, usize)>,
    pub created_at: u64,
    pub changed_at: u64,
    pub ended_at: Option<u64>,
}

impl Work {
    /// Rounds follow each other or are to go on by themselves. A chat has one
    /// such job.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self.state, CrewWorkState::Working | CrewWorkState::Waiting)
    }

    /// The person holds its rounds back: its member or the crew is paused, or
    /// its group is archived.
    pub(super) fn is_paused(&self, crew: &CrewState) -> bool {
        let group = self.group_id.as_deref().and_then(|id| crew.group(id));
        is_paused(crew, &self.member_id) || group.is_some_and(|group| group.archived)
    }

    /// The member asked the person something, who answers with a message.
    #[must_use]
    pub fn is_asking(&self) -> bool {
        self.state == CrewWorkState::Halted && self.why == Some(CrewWorkWhy::Asks)
    }

    /// A person ended it before it was done.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.why == Some(CrewWorkWhy::Stopped)
    }

    /// It stands still until the members may hand off again.
    #[must_use]
    pub fn halted_by_hand_offs(&self) -> bool {
        self.state == CrewWorkState::Halted && self.why == Some(CrewWorkWhy::HandOffs)
    }

    /// The limit of its AI is reached, and nobody knew until when.
    #[must_use]
    pub fn halted_by_limit(&self) -> bool {
        self.state == CrewWorkState::Halted && self.why == Some(CrewWorkWhy::AiLimit)
    }

    /// The limit of its AI is reached, and it goes on once that has passed.
    #[must_use]
    pub fn waits_for_limit(&self) -> bool {
        self.state == CrewWorkState::Waiting && self.why == Some(CrewWorkWhy::AiLimit)
    }

    /// The last round of it, or the turn that told of it when there is none.
    #[must_use]
    pub fn last_turn(&self) -> &str {
        self.round_turns.last().unwrap_or(&self.turn_id)
    }

    /// The turn that the next round goes on with, and for whom it is with it. The
    /// first one after a change from the phone goes on with that, so that it asks
    /// first, and all after it do so too.
    #[must_use]
    pub fn goes_on_from(&self) -> &str {
        match &self.changed_on_phone {
            Some((turn, rounds)) if self.round_turns.len() <= *rounds => turn,
            _ => self.last_turn(),
        }
    }

    /// The id of the notice that the job itself has news, as it is saved now.
    /// A device shows each id once, and one turn can halt a job and end it.
    #[must_use]
    pub fn notice_id(&self) -> String {
        format!("{}:{}", self.id, self.rev)
    }

    /// Time at work until `now`.
    #[must_use]
    pub fn worked(&self, now: u64) -> u64 {
        let running = self.working_since.map(|since| now.saturating_sub(since));
        self.worked_ms.saturating_add(running.unwrap_or(0))
    }

    /// Whether it had all the rounds or all the time that the person allowed.
    fn is_used_up(&self, now: u64) -> bool {
        self.rounds >= self.rounds_max || self.worked(now) >= self.worked_max_ms
    }

    /// The presses it takes now. The card shows these and the host takes no
    /// other.
    #[must_use]
    pub fn answers(&self) -> &'static [CrewWorkAnswer] {
        use CrewWorkAnswer::{GoOn, LookNow, No, Stop};
        match (self.state, self.why) {
            (CrewWorkState::Offered, _) => &[GoOn, No],
            (CrewWorkState::Working, _)
            | (CrewWorkState::Waiting, Some(CrewWorkWhy::AiLimit))
            | (CrewWorkState::Halted, Some(CrewWorkWhy::Asks | CrewWorkWhy::HandOffs)) => &[Stop],
            (CrewWorkState::Waiting, _) if self.is_held => &[Stop],
            (CrewWorkState::Waiting, _) => &[LookNow, Stop],
            (CrewWorkState::Halted | CrewWorkState::Unknown, _) => &[GoOn, Stop],
            (
                CrewWorkState::Ended,
                // A new offer replaces an old one, and nobody pressed for that.
                Some(CrewWorkWhy::Stopped | CrewWorkWhy::Declined | CrewWorkWhy::Replaced),
            ) => &[GoOn],
            (CrewWorkState::Ended, _) => &[],
        }
    }

    /// `turn` of the chat is the next round. It is counted, unless it does a
    /// failed one again.
    pub fn begin_round(&mut self, turn: &str) {
        if self.counts.failed == 0 || self.rounds == 0 {
            self.rounds += 1;
        }
        self.state = CrewWorkState::Working;
        self.why = None;
        self.next_at = None;
        self.round_turns.push(turn.to_string());
        self.open_round = Some(turn.to_string());
    }

    /// The round that waits to begin never was.
    pub fn take_round_back(&mut self) {
        if self.open_round.take().is_some() {
            self.round_turns.pop();
            if self.counts.failed == 0 {
                self.rounds = self.rounds.saturating_sub(1);
            }
        }
    }

    /// The chat goes on with `turn`, the last one that was told to be over. A
    /// round is that same round again and is not counted twice. What it said
    /// about being done it has to say again.
    pub fn goes_on_with(&mut self, turn: &str) {
        self.ended_turn = None;
        let is_round = self.last_turn() == turn && self.turn_id != turn;
        if is_round {
            self.open_round = Some(turn.to_string());
            self.last_look = LastLook::No;
        }
        if is_round || self.why == Some(CrewWorkWhy::AiLimit) {
            (self.state, self.why) = (CrewWorkState::Working, None);
            (self.next_at, self.said) = (None, None);
        }
    }

    /// What it does from `now` on. Time counts as work only while the member is
    /// at it.
    pub fn is_in(&mut self, phase: Option<CrewWorkPhase>, now: u64) {
        self.phase = phase;
        if matches!(phase, Some(CrewWorkPhase::Round | CrewWorkPhase::LastLook)) {
            let since = *self.working_since.get_or_insert(now);
            if now.saturating_sub(since) >= SAVED_EVERY_MS {
                self.worked_ms = self.worked(now);
                self.working_since = Some(now);
            }
        } else {
            self.worked_ms = self.worked(now);
            self.working_since = None;
        }
    }

    /// Whether the job hears of the end of the work `root` of its chat, and says
    /// what follows. `is_by_person` says that a message of a person began it.
    /// What the member told of the job in it is of that turn, whoever began it.
    #[must_use]
    pub fn hears_of(&self, root: &str, is_by_person: bool) -> bool {
        let is_its = |turn: &Option<String>| turn.as_deref() == Some(root);
        let is_told = is_by_person || self.wish.is_some();
        is_its(&self.open_round)
            || (self.is_running() && self.open_round.is_none() && is_its(&self.ended_turn))
            || (is_told && (self.is_running() || self.is_asking()))
    }

    /// A turn of the chat ended as `how`: what [`decide`] says happens. Answers
    /// what the person hears of it.
    pub fn turn_over(&mut self, how: TurnEnd, now: u64) -> Telling {
        let step = decide(self, how, now);
        if step == Step::Stay {
            return step.telling();
        }
        self.counts = counts_after(self, how);
        if self.last_look == LastLook::Due && !matches!(step, Step::Again { .. } | Step::LastLook) {
            let was_made = self.open_round.is_some() && self.wish.is_some();
            self.last_look = if was_made {
                LastLook::Made
            } else {
                LastLook::No
            };
        }
        if self.open_round.is_some() || self.wish.is_some() {
            self.was_silent = self.wish.is_none() && how == TurnEnd::Finished;
        }
        self.was_cut_off = matches!(how, TurnEnd::CutOff { .. });
        self.in_circles = matches!(how, TurnEnd::InCircles(_));
        self.before = self.parts.clone();
        let said = self.said.take();
        self.rest(CrewWorkState::Working, None, now);
        match step {
            Step::Stay => {}
            Step::Round => self.next_at = Some(now.saturating_add(PAUSE_MS)),
            Step::LastLook => {
                self.last_look = LastLook::Due;
                self.next_at = Some(now.saturating_add(PAUSE_MS));
            }
            Step::Again { at } => self.next_at = Some(at),
            Step::Wait { until, why } => {
                (self.state, self.why) = (CrewWorkState::Waiting, why);
                self.next_at = Some(until);
                self.said = said;
            }
            Step::Halt(why) => {
                (self.state, self.why) = (CrewWorkState::Halted, Some(why));
                self.said = said;
            }
            Step::End(why) => self.end(why, now),
        }
        step.telling()
    }

    pub fn end(&mut self, why: CrewWorkWhy, now: u64) {
        self.rest(CrewWorkState::Ended, Some(why), now);
        self.ended_at = Some(now);
    }

    /// Nothing of it runs from `now` on, and nothing is left of the last turn.
    fn rest(&mut self, state: CrewWorkState, why: Option<CrewWorkWhy>, now: u64) {
        self.is_in(None, now);
        (self.state, self.why) = (state, why);
        self.open_round = None;
        (self.wish, self.wait_ms, self.next_at) = (None, None, None);
    }

    /// The person said yes, to `rounds` more or to what is left.
    fn start(&mut self, rounds: Option<u32>, now: u64) {
        if let Some(rounds) = rounds.or((self.rounds >= self.rounds_max).then_some(ROUNDS)) {
            self.rounds_max = self.rounds.saturating_add(rounds);
        }
        self.rest(CrewWorkState::Working, None, now);
        self.worked_max_ms = self.worked_ms.saturating_add(WORK_MS);
        self.counts = Counts::default();
        // What it does from here on nobody looked at.
        self.last_look = LastLook::No;
        self.said = None;
        self.ended_at = None;
    }

    /// The members may hand off again, and nothing else: the rounds and the time
    /// are as they were.
    fn may_hand_off(&mut self, now: u64) {
        if self.is_used_up(now) {
            self.rest(CrewWorkState::Halted, Some(CrewWorkWhy::Limit), now);
        } else {
            self.rest(CrewWorkState::Working, None, now);
        }
        self.said = None;
    }

    /// The person does not want to wait for `next_at`.
    fn look_now(&mut self, now: u64) {
        self.rest(CrewWorkState::Working, None, now);
        self.said = None;
    }

    /// The job as clients read it.
    #[must_use]
    pub fn card(&self) -> CrewWork {
        CrewWork {
            id: self.id.clone(),
            rev: self.rev,
            member_id: self.member_id.clone(),
            chat_id: self.chat_id.clone(),
            group_id: self.group_id.clone(),
            turn_id: self.turn_id.clone(),
            goal: self.goal.clone(),
            total: self.total,
            parts: self.parts.clone(),
            state: self.state,
            phase: self.phase,
            why: self.why,
            in_circles: self.in_circles && self.why == Some(CrewWorkWhy::Stuck),
            said: self.said.clone(),
            words: self.words.clone(),
            rounds: self.rounds,
            rounds_max: self.rounds_max,
            round_turns: self.round_turns.clone(),
            worked_ms: self.worked_ms,
            working_since: self.working_since,
            next_at: self.next_at,
            answers: self.answers().to_vec(),
            created_at: self.created_at,
            ended_at: self.ended_at,
        }
    }
}

/// The state of the `works` scope.
pub fn works_value(store: &RoomStore) -> rusqlite::Result<Value> {
    let works = store.works()?.iter().map(Work::card).collect();
    Ok(json!(CrewWorksWatchState { works }))
}

/// Sends the jobs `changed` as they are now, and that `removed` are gone. The
/// rows are read as the delta goes out, so a later delta never carries an older
/// row.
pub(super) fn send_works(
    relay: &WsRelaySink,
    store: &RoomStore,
    changed: &[String],
    removed: Vec<String>,
) {
    if changed.is_empty() && removed.is_empty() {
        return;
    }
    relay.watches().publish(WatchKind::Crew, WORKS_SCOPE, || {
        let works = changed.iter().filter_map(|id| {
            store.work(id).unwrap_or_else(|error| {
                log::warn!("[crew-rooms] a change of work {id} was not sent: {error}");
                None
            })
        });
        json!(CrewWorksWatchDelta {
            works: works.map(|work| work.card()).collect(),
            removed,
        })
    });
}

#[cfg(test)]
#[path = "works_tests.rs"]
pub(crate) mod tests;
