//! What a pause of the crew has skipped so far, from the runs the host lists. The host does not say
//! when the pause began, but a routine that its clock or an app started ran before it.

use crate::crew_routines::{RUNS_LISTED, RoutineRun, RunStatus, Trigger, Whose};

/// The host's reason on a run that a pause skipped.
const PAUSED: &str = "paused";

/// One routine and the times it would have run, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped<'a> {
    pub routine: &'a str,
    pub whose: &'a Whose,
    pub at: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skips<'a> {
    /// The routine that was skipped last comes first.
    pub rows: Vec<Skipped<'a>>,
    /// The host listed all of them, so they can be counted.
    pub whole: bool,
}

/// What was skipped since the last run that started by itself.
#[must_use]
pub fn skipped_by_the_pause(runs: &[RoutineRun]) -> Skips<'_> {
    let ran = |run: &&RoutineRun| run.status != RunStatus::Skipped && !matches!(run.trigger, Trigger::Manual | Trigger::Unknown);
    let before = runs.iter().filter(ran).map(|run| run.started_at).max();
    let skipped = |run: &&RoutineRun| {
        run.status == RunStatus::Skipped && run.stop_reason.as_deref() == Some(PAUSED) && before.is_none_or(|before| run.scheduled_for > before)
    };
    let mut slots: Vec<&RoutineRun> = runs.iter().filter(skipped).collect();
    slots.sort_by_key(|run| std::cmp::Reverse(run.scheduled_for));
    let mut rows: Vec<Skipped<'_>> = Vec::new();
    for run in slots {
        match rows.iter_mut().find(|row| row.routine == run.routine_id) {
            Some(row) => row.at.push(run.scheduled_for),
            None => rows.push(Skipped { routine: &run.routine_id, whose: &run.whose, at: vec![run.scheduled_for] }),
        }
    }
    Skips { rows, whole: before.is_some() || runs.len() < RUNS_LISTED }
}

#[cfg(test)]
#[path = "crew_skipped_tests.rs"]
mod tests;
