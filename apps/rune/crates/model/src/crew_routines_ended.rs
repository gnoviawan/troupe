//! The run of a routine that ended last in each group, as the `groups` scope names it. The app tells of
//! those that end while it looks. Which ones are new goes by their ids: a clock can be set back.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::crew_rooms::soft;

/// How a run ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum How {
    Done,
    Failed,
    /// The person stopped it, or it ended in a way that a newer host may name.
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ended {
    pub run_id: String,
    /// The routine's name when it ran.
    pub name: String,
    #[serde(default)]
    pub how: How,
    /// Why it failed, as its last turn says it.
    #[serde(default, deserialize_with = "soft")]
    pub reason: Option<String>,
    /// How often the same step gave the same answer, when that is why.
    #[serde(default, deserialize_with = "soft")]
    pub times: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    group_id: String,
    #[serde(default)]
    routine_ended: Option<Value>,
}

/// What one frame says of every group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastRuns {
    runs: BTreeMap<String, Ended>,
    /// The groups whose runs it names, also those that had none yet.
    open: BTreeSet<String>,
    /// Every run that this frame or one before it names.
    known: BTreeSet<String>,
}

impl LastRuns {
    /// The frame `value`, which came after `before`. The host names no run of a group that keeps to
    /// itself, and `keeps` says which those are.
    #[must_use]
    pub fn after(before: Option<&Self>, value: &Value, keeps: impl Fn(&str) -> bool) -> Self {
        let mut out = Self { known: before.map(|before| before.known.clone()).unwrap_or_default(), ..Self::default() };
        let rows = value.get("groups").and_then(Value::as_array);
        for row in rows.into_iter().flatten().filter_map(|row| Row::deserialize(row).ok()) {
            let run = row.routine_ended.and_then(|run| Ended::deserialize(run).ok());
            if run.is_some() || !keeps(&row.group_id) {
                out.open.insert(row.group_id.clone());
            }
            if let Some(run) = run {
                out.known.insert(run.run_id.clone());
                out.runs.insert(row.group_id, run);
            }
        }
        out
    }

    /// The group and the run of each that ended since `before`. A group that has just stopped keeping to
    /// itself names an old one, which is no news.
    pub fn since<'a>(&'a self, before: &'a Self) -> impl Iterator<Item = (&'a str, &'a Ended)> {
        let is_new = move |(group, run): &(&String, &Ended)| before.open.contains(*group) && !before.known.contains(&run.run_id);
        self.runs.iter().filter(is_new).map(|(group, run)| (group.as_str(), run))
    }
}

#[cfg(test)]
#[path = "crew_routines_ended_tests.rs"]
mod tests;
