//! Reads rows, and lists of rows less the ones this build cannot read. A newer
//! build may have stored a trigger, a node or a status this one does not know:
//! that row is left as it is, and it does not hide the others.

use std::collections::HashSet;
use std::sync::Mutex;

use rusqlite::{Params, Row, Statement};
use serde::de::DeserializeOwned;

use super::{StoreError, StoreResult};
use crate::automation::model::{Automation, LastRun};

/// The ids of the rows that were left out since the host started.
#[derive(Default)]
pub(super) struct Unreadable(Mutex<HashSet<String>>);

impl Unreadable {
    /// Every row of `stmt` that `read` can read. A database error still fails
    /// the whole list. The rows need an `id` column.
    pub(super) fn collect<T>(
        &self,
        stmt: &mut Statement<'_>,
        params: impl Params,
        read: impl Fn(&Row<'_>) -> rusqlite::Result<StoreResult<T>>,
    ) -> StoreResult<Vec<T>> {
        let mut rows = stmt.query(params)?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            match read(row).unwrap_or_else(|error| Err(error.into())) {
                Ok(value) => found.push(value),
                Err(error) => {
                    let id: String = row.get("id").unwrap_or_default();
                    if !self.leaves_out(&id, &error) {
                        return Err(error);
                    }
                }
            }
        }
        Ok(found)
    }

    /// Whether `error` is about what the row `id` holds, so only that row is
    /// left out. Logs the row once per start, without what it holds.
    pub(super) fn leaves_out(&self, id: &str, error: &StoreError) -> bool {
        if !is_unreadable(error) {
            return false;
        }
        let is_new = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.to_string());
        if is_new {
            log::warn!("[Automation] row {id} cannot be read by this build and is left out");
        }
        true
    }
}

/// Whether the error is about what one row holds, not about the database.
fn is_unreadable(error: &StoreError) -> bool {
    use rusqlite::Error::{
        FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType, Utf8Error,
    };
    match error {
        StoreError::Json(_) | StoreError::Corrupt(_) => true,
        StoreError::Sqlite(error) => matches!(
            error,
            FromSqlConversionFailure(..)
                | IntegralValueOutOfRange(..)
                | InvalidColumnType(..)
                | Utf8Error(..)
        ),
        _ => false,
    }
}

pub(super) fn from_i64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

/// Parses a unit enum from its serde name, the inverse of `wire_name`.
pub(super) fn from_wire<T: DeserializeOwned>(name: String) -> StoreResult<T> {
    Ok(serde_json::from_value(serde_json::Value::String(name))?)
}

/// Rows map in two steps: rusqlite reads the columns, then JSON and enum
/// columns parse, so a corrupt row surfaces as a typed store error.
pub(super) fn read_automation(row: &Row<'_>) -> rusqlite::Result<StoreResult<Automation>> {
    let trigger: String = row.get("trigger_json")?;
    let graph: String = row.get("graph_json")?;
    let isolation: String = row.get("isolation")?;
    let last_run_id: Option<String> = row.get("last_run_id")?;
    let last_run_status: Option<String> = row.get("last_run_status")?;
    let last_run_finished_at: Option<i64> = row.get("last_run_finished_at")?;
    let id: String = row.get("id")?;
    let project_id: String = row.get("project_id")?;
    let name: String = row.get("name")?;
    let revision: i64 = row.get("revision")?;
    let approved_revision: Option<i64> = row.get("approved_revision")?;
    let enabled: bool = row.get("enabled")?;
    let next_run_at: Option<i64> = row.get("next_run_at")?;
    let consecutive_errors: u32 = row.get("consecutive_errors")?;
    let schedule_error_count: u32 = row.get("schedule_error_count")?;
    let unseen_failures: u32 = row.get("unseen_failures")?;
    let created_at: i64 = row.get("created_at")?;
    let updated_at: i64 = row.get("updated_at")?;
    let deleted_at: Option<i64> = row.get("deleted_at")?;
    let layout: String = row.get("layout_json")?;
    let missed: String = row.get("missed")?;
    Ok((|| {
        let last_run = match (last_run_id, last_run_status, last_run_finished_at) {
            (Some(run_id), Some(status), Some(finished_at)) => Some(LastRun {
                run_id: run_id.into(),
                status: from_wire(status)?,
                finished_at,
            }),
            _ => None,
        };
        Ok(Automation {
            id: id.into(),
            project_id,
            name,
            revision: from_i64(revision),
            approved_revision: approved_revision.map(from_i64),
            enabled,
            trigger: serde_json::from_str(&trigger)?,
            graph: serde_json::from_str(&graph)?,
            layout: serde_json::from_str(&layout)?,
            isolation: from_wire(isolation)?,
            missed: from_wire(missed)?,
            next_run_at,
            consecutive_errors,
            schedule_error_count,
            unseen_failures,
            last_run,
            created_at,
            updated_at,
            deleted_at,
        })
    })())
}
