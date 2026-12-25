use super::IpcResult;
use crate::telemetry::chat_opens::ChatsOpenedReport;
use crate::telemetry::{ConsentChange, OnboardingStepReport, TelemetryView};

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

#[tauri::command]
pub fn telemetry_onboarding_step(report: OnboardingStepReport) -> IpcResult<()> {
    crate::telemetry::record(report.event());
    IpcResult::success(())
}

#[tauri::command]
pub async fn telemetry_chats_opened(report: ChatsOpenedReport) -> IpcResult<()> {
    if let Some(telemetry) = crate::telemetry::installed() {
        tokio::task::spawn_blocking(move || {
            telemetry.count_chat_opens(&report, chrono::Utc::now());
        });
    }
    IpcResult::success(())
}
