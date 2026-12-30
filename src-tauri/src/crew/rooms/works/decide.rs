//! What a job does once a turn of its chat ended. One pure function, so that
//! who starts the next round, who sends a push and who marks a chat unread
//! cannot disagree.

use troupe_protocol::ws::{work_progress, CrewWorkFound, CrewWorkPart, CrewWorkState, CrewWorkWhy};

use super::{told, Counts, LastLook, Wish, Work, MAX_LATE_MS};

/// Rounds in a row that may bring nothing new.
const MAX_STUCK: u32 = 3;
/// Times a member may wait without a newly done part.
const MAX_LOOKS: u32 = 6;
/// The failed round in a row at which the job halts. One in which the member
/// went in circles is one too.
const MAX_FAILED: u32 = 2;
const MINUTE_MS: u64 = 60 * 1000;
const MIN_WAIT_MS: u64 = 15 * MINUTE_MS;
const MAX_WAIT_MS: u64 = 24 * 60 * MINUTE_MS;

/// How a turn of the chat ended, or that it did not yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Finished,
    /// By a person.
    Stopped,
    /// It is still open and waits for a yes or an answer of the person.
    NeedsYou,
    Failed,
    /// Troupe stopped it: the member did the same step so many times.
    InCircles(u32),
    /// The AI's limit is reached. `until` when it is known to pass, and the
    /// chat then goes on by itself.
    AiLimit {
        until: Option<u64>,
    },
    /// The host stopped in the middle.
    CutOff {
        may_have_acted: bool,
    },
    /// The members reached the limit of their hand-offs.
    HandOffLimit,
}

/// What the job does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing changes.
    Stay,
    Round,
    LastLook,
    /// The same round once more, not before `at`.
    Again {
        at: u64,
    },
    Wait {
        until: u64,
        why: Option<CrewWorkWhy>,
    },
    Halt(CrewWorkWhy),
    End(CrewWorkWhy),
}

/// What the person hears of a turn that ended, by a push and the unread mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Telling {
    /// Nothing: another round follows, and the job tells of itself once.
    Later,
    /// What the turn of any other chat tells.
    OfTheTurn,
    /// The job is over.
    Over,
    /// The job stands still until the person does something.
    Asks,
}

impl Step {
    /// What the person hears of the turn that this step follows.
    #[must_use]
    pub const fn telling(self) -> Telling {
        match self {
            Self::Round | Self::LastLook | Self::Again { .. } | Self::Wait { .. } => Telling::Later,
            Self::Stay | Self::End(CrewWorkWhy::Stopped) => Telling::OfTheTurn,
            // It is not done, and the person has to begin it again.
            Self::Halt(_) | Self::End(CrewWorkWhy::ChatGone) => Telling::Asks,
            Self::End(_) => Telling::Over,
        }
    }
}

