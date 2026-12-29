//! What a notification says of a teammate. The host's push and the app's own notice both take their
//! words from here: a device shows one of the two for one event, and it may be either.
//!
//! The title of a notification names the teammate, and the group when there is one, so the shown words
//! need no name. The hidden ones are for a device that hides the contents. They name the teammate and
//! nothing else: no group, no job, no file and no address.

use std::fmt;
use std::iter::once;

use serde_json::{Map, Value, json};
use troupe_protocol::ws::{CrewWork, CrewWorkPhase as Phase, CrewWorkState as Is, CrewWorkWhy as Why};

use crate::first_words::{MOST, first_words, one_line, opening};
use crate::request_words::{Words, is_whole};
use crate::requests::ApprovalRequest;
use crate::secrets::contains_secret;
use crate::work_words::{About, capital, line, wants};

/// The most letters of the name of a job or a routine, so that there is room for the rest.
const GOAL: usize = 60;
/// The most letters of a request. It has more room than an answer, because a yes from a notification
/// is only offered for what stands there in full.
const REQUEST: usize = 200;
/// The most letters of what the AI calls a request, like a command. A push of any chat has no more of it
/// (`sanitize_title` in the host's `web/push/payload.rs`), so the app's notice has not either.
const TITLE: usize = 120;

/// The words of one notification.
#[derive(Clone, PartialEq, Eq)]
pub struct Says {
    pub shown: String,
    pub hidden: String,
    /// Whether the shown words name all of what is asked, with nothing cut, masked or left out. Only of
    /// a request, and never when somebody has to look at it first.
    pub is_all: bool,
}

/// Without its words: they are the person's, and a log is no place for them.
impl fmt::Debug for Says {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Says").field("is_all", &self.is_all).finish_non_exhaustive()
    }
}

impl Says {
    #[must_use]
    pub fn new(shown: impl Into<String>, hidden: impl Into<String>) -> Self {
        Self { shown: shown.into(), hidden: hidden.into(), is_all: false }
    }

    /// The same, unless `shown` may hold a password: then it says no more than the hidden words.
    fn careful(shown: String, hidden: String) -> Self {
        let shown = if contains_secret(&shown) { hidden.clone() } else { shown };
        Self::new(shown, hidden)
    }

    /// The hidden words on every device: what these tell of is not for everywhere.
    #[must_use]
    pub fn kept(self) -> Self {
        Self::new(self.hidden.clone(), self.hidden)
    }

    /// The words for a device that hides the contents (`hides`), or for one that shows them.
    #[must_use]
    pub fn on(&self, hides: bool) -> &str {
        if hides { &self.hidden } else { &self.shown }
    }
}

/// An answer that says `said`. None for one without any words: then it is told by the files it made, or
/// with [`silent`].
#[must_use]
pub fn answer(name: &str, said: &str) -> Option<Says> {
    // The host keeps no more of it, so nobody looks for a password further down.
    let said = opening(said.trim());
    if said.is_empty() {
        return None;
    }
    let answered = format!("{name} answered.");
    let words = first_words(said);
    // Without the signs that nobody sees something can be a password that was none before.
    let has_secret = contains_secret(said) || words.as_deref().is_some_and(contains_secret);
    let shown = if has_secret {
        format!("There is something like a password in {name}'s answer. Read it in Troupe.")
    } else {
        // It is only code, a table or a picture.
        words.unwrap_or_else(|| answered.clone())
    };
    Some(Says::new(shown, answered))
}

/// An answer without words that made `files` files, of which each of `rows` is called so in a sentence:
/// "Mia made invoice-0412.pdf". With `is_edited` all of them were there before. None without a row.
#[must_use]
pub fn made(name: &str, rows: &[String], files: usize, is_edited: bool) -> Option<Says> {
    let (last, first) = rows.split_last()?;
    let what = if first.is_empty() { last.clone() } else { format!("{} and {last}", first.join(", ")) };
    let count = if files <= 1 { "a file".to_owned() } else { format!("{files} files") };
    let does = if is_edited { "changed" } else { "made" };
    Some(Says::new(format!("{name} {does} {what}"), format!("{name} {does} {count}.")))
}

/// What a row for `count` files is called in [`made`]: those of a `folder`, or else those that the
/// other rows do not name.
#[must_use]
pub fn many(count: u32, folder: Option<&str>) -> String {
    let files = if count == 1 { "file" } else { "files" };
    match folder {
        Some(folder) => format!("{count} {files} in {folder}"),
        None => format!("{count} more {files}"),
    }
}

/// A turn that ended well and left no words and no files.
#[must_use]
pub fn silent(name: &str) -> Says {
    Says::new("Is done, but wrote no answer.", is_done(name))
}

/// A turn that ended well, and nobody knows any more what it said.
#[must_use]
pub fn unknown(name: &str) -> Says {
    Says::new(is_done(name), is_done(name))
}

fn is_done(name: &str) -> String {
    format!("{name} is done.")
}

/// A turn that ended with an error.
#[must_use]
pub fn failed(name: &str) -> Says {
    Says::new(format!("Something went wrong while {name} was working."), no_answer(name))
}

/// So many times in a row a teammate may do the same step and get the same answer. Then the host stops
/// the turn.
pub const SAME_STEPS: usize = 5;

