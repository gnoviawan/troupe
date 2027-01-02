//! What a group's turns read as, in plain words. A value this app does not know has words too.

use std::ops::Range;

pub use troupe_crew_words::work_words::duration;
use troupe_protocol::ws::CrewPlace;

use crate::crew_circles::Circles;
use crate::crew_hearing::Hears;
use crate::crew_rooms::{Cause, Turn, TurnState, Waiting, WaitsFor};

/// The word at the end of a plan card's row. `needs` says the turn waits for the user. Once a turn is
/// done the host says that only of the member's chat, which can be about something newer.
#[must_use]
pub fn state_word(turn: &Turn, needs: bool) -> &'static str {
    match turn.state {
        TurnState::Done if needs => "Chat needs you",
        _ if needs => "Needs you",
        TurnState::Queued => "Waiting",
        TurnState::Running => "Working",
        TurnState::Done => "Done",
        TurnState::Failed => "Didn't work",
        TurnState::Stopped => "Stopped",
        TurnState::Refused => "Not asked",
        TurnState::Other => "No news yet",
    }
}

/// The word for a hand-off whose own turn is done while `turn`, below it, still waits or works.
#[must_use]
pub fn below_words(asked: &Turn, turn: &Turn, needs: bool) -> String {
    let name = &turn.member_name;
    match turn.state {
        // The one who was asked reads what the others answered.
        _ if turn.member_id == asked.member_id => state_word(turn, needs).to_owned(),
        _ if needs => format!("{name} needs you"),
        TurnState::Running => format!("{name} is working"),
        _ => format!("Waiting for {name}"),
    }
}

/// Where the member of a queued turn is busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusyIn {
    /// Another group, by its id.
    Group(String),
    /// The member's own chat with the user.
    Own,
    /// A chat that is in no list.
    Other,
}

/// Why a queued turn has not started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingWords {
    pub words: String,
    /// Where the member is busy, and where `words` name that.
    pub way: Option<(BusyIn, Range<usize>)>,
}

impl From<String> for WaitingWords {
    fn from(words: String) -> Self {
        Self { words, way: None }
    }
}

/// What this client knows about the member of a queued turn.
#[derive(Clone, Copy, Debug, Default)]
pub struct Waiter {
    /// The member is paused, not only the crew.
    pub paused: bool,
    /// A chat of theirs, where the turn says they are busy, waits for the user's answer.
    pub needs_you: bool,
}

/// Why a queued turn has not started. `group` is the name of the group with an id, None for one that
/// is gone.
#[must_use]
pub fn waiting_words<'a>(turn: &Turn, group: impl Fn(&str) -> Option<&'a str>, member: Waiter) -> WaitingWords {
    let name = &turn.member_name;
    match (&turn.waiting, &turn.waits_for) {
        (Some(Waiting::Paused), _) if member.paused => format!("Waiting, {name} is paused.").into(),
        (Some(Waiting::Paused), _) => "Waiting, the crew is paused.".to_owned().into(),
        (_, Some(WaitsFor::Host)) => full_words(turn.working).into(),
        // An answer the user owes there comes first: only the user can end that wait.
        (_, Some(WaitsFor::Place(place))) if turn.apps_wait && !member.needs_you => {
            let is_here = matches!(place, Some(CrewPlace::Group { id }) if turn.group_id.as_ref() == Some(id));
            let what = if is_here { "something here" } else { "something" };
            format!("{name} still runs {what}, so the change to {name}'s apps waits.").into()
        }
        (_, Some(WaitsFor::Place(place))) => busy_words(turn, place.as_ref(), group, member.needs_you),
        // An older host does not say where. A newer one says nothing more when the member's chat for
        // this very place can't take a turn yet.
        (Some(Waiting::Busy), None) => format!("{name} is on another job. Starts after that.").into(),
        (Some(Waiting::Other) | None, None) => format!("{name} is next.").into(),
    }
}

