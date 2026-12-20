//! Tauri twins of `GET`/`PUT /api/telemetry`. Both call the installed
//! [`crate::telemetry::Telemetry`], so either transport returns the same body.

use super::IpcResult;
use crate::telemetry::{ConsentChange, TelemetryView};

const UNAVAILABLE: &str = "TELEMETRY_UNAVAILABLE";

#[tauri::command]
pub fn telemetry_get() -> IpcResult<TelemetryView> {
    match crate::telemetry::installed() {
        Some(telemetry) => IpcResult::success(telemetry.view()),
        None => IpcResult::error("telemetry is not running", UNAVAILABLE),
    }
}

#[tauri::command]
pub fn telemetry_set(change: ConsentChange) -> IpcResult<TelemetryView> {
    let Some(telemetry) = crate::telemetry::installed() else {
        return IpcResult::error("telemetry is not running", UNAVAILABLE);
    };
    match telemetry.update(&change) {
        Ok(view) => IpcResult::success(view),
        Err(error) => IpcResult::error(
            format!("could not save consent: {error}"),
            "TELEMETRY_SAVE_FAILED",
        ),
    }
}