/// A turn that the host stopped at [`SAME_STEPS`].
#[must_use]
pub fn in_circles(name: &str) -> Says {
    Says::new(format!("{name} stopped. The same step gave the same answer {SAME_STEPS} times."), no_answer(name))
}

/// A turn that the limit of the AI ended.
#[must_use]
pub fn at_limit(name: &str) -> Says {
    Says::new("The AI's limit is reached.", no_answer(name))
}

/// What `says` tells of the turn in which the group's routine called `routine` ran. A device that hides
/// the contents hears nothing of the routine.
#[must_use]
pub fn routine(routine: &str, says: Says) -> Says {
    let shown = format!("{}: {}", one_line(routine, GOAL), says.shown);
    Says::careful(one_line(&shown, MOST), says.hidden)
}

fn no_answer(name: &str) -> String {
    format!("{name} couldn't answer.")
}

fn needs_you(name: &str) -> String {
    format!("{name} needs you.")
}

/// The job `work` as it stands now: done, over without that, in need of the person, or at work again.
#[must_use]
pub fn job(name: &str, work: &CrewWork) -> Says {
    let goal = one_line(&work.goal, GOAL);
    let (shown, hidden) = match (work.state, work.why) {
        (Is::Ended, Some(Why::Done)) => (format!("Finished “{goal}”"), format!("{name} finished a job.")),
        (Is::Ended, _) => (format!("“{goal}” didn't finish"), format!("{name} couldn't finish a job.")),
        (Is::Working | Is::Waiting, _) if work.phase != Some(Phase::NeedsYou) => (format!("Is working on “{goal}”"), format!("{name} works on a job.")),
        _ => {
            let wants = capital(wants(work));
            let shown = needs(name, work).map_or_else(|| format!("{wants} “{goal}”"), |needs| format!("{wants} “{goal}”: {needs}"));
            (shown, needs_you(name))
        }
    };
    Says::careful(one_line(&shown, MOST), hidden)
}

/// Why a job needs the person, in the words of its card. A question is there as it was asked, and None
/// stands for one whose words are not known.
fn needs(name: &str, work: &CrewWork) -> Option<String> {
    let said = work.said.as_deref().map(str::trim).filter(|said| !said.is_empty());
    match (work.state, work.why) {
        (Is::Halted, Some(Why::Asks)) => said.map(str::to_owned),
        (Is::Halted, _) => Some(line(work, &About { name, ai: None, paused: false, now: 0, next: None })),
        _ => None,
    }
}

/// A question that `name` asks. One without `asked` is answered in Troupe, whatever it is.
#[must_use]
pub fn question(name: &str, asked: Option<&str>) -> Says {
    let shown = asked.and_then(first_words).unwrap_or_else(|| "Has a question.".to_owned());
    Says::careful(shown, needs_you(name))
}

/// The waiting request `request`. `title` is what the AI calls it, when it is at hand: the list of the
/// requests keeps only the first words of a command.
#[must_use]
pub fn request(name: &str, request: &ApprovalRequest, title: Option<&str>) -> Says {
    if let Some(shown) = look_first(name, request) {
        return Says::new(shown, needs_you(name));
    }
    let call: Option<Map<String, Value>> = title.map(short).map(|title| Map::from_iter([("title".to_owned(), json!(title))]));
    let words = request.words(name, call.as_ref());
    let (all, is_all) = match &words.command {
        Some(command) => (format!("{}: {command}", words.title), is_whole(command)),
        None => (words.title.clone(), !request.is_command() && names_it(request, &words)),
    };
    let shown = one_line(&all, REQUEST);
    // What a send would say, who gets it and which tool it is have no room here. Nothing was cut, and no
    // break of a line and no sign that nobody sees was taken out.
    let has_no_more = words.tell_all() && words.text.is_none() && words.facts.is_empty() && words.uses.is_none();
    let is_all = is_all && has_no_more && shown == all;
    let says = Says::careful(shown, needs_you(name));
    let is_all = is_all && says.shown != says.hidden;
    Says { is_all, ..says }
}

/// `title` as it is, or its first letters in one line when it has more than [`TITLE`].
fn short(title: &str) -> String {
    let line = one_line(title, usize::MAX);
    if line.chars().count() <= TITLE {
        return title.to_owned();
    }
    line.chars().take(TITLE - 1).chain(once('…')).collect()
}

/// Whether the sentence of a request has the whole title in it, or the name of the tool where the title
/// is no more than that.
fn names_it(request: &ApprovalRequest, words: &Words) -> bool {
    let title = request.title.trim();
    let is_title = !title.is_empty() && is_whole(title) && words.title.to_lowercase().ends_with(&title.to_lowercase());
    is_title || request.uses().is_some_and(|uses| words.title.ends_with(&uses))
}

/// "Mia wants to send something. Check who gets it.", for a request that needs a screen. The host says
/// the same (`says::look_first` in its `crew/check`). It names no address and no amount.
fn look_first(name: &str, request: &ApprovalRequest) -> Option<String> {
    let file = || {
        let first = request.framed().next().map(|file| if file.noun() == "picture" { "Check the picture" } else { "Check the file" });
        first.or_else(|| (request.more_files > 0).then_some("Check the files"))
    };
    let check = request.check_short().or_else(file)?;
    let does = match request.always_asks_id.as_ref().and_then(Option::as_deref) {
        Some("payments") => "pay",
        Some("public_posting") => "post",
        _ => "send",
    };
    Some(format!("{name} wants to {does} something. {check}."))
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