/// Why a queued turn has not started, in a few words after its member's name: "busy in Launch".
/// [`waiting_words`] has the whole sentence.
#[must_use]
pub fn waiting_short<'a>(turn: &Turn, group: impl Fn(&str) -> Option<&'a str>, member: Waiter) -> String {
    let needs_you = member.needs_you;
    let in_place = |place: &str| if needs_you { format!("needs your answer in {place} first") } else { format!("busy in {place}") };
    let is_here = |place: &CrewPlace| matches!(place, CrewPlace::Group { id } if turn.group_id.as_ref() == Some(id));
    match (&turn.waiting, &turn.waits_for) {
        (Some(Waiting::Paused), _) if member.paused => "paused".to_owned(),
        (Some(Waiting::Paused), _) => "waits, the crew is paused".to_owned(),
        (_, Some(WaitsFor::Host)) => "waits for another job to end".to_owned(),
        (_, Some(WaitsFor::Place(_))) if turn.apps_wait && !needs_you => "waits for something that still runs".to_owned(),
        (_, Some(WaitsFor::Place(Some(place)))) if is_here(place) => {
            if needs_you { "needs your answer here first" } else { "still on something here" }.to_owned()
        }
        (_, Some(WaitsFor::Place(Some(place)))) => match place {
            CrewPlace::Group { id } => in_place(group(id).unwrap_or("another chat")),
            CrewPlace::Personal => in_place("the chat with you"),
            CrewPlace::Teammates if !needs_you => "busy for a teammate".to_owned(),
            CrewPlace::Initiative if !needs_you => "busy with an idea".to_owned(),
            CrewPlace::Teammates | CrewPlace::Initiative => in_place("another chat"),
        },
        (_, Some(WaitsFor::Place(None))) => in_place("another chat"),
        (Some(Waiting::Busy), None) => "on another job".to_owned(),
        (Some(Waiting::Other) | None, None) => "next".to_owned(),
    }
}

/// The computer runs `jobs` turns, and no more at once. None on an older host.
fn full_words(jobs: Option<u32>) -> String {
    match jobs {
        Some(1) => "Waiting, 1 job runs already. Starts when it is done.".to_owned(),
        Some(jobs) if jobs > 1 => format!("Waiting, {jobs} jobs run already. Starts when one is done."),
        _ => "Waiting. Starts when another job is done.".to_owned(),
    }
}

/// The member of `turn` is busy in `place`: None where the user is not told, and a group can be gone.
fn busy_words<'a>(turn: &Turn, place: Option<&CrewPlace>, group: impl Fn(&str) -> Option<&'a str>, needs_you: bool) -> WaitingWords {
    let name = &turn.member_name;
    // The sentence that ends in `place`, which leads to `way`.
    let there = |place: &str, does: &str, end: &str, way: BusyIn| {
        let before = format!("Waiting, {name} {does} in ");
        let at = before.len()..before.len() + place.len();
        WaitingWords { words: format!("{before}{place}{end}"), way: Some((way, at)) }
    };
    let (does, end) = if needs_you { ("needs your answer", " first.") } else { ("is working", ".") };
    match place {
        Some(CrewPlace::Group { id }) if turn.group_id.as_ref() == Some(id) => {
            if needs_you {
                return format!("Waiting, {name} needs your answer here first.").into();
            }
            format!("Waiting, {name} is still on something here.").into()
        }
        Some(CrewPlace::Group { id }) => {
            let Some(group) = group(id) else { return there("another chat", does, end, BusyIn::Other) };
            there(group, does, end, BusyIn::Group(id.clone()))
        }
        Some(CrewPlace::Personal) => there("the chat with you", does, end, BusyIn::Own),
        Some(CrewPlace::Teammates) if !needs_you => format!("Waiting, {name} is working for a teammate.").into(),
        Some(CrewPlace::Initiative) if !needs_you => format!("Waiting, {name} is working on an idea.").into(),
        Some(CrewPlace::Teammates | CrewPlace::Initiative) => there("another chat", does, end, BusyIn::Other),
        None => format!("Waiting, {name} {does} in another chat{end}").into(),
    }
}