/// What follows a turn that ended as `how`. The first rule that fits counts.
#[must_use]
pub fn decide(work: &Work, how: TurnEnd, now: u64) -> Step {
    let counts = counts_after(work, how);
    let is_round = work.open_round.is_some();
    let is_last_look = is_round && work.last_look == LastLook::Due;
    let is_silent = work.wish.is_none();

    if how == TurnEnd::Stopped {
        return Step::End(CrewWorkWhy::Stopped);
    }
    if how == TurnEnd::NeedsYou {
        return Step::Stay;
    }
    if !is_round && is_silent && how != TurnEnd::HandOffLimit {
        // The person wrote in between, and nothing of the job was touched.
        if work.state == CrewWorkState::Waiting {
            return Step::Stay;
        }
        if work.last_look == LastLook::Due {
            return Step::LastLook;
        }
    }
    if work.wish == Some(Wish::AskUser) {
        return Step::Halt(CrewWorkWhy::Asks);
    }
    // The reply is the result, so one that broke off is none. A last look that
    // took nothing back confirms what was said before it.
    let is_whole_turn = matches!(how, TurnEnd::Finished | TurnEnd::HandOffLimit);
    let says_done = is_whole_turn && (work.wish == Some(Wish::Done) || (is_last_look && is_silent));
    if says_done && is_whole(work) {
        let is_checked = is_last_look || work.last_look == LastLook::Made || is_proven(work);
        return if is_checked {
            Step::End(CrewWorkWhy::Done)
        } else {
            Step::LastLook
        };
    }
    if work.wish == Some(Wish::Cannot) {
        return Step::Halt(CrewWorkWhy::Cannot);
    }
    match how {
        TurnEnd::Failed if counts.failed >= MAX_FAILED => return Step::Halt(CrewWorkWhy::Failed),
        TurnEnd::InCircles(_) if counts.failed >= MAX_FAILED => {
            return Step::Halt(CrewWorkWhy::Stuck)
        }
        TurnEnd::Failed | TurnEnd::InCircles(_) => {
            return Step::Again {
                at: now.saturating_add(MINUTE_MS),
            }
        }
        // The chat may still go on a little later. One that stands long after
        // its time is no reason to try for ever.
        TurnEnd::AiLimit { until: Some(until) }
            if until.saturating_add(MAX_LATE_MS) > now && work.rounds <= work.rounds_max =>
        {
            return Step::Wait {
                until,
                why: Some(CrewWorkWhy::AiLimit),
            }
        }
        TurnEnd::AiLimit { .. } => return Step::Halt(CrewWorkWhy::AiLimit),
        TurnEnd::CutOff {
            may_have_acted: true,
        } => return Step::Halt(CrewWorkWhy::Restarted),
        TurnEnd::HandOffLimit => return Step::Halt(CrewWorkWhy::HandOffs),
        _ => {}
    }
    if counts.since_new >= MAX_STUCK {
        return Step::Halt(CrewWorkWhy::Stuck);
    }
    if work.is_used_up(now) {
        return Step::Halt(CrewWorkWhy::Limit);
    }
    if work.wish == Some(Wish::Wait) {
        if counts.looks > MAX_LOOKS {
            return Step::Halt(CrewWorkWhy::Cannot);
        }
        let wait = work.wait_ms.unwrap_or(MIN_WAIT_MS);
        return Step::Wait {
            until: now.saturating_add(wait.clamp(MIN_WAIT_MS, MAX_WAIT_MS)),
            why: None,
        };
    }
    if is_last_look && is_silent {
        return Step::LastLook;
    }
    Step::Round
}

/// The counters of `work` with the turn that ended as `how`. A person's turn
/// counts for nothing but a newly done part and a new wait.
#[must_use]
pub fn counts_after(work: &Work, how: TurnEnd) -> Counts {
    let is_round = work.open_round.is_some();
    let mut counts = work.counts;
    if work.is_asking() {
        // The person answers, which is new too.
        counts.since_new = 0;
    }
    let has_news = has_news(work);
    if has_news {
        (counts.since_new, counts.looks) = (0, 0);
    }
    match how {
        TurnEnd::Finished => {
            let waits = work.wish == Some(Wish::Wait);
            if waits && work.state != CrewWorkState::Waiting {
                counts.looks += 1;
            } else if is_round && !waits && !has_news {
                counts.since_new += 1;
            }
            if is_round {
                counts.failed = 0;
            }
        }
        TurnEnd::Failed | TurnEnd::InCircles(_) if is_round => counts.failed += 1,
        // Only errors in a row are the same round again.
        _ if is_round => counts.failed = 0,
        _ => {}
    }
    counts
}

/// Whether a part became done that was open before the turn. A done part under
/// another name is none.
fn has_news(work: &Work) -> bool {
    let done = |parts: &[CrewWorkPart]| parts.iter().filter(|part| part.done).count();
    let was_open = |part: &CrewWorkPart| {
        let before = told::find(&work.before, &part.text);
        before.is_some_and(|before| !before.done)
    };
    done(&work.parts) > done(&work.before)
        || work.parts.iter().any(|part| part.done && was_open(part))
}

fn is_whole(work: &Work) -> bool {
    let (done, of) = work_progress(&work.parts, work.total);
    of > 0 && done == of
}

fn is_proven(work: &Work) -> bool {
    let mut done = work.parts.iter().filter(|part| part.done);
    done.all(|part| part.found == Some(CrewWorkFound::Seen))
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
