//! Lists of rows, less the ones this build cannot read. A newer build may
//! have stored a trigger, a node or a status this one does not know: that row
//! is left as it is, and it does not hide the others.

use std::collections::HashSet;
use std::sync::Mutex;

use rusqlite::{Params, Row, Statement};

use super::{StoreError, StoreResult};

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
