//! Why a queued turn waits, as three columns of its row. `waits_for` holds one
//! word, for the host: an older host cannot read a row with another. Where the
//! member works and how many are at work are in columns of their own. That the
//! change to its apps waits there is a field beside the place, which an older
//! host skips.

use rusqlite::Row;
use serde_json::Value;

use super::{word, Result, RoomStore, Turn};
use crate::automation::model::wire_name;
use crate::crew::place::Place;
use crate::crew::rooms::model::{Wait, Waiting, WaitsFor};

const HOST: &str = "host";
const APPS_WAIT: &str = "appsWait";

/// The column `waits_for`.
pub(super) fn host(wait: &Wait) -> Option<&'static str> {
    matches!(wait.waits_for, Some(WaitsFor::Host)).then_some(HOST)
}

/// The column `waits_in_json`: `null` in JSON is a place that is not named.
pub(super) fn place(wait: &Wait) -> Option<String> {
    match &wait.waits_for {
        Some(WaitsFor::Place(place)) => {
            let mut place = serde_json::to_value(place).ok()?;
            if let Some(fields) = place.as_object_mut().filter(|_| wait.apps_wait) {
                fields.insert(APPS_WAIT.to_string(), Value::Bool(true));
            }
            Some(place.to_string())
        }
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
    let place: Option<Value> = match row.get::<_, Option<String>>("waits_in_json")? {
        Some(json) => Some(serde_json::from_str(&json).unwrap_or_default()),
        None => None,
    };
    Ok(Some(place.map_or(waiting.into(), |place| {
        let apps_wait = place[APPS_WAIT] == true;
        match serde_json::from_value::<Option<Place>>(place) {
            Ok(Some(place)) if apps_wait => Wait::for_apps(place),
            place => Wait::for_place(place.unwrap_or_default()),
        }
    })))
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