/// "Raka needs you", at the turn that waits, with [`state_word`]'s care for one that is done.
#[must_use]
pub fn needs_words(turn: &Turn) -> String {
    let name = &turn.member_name;
    if turn.state == TurnState::Done { format!("{name}'s chat needs you") } else { format!("{name} needs you") }
}

/// What a turn says that goes on in a new chat, because the member's earlier one opens no more.
/// The host keeps this reason only on a turn that did not fail.
#[must_use]
pub fn new_chat_words(turn: &Turn) -> Option<String> {
    let name = &turn.member_name;
    (turn.reason.as_deref() == Some("new_chat"))
        .then(|| format!("{name}'s earlier chat didn't open any more, so {name} goes on in a new one."))
}

/// What a turn says that began the member's chat for a new topic, when that ended a command of theirs.
#[must_use]
pub fn stopped_words(turn: &Turn) -> Option<String> {
    turn.commands_stopped.then(|| background_stopped(&turn.member_name))
}

/// The same in a teammate's own chat, where the chat that ended has the command.
#[must_use]
pub fn background_stopped(name: &str) -> String {
    format!("What {name} still had running in the background was stopped.")
}

/// Whose "Ask me first" is on where a turn ran. Each alone makes the turn ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskedBy<'a> {
    /// The member's own.
    pub member: bool,
    /// The name of the turn's group, when it is the group's.
    pub group: Option<&'a str>,
}

/// Why a turn did not finish, in one sentence or two. `asked_by` is None when a setting is not known.
#[must_use]
pub fn failure_words(turn: &Turn, asked_by: Option<AskedBy<'_>>) -> String {
    let name = &turn.member_name;
    if let Some(circles) = Circles::named(turn.reason.as_deref(), turn.times) {
        return circles.stopped(name);
    }
    match turn.reason.as_deref() {
        Some("member_gone") => format!("{name} isn't on the crew any more."),
        Some("not_in_group") => format!("{name} isn't in this group any more."),
        Some("group_deleted") => "This group was deleted.".to_owned(),
        Some("waited_too_long") => format!("{name} was busy for a whole day, so this never started."),
        Some("no_free_place") => "Other jobs ran for a whole day, so this never started.".to_owned(),
        Some("still_working") if turn.group_id.is_some() => {
            format!("{name} is still working after 2 hours. The answer comes as a new message.")
        }
        Some("still_working") => {
            format!("{name} is still working after 2 hours. The answer stays in {name}'s chat.")
        }
        Some("host_stopped") => {
            let done = if turn.group_id.is_some() { "work" } else { "chat" };
            format!("Troupe stopped while {name} was working. Check {name}'s {done} before you try again.")
        }
        Some("agent_not_installed") => format!("The AI {name} thinks with isn't installed on your computer."),
        Some("agent_did_not_start") => format!("The AI {name} thinks with didn't start."),
        Some("chat_did_not_open" | "chat_unavailable") => format!("{name}'s chat didn't open."),
        Some("chat_refused_the_turn") => format!("{name}'s chat didn't take this."),
        Some("account_move_failed") => format!("{name}'s work couldn't go on after an account change."),
        Some("cannot_ask_first") => {
            // The reason does not say who has them ask, and nothing else on screen does. With both
            // settings on, changing one of them only gets the turn refused again. With both off,
            // a sub-agent that still works for a group shares the mode of the member's chat.
            let next = asked_by.map(|by| {
                let who: Vec<&str> = by.member.then_some(name.as_str()).into_iter().chain(by.group).collect();
                if who.is_empty() {
                    return format!(" {name} may still have work running for a group that asks. Try again when it is done.");
                }
                format!(" Give {name} another AI, or let {} act without asking.", name_list(&who))
            });
            format!("Nothing was sent: {name}'s AI couldn't be set to ask you first.{}", next.unwrap_or_default())
        }
        Some("crew_unavailable") => "Your crew couldn't be read on your computer.".to_owned(),
        // "turn_failed", none, and what a newer host may add.
        _ => format!("Something went wrong while {name} was working."),
    }
}

