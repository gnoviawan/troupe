//! Why a queued turn waits, as three columns of its row. `waits_for` holds one
//! word, for the host: an older host cannot read a row with another. Where the
//! member works and how many are at work are in columns of their own.

use rusqlite::Row;

use super::{parse, word, Result, RoomStore, Turn};
use crate::automation::model::wire_name;
use crate::crew::place::Place;
use crate::crew::rooms::model::{Wait, Waiting, WaitsFor};

const HOST: &str = "host";

/// The column `waits_for`.
pub(super) fn host(wait: &Wait) -> Option<&'static str> {
    matches!(wait.waits_for, Some(WaitsFor::Host)).then_some(HOST)
}

/// The column `waits_in_json`: `null` in JSON is a place that is not named.
pub(super) fn place(wait: &Wait) -> Option<String> {
    match &wait.waits_for {
        Some(WaitsFor::Place(place)) => serde_json::to_string(place).ok(),
        Some(WaitsFor::Host) | None => None,
    }
}

/// Why the turn of `row` waits; `None` when it does not.
pub(super) fn read(row: &Row<'_>) -> Result<Option<Wait>> {
    let waiting: Option<Waiting> = word(row, "waiting")?;
    let Some(waiting) = waiting else {
        return Ok(None);
    };
    if waiting != Waiting::Busy {
        return Ok(Some(waiting.into()));
    }
    let waits_for: Option<String> = row.get("waits_for")?;
    if waits_for.as_deref() == Some(HOST) {
        let working: Option<usize> = row.get("working")?;
        return Ok(Some(Wait::for_the_host(working.unwrap_or_default())));
    }
    // A place that only a newer host knows hides no row.
    let place: Option<Option<Place>> = parse(row, "waits_in_json").unwrap_or(Some(None));
    Ok(Some(place.map_or(waiting.into(), Wait::for_place)))
}

impl RoomStore {
    /// Says why the queued turn `id` waits. `None` when it says so already, or
    /// is not queued any more.
    pub fn set_waiting(&self, id: &str, wait: impl Into<Wait>) -> Result<Option<Turn>> {
        let wait = wait.into();
        self.change(
            id,
            "waiting = ?3, waits_for = ?4, waits_in_json = ?5, working = ?6",
            "state = 'queued' AND (waiting IS NOT ?3 OR waits_for IS NOT ?4
                 OR waits_in_json IS NOT ?5 OR working IS NOT ?6)",
            &[
                &wire_name(&wait.waiting),
                &host(&wait),
                &place(&wait),
                &wait.working,
            ],
        )
    }
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod waits_tests;
