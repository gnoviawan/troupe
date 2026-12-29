//! Where a job stands for the places that tell of it in one line: Today, the marks of the rail and
//! Activity. The words of its card are in [`crate::crew_works`].

use std::collections::BTreeSet;

use troupe_protocol::ws::{CrewWork, CrewWorkPhase as Phase, CrewWorkState as Is, CrewWorkWhy as Why};

use crate::crew_rooms::Turn;
use crate::crew_works::{About, count, is_line, is_seen, line};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// An offer, or one that was left before its first round. Its card tells of it.
    Quiet,
    Works,
    /// Nothing runs until then. It goes on by itself.
    Later(i64),
    /// Held up by the pause of its teammate or of the crew.
    Paused,
    /// Its round waits for the person's yes or answer. That request has its own row and is counted there.
    Asks,
    /// It stands still until the person answers on its card.
    NeedsYou,
    Done,
    /// Over, and not done.
    Left,
}

#[must_use]
pub fn stand(work: &CrewWork, paused: bool, now: i64) -> Stand {
    match work.state {
        // A newer computer has a state this app has no word for. What it asks for is still an answer.
        Is::Unknown if !work.answers.is_empty() => Stand::NeedsYou,
        Is::Offered | Is::Unknown => Stand::Quiet,
        Is::Working if work.phase == Some(Phase::NeedsYou) => Stand::Asks,
        // A pause lets the round that runs end.
        Is::Working if paused && matches!(work.phase, None | Some(Phase::FreePlace | Phase::YourMessage)) => Stand::Paused,
        Is::Working => Stand::Works,
        Is::Waiting if paused => Stand::Paused,
        Is::Waiting => work.next_at.map(ms).filter(|at| *at > now).map_or(Stand::Works, Stand::Later),
        Is::Halted => Stand::NeedsYou,
        Is::Ended if work.why == Some(Why::Done) => Stand::Done,
        Is::Ended if is_line(work) => Stand::Quiet,
        Is::Ended => Stand::Left,
    }
}

/// A moment as the app counts it.
#[must_use]
pub fn ms(at: u64) -> i64 {
    i64::try_from(at).unwrap_or(i64::MAX)
}

/// "“Five suppliers”, 2 of 5".
#[must_use]
pub fn how_far(work: &CrewWork) -> String {
    let goal = format!("“{}”", work.goal.trim());
    count(work).map_or_else(|| goal.clone(), |count| format!("{goal}, {count}"))
}

/// What stands between the teammate's name and the title of a job that wants an answer.
#[must_use]
pub fn wants(work: &CrewWork) -> &'static str {
    match work.why {
        Some(Why::Asks) => "has a question about",
        Some(Why::Stuck) => "is stuck on",
        Some(Why::Cannot) => "can't finish",
        _ => "needs your answer on",
    }
}

/// Why it wants an answer: the teammate's question, else the words of the card.
#[must_use]
pub fn reason(work: &CrewWork, about: &About<'_>) -> String {
    let asked = work.said.as_deref().map(str::trim).filter(|said| work.why == Some(Why::Asks) && !said.is_empty());
    asked.map_or_else(|| line(work, about), str::to_owned)
}

/// "5 of 5 · 1 not checked": what stands under the title of a job that is done.
#[must_use]
pub fn result(work: &CrewWork) -> String {
    let unchecked = work.parts.iter().filter(|part| part.done && !is_seen(part)).count();
    let unchecked = match unchecked {
        0 if work.parts.is_empty() => Some("Not checked".to_owned()),
        0 => None,
        n => Some(format!("{n} not checked")),
    };
    count(work).into_iter().chain(unchecked).collect::<Vec<_>>().join(" · ")
}

/// The first line of its row in Activity, about the teammate called `name`.
#[must_use]
pub fn title(work: &CrewWork, stand: Stand, name: &str) -> String {
    let goal = work.goal.trim();
    match stand {
        Stand::NeedsYou => format!("{name} {} “{goal}”", wants(work)),
        Stand::Later(_) => format!("{name} goes on with “{goal}” later"),
        Stand::Paused => format!("“{goal}” is paused"),
        Stand::Done => format!("{name} finished “{goal}”"),
        Stand::Left => format!("“{goal}” didn't finish"),
        Stand::Works | Stand::Asks | Stand::Quiet => format!("{name} is working on “{goal}”"),
    }
}

/// Whether the turn `turn` of its chat is the answer the job began with, or one of its rounds.
#[must_use]
pub fn has_turn(work: &CrewWork, turn: &str) -> bool {
    work.turn_id == turn || work.round_turns.iter().any(|round| round == turn)
}

/// Whether the answer of the routine run `run` began the job.
#[must_use]
pub fn began_in_run(work: &CrewWork, run: &str) -> bool {
    work.turn_id.strip_prefix("routine-") == Some(run)
}

/// `turns` in the order they were asked for, as [`handed_on`] reads them for each job.
#[must_use]
pub fn oldest_first(turns: &[Turn]) -> Vec<&Turn> {
    let mut out: Vec<&Turn> = turns.iter().collect();
    out.sort_by_key(|turn| (turn.created_at, turn.seq));
    out
}

/// The ids of the turns that were handed on in the rounds of a job, and of those they handed on.
#[must_use]
pub fn handed_on<'a>(oldest_first: &[&'a Turn], work: &CrewWork) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    for turn in oldest_first {
        let in_round = turn.from_chat_turn_id.as_deref().is_some_and(|from| has_turn(work, from));
        if in_round || turn.from_turn_id.as_deref().is_some_and(|from| out.contains(from)) {
            out.insert(turn.id.as_str());
        }
    }
    out
}

#[cfg(test)]
#[path = "crew_works_told_tests.rs"]
mod tests;