/// "Tried to ask Leo · Leo isn't in this group".
#[must_use]
pub fn refused_words(turn: &Turn) -> String {
    let name = &turn.member_name;
    let asker = turn.from_member_name.as_deref();
    let why = match turn.reason.as_deref() {
        Some("not_in_group") => format!("{name} isn't in this group"),
        Some("not_teammate") => match asker {
            Some(asker) => format!("{name} isn't {asker}'s teammate"),
            None => format!("{name} isn't a teammate"),
        },
        Some("hop_cap" | "request_cap") => "they had asked each other often enough".to_owned(),
        Some("turn_cap") => "that was one too many at once".to_owned(),
        _ => "it wasn't possible".to_owned(),
    };
    format!("Tried to ask {name} · {why}")
}

/// "Raka asked Bima".
#[must_use]
pub fn asked_words(turn: &Turn) -> String {
    let asker = turn.from_member_name.as_deref().unwrap_or("Someone");
    format!("{asker} asked {}", turn.member_name)
}

/// What follows the time in a message's header: for whom it was written, or that this member
/// leads. Detailed also names the other causes. A round of a job has no such cause: nobody was
/// asked, and the job itself says which round it is.
#[must_use]
pub fn cause_words(turn: &Turn, leads: bool, detailed: bool) -> Option<String> {
    if turn.work_id.is_some() {
        return None;
    }
    match turn.cause {
        Cause::Cap if leads => Some("leads".to_owned()),
        Cause::Cap => detailed.then(|| "after they stopped".to_owned()),
        Cause::Message => None,
        Cause::Replies => detailed.then(|| "after the replies".to_owned()),
        Cause::Continue => detailed.then(|| "with more tries".to_owned()),
        Cause::Handoff | Cause::Other => {
            let asker = turn.from_member_id.as_ref().filter(|id| **id != turn.member_id).and(turn.from_member_name.as_ref());
            asker.map(|name| format!("for {name}"))
        }
    }
}

/// "Bima", "Bima and Raka", "Bima, Raka and Mia".
#[must_use]
pub fn name_list(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What a hand-off is about, on one line: its title, else the start of what was asked.
#[must_use]
pub fn title(turn: &Turn) -> String {
    let title = turn.title.as_deref().map(str::trim).filter(|title| !title.is_empty());
    let ask = || turn.ask.as_deref().and_then(|ask| ask.lines().map(str::trim).find(|line| !line.is_empty()));
    title.or_else(ask).map_or_else(|| asked_words(turn), str::to_owned)
}

/// How long something goes on, once that is worth a word: nothing in the first 20 seconds, then in
/// steps of ten, then in minutes. A day or more is a clock that is wrong.
#[must_use]
pub fn so_far(ms: i64) -> Option<String> {
    const DAY: i64 = 24 * 3_600_000;
    match ms {
        20_000..60_000 => Some(duration(ms / 10_000 * 10_000)),
        60_000..DAY => Some(duration(ms)),
        _ => None,
    }
}

/// Why a group's talk ended by itself: "They asked each other 3 times and stopped."
#[must_use]
pub fn limit_words(hops: u8) -> String {
    match hops {
        0 => "They asked each other too often and stopped.".to_owned(),
        1 => "They asked each other once and stopped.".to_owned(),
        n => format!("They asked each other {n} times and stopped."),
    }
}

/// The button under a turn that hit the limit.
#[must_use]
pub fn more_words(hops: u8) -> String {
    match hops {
        1 => "Let them try 1 more time".to_owned(),
        n => format!("Let them try {n} more times"),
    }
}

/// What an empty conversation says.
#[must_use]
pub fn empty(hears: Hears<'_>) -> String {
    match hears {
        Hears::Everyone => "Say what you need. Whoever it fits answers.".to_owned(),
        Hears::Lead(lead) => format!("Say what you need. {lead} picks who does it."),
        Hears::Nobody => "Say what you need and @mention who should do it.".to_owned(),
    }
}

#[cfg(test)]
#[path = "crew_room_words_tests.rs"]
mod tests;
