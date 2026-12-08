//! `ProjectBusyDialog` and `project-busy-store.ts`: a delete, archive or folder change the host
//! refused with `project_busy` (chats or terminals still run in the project) waits here for
//! the user. Only Confirm resends it with `cascade: true`, and the host stops what is bound;
//! Cancel ("Keep project") leaves the project and everything in it alone.

use std::collections::VecDeque;

use model::projects::Event as ProjectEvent;
use model::working_copies::{BusyKind, busy_copy};
use rune::El;
use serde_json::Value;
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::toast::ToastKind;
use ui::overlay::{ConfirmDialog, ConfirmVariant};

use crate::State;
use crate::sync::Pending;

/// The overlay key of the busy dialog.
pub const PROJECT_BUSY: &str = "project-busy";

/// The `project_busy` refusal code.
const PROJECT_BUSY_CODE: &str = "project_busy";

/// A project command that can find the project busy, and what its reply needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectCommand {
    pub kind: BusyKind,
    pub project_id: String,
    pub request: WsRequestType,
    pub payload: Value,
    /// The refusal toast's title.
    pub what: &'static str,
}

/// A refusal waiting for the user's answer (`ProjectBusyRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct BusyRequest {
    /// Which refusal this is, so a resend's reply drops this one and no other.
    pub id: u64,
    pub command: ProjectCommand,
    pub project_name: String,
    pub sessions: usize,
    pub terminals: usize,
}

#[derive(Debug, Default)]
pub struct BusyUi {
    /// Oldest first; a group delete can refuse several projects.
    pub requests: VecDeque<BusyRequest>,
    /// The cascade resend of the first request is in flight.
    pub resending: bool,
    next_id: u64,
}

impl State {
    /// Sends a delete, archive or folder change; a busy refusal asks the user.
    pub(crate) fn project_command(&mut self, command: ProjectCommand) {
        log::info!("[projects] {:?} sent", command.kind);
        self.call(
            command.request,
            command.payload.clone(),
            Pending::ProjectCommand(Box::new(command), None),
        );
    }

    /// `remove_project`.
    pub(crate) fn delete_project(&mut self, project_id: &str) {
        self.project_command(ProjectCommand {
            kind: BusyKind::Delete,
            project_id: project_id.to_owned(),
            request: WsRequestType::RemoveProject,
            payload: serde_json::json!({ "projectId": project_id }),
            what: "Failed to delete the project",
        });
    }

    /// `update_project { isArchived: true }`.
    pub(crate) fn archive_project(&mut self, project_id: &str) {
        self.project_command(ProjectCommand {
            kind: BusyKind::Archive,
            project_id: project_id.to_owned(),
            request: WsRequestType::UpdateProject,
            payload: serde_json::json!({ "projectId": project_id, "isArchived": true }),
            what: "Failed to archive the project",
        });
    }

    /// `projectRegistryApi.restore`: `update_project { isArchived: false }`. Unlike archive
    /// and delete, a refusal is only reported; React has no busy-cascade path for restore.
    pub(crate) fn restore_project(&mut self, project_id: &str) {
        log::info!("[projects] restore sent");
        self.call(
            WsRequestType::UpdateProject,
            serde_json::json!({ "projectId": project_id, "isArchived": false }),
            Pending::RestoreProject(project_id.to_owned()),
        );
    }

    pub(crate) fn project_restored(
        &mut self,
        project_id: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        match result {
            Ok(_) => {
                log::info!("[projects] restore done");
                self.group_import_restored(project_id);
            }
            Err(e) => {
                log::warn!("[projects] restore failed: {}", e.code);
                self.group_import_restore_failed(project_id);
                self.toasts.push(
                    self.now,
                    ToastKind::Error,
                    format!("Could not restore the project: {}", e.message),
                    None,
                );
            }
        }
    }

