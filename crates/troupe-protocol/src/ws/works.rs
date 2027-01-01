//! A job a crew member goes on with, round after round, until it is done: the
//! card under the answer that began it, and a press on one of its buttons.
//!
//! The sets of words here grow. Each reads a word it does not know as
//! `unknown`. The host itself has such a word only when a newer one kept the
//! job. The card still says how far the job is, and [`CrewWork::answers`] says
//! which buttons it has.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a job stands. `offered`: a person has to say yes before anything
/// starts. `working`: rounds follow each other, see `phase`. `waiting`: it goes
/// on by itself at `nextAt`. `halted`: it stands still for `why` until a person
/// answers. `ended`: it is over for `why`. A client shows `unknown` as a job
/// that stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewWorkState {
    Offered,
    Working,
    Waiting,
    Halted,
    Ended,
    #[serde(other)]
    Unknown,
}

/// Why a job stands still or is over.
///
/// Halted: `limit` (the rounds are used up, or with rounds left the time),
/// `stuck` (three rounds brought nothing new, or see `inCircles`), `cannot` (the
/// member says it can't be done), `asks` (the member asked in its reply; the next
/// message of the person answers it), `ai_limit`, `failed` (two rounds in a row
/// ended with an error), `restarted` (the host stopped in a round that may have sent
/// something) and `hand_offs` (the members reached their hand-off limit).
///
/// Ended: `done`, `stopped` (by a person), `declined` (a person said no, or
/// nobody answered for a week), `left` (the member was let go, or taken out of
/// the group), `replaced` (by a newer job in the chat) and `chat_gone`.
///
/// A `waiting` job has `ai_limit` when it waits for the AI's limit to pass, and
/// none when the member waits for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewWorkWhy {
    Limit,
    Stuck,
    Cannot,
    Asks,
    AiLimit,
    Failed,
    Restarted,
    HandOffs,
    Done,
    Stopped,
    Declined,
    Left,
    Replaced,
    ChatGone,
    #[serde(other)]
    Unknown,
}

/// What a `working` job does now: `round` (the member works on it), `last_look`
/// (it checks once more what it calls done), `needs_you` (the round waits for a
/// yes or an answer), `free_place` (the round waits until the member is free)
/// or `your_message` (a message of the person goes first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewWorkPhase {
    Round,
    LastLook,
    NeedsYou,
    FreePlace,
    YourMessage,
    #[serde(other)]
    Unknown,
}

/// What the host found of the proof of a part: `seen`, `unchecked` (it is only
/// the member's word) or `missing` (the file is not there, so the part is not
/// done). A client shows `unknown` like `unchecked`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewWorkFound {
    Seen,
    Unchecked,
    Missing,
    #[serde(other)]
    Unknown,
}

/// One part of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewWorkPart {
    pub text: String,
    pub done: bool,
    /// Where a person can check it: a file, a link, or the member's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
    /// Absent as long as the member has not called the part done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<CrewWorkFound>,
    /// Epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<u64>,
}

/// A press on the card of a job. `go_on`: start, or go on after it stood
/// still. `no`: leave an offer. `stop`: end the job, with the round that runs.
/// `look_now`: do not wait for `nextAt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewWorkAnswer {
    GoOn,
    No,
    Stop,
    LookNow,
    #[serde(other)]
    Unknown,
}

/// A job a member goes on with until it is done: an entry of `works` in the
/// `works` scope of the `crew` watch. Its card stands under the answer
/// `turnId` of `chatId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewWork {
    pub id: String,
    /// Higher for each later change. Of two with one `id` the higher one
    /// counts.
    pub rev: u64,
    pub member_id: String,
    pub chat_id: String,
    /// Only on work for a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    /// The turn of `chatId` that ended with the answer the card stands under.
    /// For a group it is the `chatTurnId` of the group's turn.
    pub turn_id: String,
    pub goal: String,
    /// How many parts have to be done. Without it all of `parts` have to be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    pub parts: Vec<CrewWorkPart>,
    pub state: CrewWorkState,
    /// Only while `working`; absent between two rounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<CrewWorkPhase>,
    /// Always on a job that is `halted` or `ended`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<CrewWorkWhy>,
    /// Only with `why: "stuck"`: Troupe stopped the member, because the same step
    /// gave the same answer again and again. Without it three rounds brought
    /// nothing new.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_circles: bool,
    /// One sentence of the member about why it stands still or waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The words of the person that started the job without a press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Rounds begun, with the one that runs. 0 before the first.
    pub rounds: u32,
    /// How many are allowed. The last look may be one more.
    pub rounds_max: u32,
    /// The turns of `chatId` that are rounds of this job, the oldest first.
    pub round_turns: Vec<String>,
    /// Time at work in the rounds, without the stretch from `workingSince` on.
    pub worked_ms: u64,
    /// Set while the member is at work (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_since: Option<u64>,
    /// When it goes on by itself (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<u64>,
    /// The presses the host takes now, the main one first.
    pub answers: Vec<CrewWorkAnswer>,
    /// Epoch ms, like `endedAt`.
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
}

impl CrewWork {
    /// See [`work_progress`].
    #[must_use]
    pub fn progress(&self) -> (u32, u32) {
        work_progress(&self.parts, self.total)
    }
}

/// How many parts are done, and of how many: "2 of 5".
#[must_use]
pub fn work_progress(parts: &[CrewWorkPart], total: Option<u32>) -> (u32, u32) {
    let count = |parts: usize| u32::try_from(parts).unwrap_or(u32::MAX);
    let of = total.unwrap_or_else(|| count(parts.len()));
    let done = count(parts.iter().filter(|part| part.done).count());
    (done.min(of), of)
}

/// `works` watch state: every job that is not over and the newest ones that
/// are, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewWorksWatchState {
    pub works: Vec<CrewWork>,
}

/// A `works` delta: the jobs that are new or changed, and the ids of those that
/// went with their group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewWorksWatchDelta {
    pub works: Vec<CrewWork>,
    pub removed: Vec<String>,
}

/// Payload of `crew_work_answer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewWorkAnswerPayload {
    pub work_id: String,
    /// The `rev` of the card that was pressed. When the job changed since,
    /// nothing happens and the answer is `CREW_WORK_CHANGED`. `stop` ends the
    /// job at any `rev`.
    pub rev: u64,
    pub answer: CrewWorkAnswer,
    /// Only with `go_on`: 5, 10 or 25 rounds from here on. Without it 10, or
    /// what is left of the rounds allowed before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u32>,
}

/// The job as it is now: the reply to `crew_work_answer`, and `err.details` of
/// `CREW_WORK_CHANGED`. In those of `CREW_WORK_OTHER_RUNS` it is the other job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewWorkReply {
    pub work: CrewWork,
}
