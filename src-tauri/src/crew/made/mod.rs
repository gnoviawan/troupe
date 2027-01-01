//! What a member made with an answer: the files that stand under it, one press
//! away. [`made`] looks once when a turn has ended. It blocks, so call it off the
//! async threads, and it can hang with a folder on the network.
//!
//! [`look`] finds what is new or changed since the turn began, [`names`] what the
//! answer speaks of, and [`rule`] decides what gets a row. [`kind`] says what a
//! file is, for whoever opens it.
//!
//! [`turn_end`] calls it, for the work that [`at_work`] knows of. [`store`] keeps
//! the rows ([`record`], [`one`]) in `crew-made.json`, next to the crew record,
//! with what is left of those that went ([`kept`]), and tells the watchers of the
//! `made` scope. [`later`] looks at the files again,
//! and [`hand_out`] gives their bytes to a client. [`page`] tells which of them may
//! open in a browser, and [`for_phone`] what the person's phone gets of them.
//!
//! Files are looked at on threads of their own with a limit of time, and those of
//! one member by one of them at a time. A row stands for the bytes that the answer
//! left: a client asks for them by a mark, never by a path. No name, path or
//! content of a file goes into a log.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tokio::runtime::Handle;

use crate::crew::requests::in_time;

mod at_work;
mod for_phone;
mod hand_out;
mod kept;
mod kind;
mod later;
mod look;
mod names;
mod one;
mod page;
mod record;
mod rule;
mod store;
mod turn_end;

pub(crate) use for_phone::{goes_by_itself, ByMark, InPush, TurnsOf, Under};
pub(crate) use hand_out::{hand_out, Handed, Wanted};
use kind::{told, Kind, Told, HEAD_BYTES};
pub use store::{MadeFiles, MADE_SCOPE};
pub use turn_end::look_after_a_cut;
#[cfg(test)]
pub(crate) use turn_end::{answer_for_test, answers_for_test, looks_for_test, Looking};
pub(crate) use turn_end::{hears, Making};

/// A turn that has ended.
pub struct Turn<'a> {
    /// The member's home folder, as the disk names it and as the member may.
    pub home: &'a Path,
    pub home_is_also: &'a [PathBuf],
    /// When the turn began (epoch ms).
    pub since: u64,
    /// When the job began that the turn is a round of. What the answer names may
    /// be from an earlier round.
    pub job_since: Option<u64>,
    /// The time now (epoch ms).
    pub now: u64,
    /// Empty when nothing was said.
    pub answer: &'a str,
    /// What the job named as proofs in this turn.
    pub proofs: &'a [String],
    /// The files that the tools of this chat named.
    pub tools: &'a [PathBuf],
    /// The folders of the user that the member works in. Other programs write
    /// there too, so only a file that is named counts.
    pub folders: &'a [PathBuf],
    /// The member worked in no other chat during the turn.
    pub is_alone: bool,
    /// Somebody of the crew worked elsewhere when the turn began, or right before.
    pub follows_others: bool,
}

/// How a file came to be there since the turn or its job began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Its place on the disk is new. A program that saves a file by putting
    /// another one in its place makes a changed file look so too.
    New,
    Changed,
    /// New or changed: this disk does not tell.
    Written,
    /// Older than that, and moved, renamed or touched since.
    Placed,
}

/// A file with a time since the turn or its job began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamped {
    /// Its real path.
    pub path: PathBuf,
    /// The same below the home folder. `None` for a file elsewhere.
    pub below: Option<PathBuf>,
    pub how: How,
    /// The newest of its times (epoch ms).
    pub at: u64,
    /// Since the turn began, and not only since its job did.
    pub in_turn: bool,
    /// From right before the turn, when somebody else worked: a disk that knows
    /// its times only in steps can't say whose it is.
    pub is_doubtful: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    File(Stamped),
    Folder {
        /// Below the home folder.
        below: PathBuf,
        /// What the row is for, not all that is in the folder.
        files: Vec<Stamped>,
    },
}

/// What stands under an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// At most three.
    pub rows: Vec<Row>,
    /// Those behind "8 more".
    pub more: Vec<Row>,
    /// Every file that is new, changed or moved, whether it has a row or not.
    pub seen: Vec<Stamped>,
}

/// Looks at what was made in `turn`.
#[must_use]
pub fn made(turn: &Turn) -> Made {
    let mut walk = look::walk(turn);
    let tools = turn.tools.iter().filter_map(|tool| tool.to_str());
    let tools: HashSet<PathBuf> = tools.filter_map(|tool| look::full(turn, tool)).collect();
    let named = names::named(turn, &tools, &mut walk.files);
    let rows = rule::rows(&walk, &named, &tools, turn.is_alone);
    Made {
        seen: walk.files,
        ..rows
    }
}

/// Runs `work`, which reads or writes files, on a thread of its own. Nobody waits
/// for it.
fn aside(work: impl FnOnce() + Send + 'static) {
    match Handle::try_current() {
        Ok(runtime) => {
            runtime.spawn(in_time(turn_end::LOOK, move |_| work()));
        }
        Err(_) => work(),
    }
}

#[cfg(test)]
mod tests;
