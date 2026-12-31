//! Closing a terminal tab (`use-terminal-close.ts`): the tab goes at once and the host is asked to
//! kill its PTY. A terminal that the host doesn't kill, and that still runs, gets its tab back.

use std::collections::BTreeSet;

use client::CallId;
use client::terminal::{Command, TermError};
use model::workspace::Tab;
use serde_json::{Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;

use crate::State;
use crate::terminal::preserved_entry;

/// A closed tab whose kill is out, or whose terminal is being looked for after a refused one.
#[derive(Clone, Debug)]
pub struct Closing {
    project: String,
    id: String,
    name: Option<String>,
    /// What the host said when it refused.
    refusal: Option<String>,
}

/// Whether the host's answer names terminal `id`, with a claim or without.
fn listed(data: &Value, id: &str) -> bool {
    data["terminals"].as_array().is_some_and(|all| all.iter().any(|t| t["id"] == id))
}

impl State {
    /// A closed terminal tab kills its PTY, when this client holds it. A tab that went because
    /// the project switched is not closed: its session stays. A shown tab for a PTY this client
    /// does not hold (a saved layout brought it back) asks the host whether it still runs.
    pub(crate) fn reap_closed_tabs(&mut self) -> bool {
        let Some(project) = self.session.workspace.project().map(str::to_owned) else { return false };
        let now: BTreeSet<String> = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Terminal { terminal_id, .. } => Some(terminal_id.clone()),
                _ => None,
            })
            .collect();
        let closed: Vec<String> = match &self.session.terms.shown {
            Some((shown_project, before)) if *shown_project == project => before.difference(&now).cloned().collect(),
            _ => Vec::new(),
        };
        // The user closed these here: the next layout write drops them.
        if !closed.is_empty() {
            self.session.terms.closed_focus.extend(closed.iter().cloned());
            self.session.terms.layout_sync.entry(project.clone()).or_default().removed.extend(closed.iter().cloned());
        }
        // Not while a project switch is loading: the reply could not be acted on yet.
        let settled = self.active_project().is_some_and(|p| p.id == project);
        if self.session.terms.host.is_some() && settled {
            for id in now.iter().filter(|id| self.session.terms.sessions.should_restore(id)).cloned().collect::<Vec<_>>() {
                let call = self.session.terms.request(WebTerminalRequestType::ListPreserved, json!({ "projectId": project, "terminalId": id }), false);
                self.session.terms.sessions.restore(call, &project, &id);
                log::info!("[term] asking whether restored tab {id} still runs (call {call})");
            }
        }
        self.session.terms.shown = Some((project, now));
        for id in &closed {
            self.command_editor_forget(id);
            self.session.terms.views.remove(id);
            let name = self.session.terms.names.remove(id);
            if let Some(host) = &mut self.session.terms.host {
                host.forget(id);
            }
            let Some(session) = self.session.terms.sessions.close(id) else {
                log::info!("[term] tab closed for {id}, which this client does not hold; nothing to kill");
                continue;
            };
            log::info!("[term] tab closed; killing {id}");
            let call = self.session.terms.request(WebTerminalRequestType::Kill, json!({ "terminalId": id }), true);
            // One that ended by itself has nothing left to kill.
            if !matches!(session.status, model::terminal::Status::Exited { .. }) {
                let closing = Closing { project: session.project_id, id: id.clone(), name, refusal: None };
                self.session.terms.closing.insert(call, closing);
            }
            self.session.terms.send(Command::Detach { terminal_id: id.clone() });
        }
        !closed.is_empty()
    }

    /// The host answered the kill of a closed tab, or, after it refused that, whether the
    /// terminal still runs. One that does comes back, so it can be closed again
    /// (`closeTerminalByRecordId` keeps the tab). One that is gone needed no kill.
    pub(crate) fn terminal_close_answered(&mut self, call: CallId, result: Result<Value, TermError>) {
        let Some(mut closing) = self.session.terms.closing.remove(&call) else { return };
        let (refusal, found) = match (closing.refusal.take(), result) {
            (None, Ok(_)) => {
                self.session.terms.starts_with.remove(&closing.id);
                return;
            }
            (None, Err(e)) => {
                log::warn!("[term] killing {} failed: {} {}", closing.id, e.code, e.message);
                closing.refusal = Some(e.message);
                let payload = json!({ "projectId": closing.project, "terminalId": closing.id });
                let call = self.session.terms.request(WebTerminalRequestType::ListPreserved, payload, false);
                self.session.terms.closing.insert(call, closing);
                return;
            }
            (Some(refusal), Ok(data)) => match preserved_entry(&data, &closing.id) {
                Some(found) => (refusal, Some(found)),
                None if listed(&data, &closing.id) => {
                    log::warn!("[term] {} runs on, but the host gave no claim for it", closing.id);
                    (refusal, None)
                }
                None => return log::info!("[term] {} was gone already", closing.id),
            },
            // It may run on. A tab for it could end up with a new shell, so only the error shows.
            (Some(refusal), Err(e)) => {
                log::warn!("[term] whether {} still runs is unknown: {} {}", closing.id, e.code, e.message);
                (refusal, None)
            }
        };
        let words = if refusal.is_empty() { "Failed to close terminal process. Please try again." } else { refusal.as_str() };
        self.toast_error(words, "");
        let Some(found) = found else { return };
        if self.session.workspace.project() != Some(closing.project.as_str()) {
            return log::warn!("[term] {} runs on in a project that is not shown", closing.id);
        }
        log::info!("[term] {} still runs; its tab comes back", closing.id);
        // The answer holds all it takes to attach. Asking again could fail, and the tab would
        // get a new shell.
        let (claim, cols, rows) = (found.claim.clone(), found.cols, found.rows);
        self.session.terms.sessions.restore(call, &closing.project, &closing.id);
        if self.session.terms.sessions.restored(call, Some(found)).is_some() {
            self.terminal_attach(&closing.id, &claim, cols, rows);
        }
        if let Some(sync) = self.session.terms.layout_sync.get_mut(&closing.project) {
            sync.removed.remove(&closing.id);
        }
        if let Some(name) = closing.name {
            self.session.terms.names.insert(closing.id.clone(), name);
        }
        self.session.workspace.step(model::workspace::Event::AddTerminalTab(closing.id, None));
    }
}