    /// A project command's reply. `resent` names the request whose cascade resend the
    /// dialog's Confirm sent.
    pub(crate) fn project_command_replied(
        &mut self,
        command: ProjectCommand,
        resent: Option<u64>,
        result: Result<Option<Value>, WsError>,
    ) {
        if let Some(id) = resent {
            // Drop only the request just answered: a resend refused again queues a fresh one.
            self.busy.resending = false;
            self.busy.requests.retain(|r| r.id != id);
        }
        match result {
            Ok(_) => {
                log::info!("[projects] {:?} done", command.kind);
                // The host dropped it; what this device kept for it goes too.
                if command.kind == BusyKind::Delete {
                    self.projects_step(ProjectEvent::ForgetProjectPrefs(
                        command.project_id.clone(),
                    ));
                }
            }
            Err(e) if e.code == PROJECT_BUSY_CODE => {
                let (sessions, terminals) = e
                    .details
                    .as_ref()
                    .map_or((0, 0), |d| (d.sessions.len(), d.terminals.len()));
                log::info!(
                    "[projects] {:?} refused: project busy ({sessions} chat(s), {terminals} terminal(s))",
                    command.kind
                );
                let project_name = self
                    .project_by_id(&command.project_id)
                    .map_or_else(|| "This project".to_owned(), |p| p.name.clone());
                self.busy
                    .requests
                    .retain(|r| r.command.project_id != command.project_id);
                let id = self.busy.next_id;
                self.busy.next_id += 1;
                self.busy.requests.push_back(BusyRequest {
                    id,
                    command,
                    project_name,
                    sessions,
                    terminals,
                });
                self.overlays.open(PROJECT_BUSY);
            }
            Err(e) => {
                log::warn!("[projects] {:?} failed: {}", command.kind, e.code);
                self.toast_error(command.what, &e.message);
            }
        }
        if self.busy.requests.is_empty() {
            self.overlays.close(PROJECT_BUSY);
        }
    }

    /// `projectRegistryApi.setDefault`: the host default that devices with no choice of their
    /// own start on. The Default label moves when the `projects` watch delivers it.
    pub(crate) fn set_default_project(&mut self, project_id: &str) {
        if self.sync.defaulting.is_some() {
            return;
        }
        self.sync.defaulting = Some(project_id.to_owned());
        self.call(
            WsRequestType::SetDefaultProject,
            serde_json::json!({ "projectId": project_id }),
            Pending::SetDefault(project_id.to_owned()),
        );
    }

    pub(crate) fn default_project_set(
        &mut self,
        project_id: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        self.sync.defaulting = None;
        match result {
            Ok(_) => {
                let name = self
                    .project_by_id(project_id)
                    .map_or_else(|| "The project".to_owned(), |p| p.name.clone());
                self.toasts.push(
                    self.now,
                    ui::overlay::ToastKind::Success,
                    format!("\"{name}\" is now the host default"),
                    None,
                );
            }
            Err(e) => {
                log::warn!("[projects] set_default_project failed: {}", e.code);
                self.toast_error("Failed to set host default", &e.message);
            }
        }
    }

    /// Confirm: resend the first request with `cascade: true`.
    pub(crate) fn confirm_project_busy(&mut self) {
        if self.busy.resending {
            return;
        }
        let Some(first) = self.busy.requests.front().cloned() else {
            return;
        };
        self.busy.resending = true;
        let mut command = first.command;
        command.payload["cascade"] = Value::Bool(true);
        log::info!("[projects] {:?} resent with cascade", command.kind);
        self.call(
            command.request,
            command.payload.clone(),
            Pending::ProjectCommand(Box::new(command), Some(first.id)),
        );
    }

    /// Cancel: the project stays as it is.
    pub(crate) fn dismiss_project_busy(&mut self) {
        if self.busy.resending {
            return;
        }
        self.busy.requests.pop_front();
        if self.busy.requests.is_empty() {
            self.overlays.close(PROJECT_BUSY);
        }
    }
}

pub fn layer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.overlays.is_open(PROJECT_BUSY) {
        return;
    }
    let Some(request) = s.busy.requests.front() else {
        return;
    };
    let copy = busy_copy(
        request.command.kind,
        &request.project_name,
        request.sessions,
        request.terminals,
    );
    ConfirmDialog::new(PROJECT_BUSY, copy.title, copy.message)
        .variant(ConfirmVariant::Danger)
        .confirm_label(copy.confirm)
        .cancel_label("Keep project")
        .loading(s.busy.resending)
        .open(true)
        .on_cancel(|s: &mut State| s.dismiss_project_busy())
        .on_confirm(|s: &mut State| s.confirm_project_busy())
        .build(t, layer);
}

#[cfg(test)]
#[path = "project_busy_tests.rs"]
mod tests;
