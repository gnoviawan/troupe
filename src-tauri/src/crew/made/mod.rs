//! What a member made with an answer: the files that stand under it, one press
//! away. [`made`] looks once when a turn has ended. It blocks, so call it off the
//! async threads, and it can hang with a folder on the network.
//!
//! [`look`] finds the files that are new or changed since the turn began,
//! [`names`] those the answer speaks of, and [`rule`] decides which of them get
//! a row. [`kind`] says what a file is, for whoever opens it.

#![allow(dead_code)] // Nothing calls it before the records of what was made are there.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod kind;
mod look;
mod names;
mod rule;

pub use kind::{told, Kind, Told, HEAD_BYTES};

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
    /// The member worked in no other chat during the turn.
    pub is_alone: bool,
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
    pub size: u64,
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

impl Row {
    fn holds(&self, one: &Stamped) -> bool {
        match self {
            Self::File(file) => file == one,
            Self::Folder { files, .. } => files.contains(one),
        }
    }
}

/// What stands under an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// At most three.
    pub rows: Vec<Row>,
    /// Those behind "8 more".
    pub more: Vec<Row>,
}

/// Looks at what was made in `turn`.
#[must_use]
pub fn made(turn: &Turn) -> Made {
    let mut walk = look::walk(turn, &look::LIMITS);
    let tools = turn.tools.iter().filter_map(|tool| tool.to_str());
    let tools: HashSet<PathBuf> = tools.filter_map(|tool| look::full(turn, tool)).collect();
    let named = names::named(turn, &tools, &mut walk.files);
    rule::rows(&walk, &named, &tools, turn.is_alone)
}

#[cfg(test)]
#[path = "made_tests.rs"]
mod tests;
