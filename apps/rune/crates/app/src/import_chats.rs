//! "Import chats" (`useRailImportChats`, `ImportChatsButton`, `useImportChats`): the dialog
//! opens on the active project's working copy from the rail's Projects `+` menu or the
//! phone drawer, lists the sessions the picked agent keeps there through the ACP store's
//! `listImportableSessions`, and imports the chosen ones with `importAgentSessions`. The
//! store's host effects (`session/list`, `import_agent_session`, the index reload) run in
//! `agent_host` and here; the imported chats then show in the rail.

use std::collections::BTreeMap;

use model::acp::{Effect, Event, ImportRequest};
use model::import_chats::{self as rules, ImportChats};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

/// The dialog's overlay key.
pub const IMPORT_CHATS: &str = "import-chats";
/// Its Agent select.
pub const AGENT_SELECT: &str = "import-chats-agent";

/// The model request ids this dialog names ("IM").
const REQUEST_BASE: u64 = 0x494D_0000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    /// A listing, with the dialog's listing token.
    List(u64),
    /// An import run, by its run id.
    Import(u64),
}

#[derive(Debug, Default)]
pub struct ImportChatsUi {
    pub chats: ImportChats,
    requests: BTreeMap<u64, Request>,
    seq: u64,
    /// The run the dialog shows; a reply from any other run is dropped.
    run: Option<u64>,
    /// The agent config the last listing read.
    listed_config: Option<String>,
    /// The worktree the dialog opened on, as `(folder, branch)`; none for the project's folder.
    worktree: Option<(String, String)>,
}

pub(crate) fn is_import_request(request: u64) -> bool {
    (REQUEST_BASE..REQUEST_BASE + (1 << 32)).contains(&request)
}

impl State {
    /// The worktree a chat that ran in `cwd` belongs to, as `(folder, branch)`: the one the
    /// dialog reads, when it is that folder. The host records it as for a new chat there, so
    /// the chat names it. The branch is the listed one, which follows a rename.
    pub(crate) fn import_worktree_of(&self, cwd: &str) -> Option<(String, String)> {
        let key = model::workspace::normalize_path(cwd);
        let (path, branch) = self.import_ui.worktree.clone().filter(|(path, _)| model::workspace::normalize_path(path) == key)?;
        let project = self.project_by_id(&self.import_ui.chats.project_id);
        let listed = project.and_then(|p| p.client.worktrees.as_ref()?.iter().find(|w| model::workspace::normalize_path(&w.path) == key));
        let branch = listed.map_or(branch, |w| w.branch.clone());
        Some((path, branch))
    }

    /// The working copy an import reads: the active project's worktree pick, else its
    /// folder. None without an open project or folder.
    pub(crate) fn import_target(&self) -> Option<(String, String)> {
        let project = self.active_project().filter(|p| p.is_archived != Some(true))?;
        let cwd = match self.launch_checkout(&project.id) {
            Ok(crate::worktree_launch::Checkout::Existing { path, .. }) => path,
            _ => project.path.clone().unwrap_or_default(),
        };
        (!cwd.trim().is_empty()).then(|| (cwd, project.id.clone()))
    }

    /// The configured agents, as `(id, name)`.
    pub(crate) fn import_configs(&self) -> Vec<(String, String)> {
        self.session.composer.agents.iter().map(|a| (a.id.clone(), a.name.clone())).collect()
    }

    /// The agent the dialog reads.
    pub(crate) fn import_config_id(&self) -> Option<String> {
        let picked = self.import_ui.chats.picked_config.as_deref();
        rules::config_id(&self.import_configs(), picked, self.session.composer.picked.as_deref())
    }

    /// Opens the dialog on the active working copy and lists its chats.
    pub fn open_import_chats(&mut self) {
        let Some((cwd, project)) = self.import_target() else { return };
        log::info!("[rail] chat import started for project {project}");
        self.overlays.open(IMPORT_CHATS);
        self.import_ui.worktree = match self.launch_checkout(&project) {
            Ok(crate::worktree_launch::Checkout::Existing { path, branch }) => Some((path, branch)),
            _ => None,
        };
        let token = self.import_ui.chats.open(&cwd, &project);
        self.import_list(token);
    }

    /// Asks the store for the importable sessions under listing `token`.
    fn import_list(&mut self, token: u64) {
        let Some(config) = self.import_config_id() else { return };
        self.import_ui.listed_config = Some(config.clone());
        let request = self.import_request(Request::List(token));
        // The store tells an importable session from a known one by its chat index, which
        // here holds only the chats this client opened: the rail's chats go along apart.
        let known = self.session.chats.list().iter().map(|c| c.session_id.clone()).collect();
        let chats = &self.import_ui.chats;
        let event = Event::ListImportableSessions(config, chats.cwd.clone(), Some(chats.project_id.clone()), request, known);
        self.acp_step(event);
    }

    fn import_request(&mut self, request: Request) -> u64 {
        let ui = &mut self.import_ui;
        ui.seq += 1;
        let id = REQUEST_BASE + ui.seq;
        ui.requests.insert(id, request);
        id
    }

    /// The agent configs changed: an open dialog whose agent is now another one (it arrived,
    /// was removed or renamed away) lists again, as React's listing re-runs on `configId`.
    pub(crate) fn import_agents_changed(&mut self) {
        let chats = &self.import_ui.chats;
        if !chats.open || chats.importing {
            return;
        }
        let now = self.import_config_id();
        if now == self.import_ui.listed_config {
            return;
        }
        // The old listing goes either way, so a late reply is dropped and the removed
        // agent's chats can no longer be imported; with no agent left nothing lists.
        self.import_ui.listed_config = None;
        let token = self.import_ui.chats.begin_listing(true);
        self.import_list(token);
    }

