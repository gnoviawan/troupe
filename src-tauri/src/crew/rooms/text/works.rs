//! What a member is told of a job it goes on with by itself. The host has all
//! of it and tells it whole, so nothing is lost with a new session or another
//! AI.

use troupe_protocol::ws::{work_progress, CrewWorkFound, CrewWorkPart};

use super::{flat, message_text, one_line};
use crate::crew::rooms::store::cut;
use crate::crew::rooms::works::{LastLook, Work};
use crate::crew::turns::escape_troupe_tags;

/// The tag of what the host says about a job.
const WORK: &str = "troupe-work";
/// As much as a block may hold before its proofs are cut, in bytes.
const MAX_BLOCK: usize = 8 * 1024;
/// What is left of a proof then, in bytes.
const SHORT_PROOF: usize = 120;

const BY_ITSELF: &str =
    "Troupe began this round by itself, so that you go on with the job until it is done. The user \
     sees a card with the parts and does not see this block.";
const DO_THE_OPEN_PARTS: &str =
    "Do the open parts now. Do as much as you can in this round, not one part at a time. If one \
     way failed, try another way, not the same again. Do first what needs no yes from the user, \
     and last what does.";
const BEFORE_YOU_FINISH: &str =
    "Before you finish, call crew_until_done with all parts. If the job is done, your reply is \
     the result: write it whole, for someone who read nothing in between. If not, one or two \
     sentences on what is new are enough.";
const USER_WROTE: &str =
    "The user wrote in this chat since the last round. What they said comes before this job, also \
     where it changes the job.";
const CUT_OFF: &str =
    "Troupe stopped in the middle of the last round. Look first at what you already did, and do \
     not do it twice.";
const BROKE_OFF: &str =
    "The last round broke off with an error. Look first at what you already did, and do not do it \
     twice.";
const IN_CIRCLES: &str =
    "Troupe stopped the last round, because you did the same step again and again and got the same \
     answer each time. Do that step another way now, or leave it and say so. Look first at what you \
     already did, and do not do it twice.";
const NO_REPORT: &str =
    "You ended the last round without calling crew_until_done. Without that call Troupe does not \
     know what is done.";
const LAST_LOOK: &str =
    "This is the last look. You said that the job is done. Open each proof again and compare it \
     with what the user asked for. Mark a part as not done if its proof is not there or says \
     something else. Do nothing new. Then write the whole result.";
const LAST_ROUND: &str =
    "This is the last round for now. After it Troupe asks the user whether you go on. End with \
     what you have so far and what is still missing.";

/// A round that begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// The job in this round.
    pub work: Work,
    /// The host stopped in the middle of the round before.
    pub was_cut_off: bool,
}

/// The hidden block of a round.
#[must_use]
pub fn round_block(round: &Round) -> String {
    let whole = round_with(round, usize::MAX);
    if whole.len() <= MAX_BLOCK {
        whole
    } else {
        round_with(round, SHORT_PROOF)
    }
}

/// What the member's chat shows for a round, in `group` or outside one.
#[must_use]
pub fn round_text(group: Option<&str>, work: &Work) -> String {
    let goal = flat(&work.goal);
    let text = if work.last_look == LastLook::Due {
        format!("Last look: {goal}")
    } else {
        format!("Round {} of {}: {goal}", work.rounds, work.rounds_max)
    };
    match group {
        Some(group) => message_text(group, &text),
        None => escape_troupe_tags(&text),
    }
}

/// The hidden block that goes with a person's message while a job goes on.
#[must_use]
pub fn job_block(work: &Work) -> String {
    let (done, of) = work_progress(&work.parts, work.total);
    format!(
        "<{WORK}>\nYou are in the middle of a job: \"{}\", {done} of {of} done. Answer the user's \
         message first. The job goes on by itself after your reply, so do not start it now. If \
         the user changes the job, or wants it to stop, call crew_until_done and say so.\n</{WORK}>",
        one_line(&work.goal)
    )
}

fn round_with(round: &Round, max_proof: usize) -> String {
    let work = &round.work;
    let (done, of) = work_progress(&work.parts, work.total);
    let is_last_look = work.last_look == LastLook::Due;
    let mut lines = vec![
        BY_ITSELF.to_string(),
        format!("Job: {}", one_line(&work.goal)),
        format!(
            "Round {} of {}. Done {done} of {of}.",
            work.rounds, work.rounds_max
        ),
    ];
    lines.extend(work.parts.iter().map(|part| line(part, max_proof)));
    // The last look is for what is done, and does nothing new.
    if !is_last_look {
        lines.push(DO_THE_OPEN_PARTS.to_string());
    }
    let broke_off = !round.was_cut_off && !work.in_circles && work.counts.failed > 0;
    let told = [
        (user_wrote(work), USER_WROTE),
        (round.was_cut_off, CUT_OFF),
        (work.in_circles, IN_CIRCLES),
        (broke_off, BROKE_OFF),
        (work.was_silent, NO_REPORT),
        (is_last_look, LAST_LOOK),
        (!is_last_look && work.rounds >= work.rounds_max, LAST_ROUND),
    ];
    let told = told.into_iter().filter(|(is_true, _)| *is_true);
    lines.extend(told.map(|(_, text)| text.to_string()));
    lines.push(BEFORE_YOU_FINISH.to_string());
    format!("<{WORK}>\n{}\n</{WORK}>", lines.join("\n"))
}

/// Whether the last turn that the job heard of was no round, but the answer to a
/// message.
fn user_wrote(work: &Work) -> bool {
    work.ended_turn
        .as_ref()
        .is_some_and(|ended| *ended != work.turn_id && !work.round_turns.contains(ended))
}

fn line(part: &CrewWorkPart, max_proof: usize) -> String {
    let text = one_line(&part.text);
    let missing = part.found == Some(CrewWorkFound::Missing);
    let found = match part.found {
        Some(CrewWorkFound::Seen) => "seen",
        Some(CrewWorkFound::Missing) => "not there",
        _ => "not checked",
    };
    let mark = if part.done { "done" } else { "open" };
    match &part.proof {
        Some(proof) if part.done || missing => {
            let proof = one_line(proof);
            let short = cut(&proof, max_proof);
            let more = if short.len() < proof.len() { "…" } else { "" };
            format!("[{mark}] {text}, proof: {short}{more} ({found})")
        }
        _ => format!("[{mark}] {text}"),
    }
}

#[cfg(test)]
#[path = "works_tests.rs"]
mod tests;