    /// The Agent select picked the `index`-th agent.
    pub fn import_pick_agent(&mut self, index: usize) {
        self.close(AGENT_SELECT);
        let Some((id, _)) = self.import_configs().into_iter().nth(index) else { return };
        if self.import_ui.chats.importing || self.import_config_id().as_deref() == Some(id.as_str()) {
            return;
        }
        let token = self.import_ui.chats.pick_config(&id);
        self.import_list(token);
    }

    /// "Try again" after a listing failed.
    pub fn import_retry(&mut self) {
        let token = self.import_ui.chats.begin_listing(true);
        self.import_list(token);
    }

    /// Imports the chosen chats.
    pub fn import_start(&mut self) {
        let Some((agent_id, sessions)) = self.import_ui.chats.start_import() else { return };
        let run = self.import_ui.seq + 1;
        let request = self.import_request(Request::Import(run));
        self.import_ui.run = Some(run);
        let chats = &self.import_ui.chats;
        let project_id = Some(chats.project_id.clone()).filter(|p| !p.is_empty());
        let import = ImportRequest { agent_id, cwd: chats.cwd.clone(), project_id, sessions, request };
        self.acp_step(Event::ImportAgentSessions(import));
    }

    /// "Stop import": the chat in flight finishes, no other starts.
    pub fn import_stop(&mut self) {
        if !self.import_ui.chats.importing {
            return;
        }
        self.import_ui.chats.request_stop();
        self.acp_step(Event::StopImport);
    }

    /// Every way out of the dialog: while importing it stops the run instead.
    pub fn import_dismiss(&mut self) {
        if self.import_ui.chats.importing {
            self.import_stop();
        } else {
            self.close(IMPORT_CHATS);
        }
    }

    /// The dialog went away, however it did: its run stops and every answer still out for
    /// it (listings and the run) is dropped.
    pub(crate) fn import_closed(&mut self) {
        let ui = &mut self.import_ui;
        let running = ui.run.take().is_some();
        ui.requests.clear();
        ui.listed_config = None;
        ui.worktree = None;
        ui.chats.close();
        if running {
            self.acp_step(Event::StopImport);
        }
    }

    /// The run `run` is the one the dialog shows.
    fn current_run(&self, request: u64) -> Option<u64> {
        match self.import_ui.requests.get(&request) {
            Some(Request::Import(run)) if self.import_ui.run == Some(*run) => Some(*run),
            _ => None,
        }
    }

    /// Runs an import effect; any other effect comes back.
    pub(crate) fn run_import_effect(&mut self, effect: Effect) -> Option<Effect> {
        // A dialog some raw overlay close took away still closes as it should.
        if self.import_ui.chats.open && !self.overlays.is_open(IMPORT_CHATS) {
            self.import_closed();
        }
        match effect {
            Effect::ActionResolved { request, value } if is_import_request(request) => self.import_answered(request, Ok(value)),
            Effect::ActionRejected { message, request: Some(request) } if is_import_request(request) => {
                self.import_answered(request, Err(message));
            }
            Effect::ImportProgress { request, done, outcome } => {
                if self.current_run(request).is_some() {
                    self.import_ui.chats.progressed(done, &outcome);
                }
            }
            Effect::RefreshSessionIndex { .. } => {
                self.call(WsRequestType::ListPersistedSessions, json!({}), Pending::IndexReload(Box::new(effect)));
            }
            other => return Some(other),
        }
        None
    }

    fn import_answered(&mut self, request: u64, result: Result<Value, String>) {
        match self.import_ui.requests.remove(&request) {
            Some(Request::List(token)) => {
                if let Err(message) = &result {
                    log::warn!("[import] listing agent sessions failed: {message}");
                }
                self.import_ui.chats.listed(token, result.as_ref().map_err(String::as_str));
            }
            Some(Request::Import(run)) if self.import_ui.run != Some(run) => {
                log::info!("[import] dropped the answer of an earlier import run");
            }
            Some(Request::Import(_)) => {
                self.import_ui.run = None;
                let done = self.import_ui.chats.finish(result.as_ref().ok());
                if let Err(message) = &result {
                    log::warn!("[import] import run failed: {message}");
                }
                if done.imported > 0 {
                    self.toasts.push(self.now, ui::overlay::ToastKind::Success, rules::imported_toast(done.imported), None);
                }
                for (_, message) in &done.failures {
                    log::warn!("[import] importing an agent session failed: {message}");
                }
                if done.close {
                    self.close(IMPORT_CHATS);
                } else if done.relist {
                    let token = self.import_ui.chats.begin_listing(false);
                    self.import_list(token);
                }
            }
            None => {}
        }
    }

    /// The chat list an index reload read: the rail takes it, and the store merges it.
    pub(crate) fn index_reloaded(&mut self, effect: Effect, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(reply) => {
                let rows = reply.clone().unwrap_or(json!([]));
                let entries = rows.as_array().into_iter().flatten().filter_map(model::acp::index_entry_from_summary).collect();
                self.chats_listed(Ok(reply));
                self.acp_step(Event::SessionIndexReloaded(effect, entries));
            }
            Err(e) => {
                log::warn!("[import] reloading the chat index failed: {}", e.code);
                self.acp_step(Event::SessionIndexReloadFailed(effect, e.message));
            }
        }
    }
}

#[cfg(test)]
#[path = "import_chats_tests.rs"]
mod tests;
