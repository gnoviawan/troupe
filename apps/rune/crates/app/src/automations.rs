//! The automations driver (`AutomationsPanel.tsx`, `use-automations.ts`): while the active
//! project has an Automations tab it reads the project's automations, the selected one's
//! detail and runs, and an open run's steps, on the `/api/automations` routes. Each read keeps
//! only its latest reply and keeps the last good data when a refresh fails. It re-reads on
//! `automation_changed`, and polls an open run's steps while the run works. The actions run
//! the facade's calls with React's toasts.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::automations::routes::{Call, Method as RouteMethod};
use model::automations::{Automation, Changed, Detail, Run, RunStatus, Step};
use model::workspace::Tab;
use serde::de::DeserializeOwned;
use serde_json::Value;
use troupe_flow::canvas::FlowState;

use crate::State;
use crate::host::Fetch;

pub const DELETE_CONFIRM: &str = "automation-delete-confirm";
/// `RUNS_PAGE`.
const RUNS_PAGE: u32 = 25;
/// `RUNNING_POLL_MS`, in seconds.
const RUNNING_POLL: f64 = 2.0;

/// What a reply is for. Reads carry the request they answer, so a superseded reply is dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum AutoFetch {
    List {
        project: String,
        request: u64,
    },
    Detail {
        id: String,
        request: u64,
    },
    Runs {
        id: String,
        request: u64,
    },
    Steps {
        run_id: String,
        request: u64,
    },
    Act(Act),
    /// A draft's dry run, save, head read or position write (`automation_editor`).
    Edit(String, crate::automation_editor::EditFetch),
    /// The Secrets dialog's list read and its writes (`automation_secrets`).
    Vault(crate::automation_secrets::VaultFetch),
    /// The trigger inspector's next-runs preview. `key` is the schedule JSON it asked about.
    SchedulePreview {
        key: String,
    },
    /// The "Suggested" section's list read or dismiss (`automation_suggestions`).
    Suggest(crate::automation_suggestions::SuggestFetch),
    /// The agent step's `list_agents` read (`automation_agents`).
    Agents { request: u64 },
}

/// A button's call, as `AutomationDetail`'s `act` names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Enable,
    RunNow,
    Delete,
    Approve,
    Cancel,
    Seen,
    /// The approval card's Approve (`true`) or Reject, for the run it was sent for.
    Decide(String, bool),
}

impl Act {
    /// The toast's lead when the call fails.
    fn failure(&self) -> &'static str {
        match self {
            Act::Enable => "Could not change the automation",
            Act::RunNow => "Could not start the run",
            Act::Delete => "Could not delete the automation",
            Act::Approve => "Could not approve",
            Act::Cancel => "Could not cancel the run",
            Act::Seen => "Could not mark the failures seen",
            Act::Decide(..) => "Could not record the decision",
        }
    }
}

/// One read: its key, the data for that key, the last error, and the request in flight.
#[derive(Debug)]
pub struct Query<T> {
    pub key: Option<String>,
    pub data: Option<T>,
    pub error: Option<String>,
    request: u64,
    pub pending: bool,
}

impl<T> Default for Query<T> {
    fn default() -> Self {
        Query {
            key: None,
            data: None,
            error: None,
            request: 0,
            pending: false,
        }
    }
}

impl<T> Query<T> {
    /// The data for `key`, else none.
    pub fn of(&self, key: &str) -> Option<&T> {
        (self.key.as_deref() == Some(key))
            .then_some(self.data.as_ref())
            .flatten()
    }

    pub(crate) fn start(&mut self, key: &str, request: u64) {
        if self.key.as_deref() != Some(key) {
            self.data = None;
            self.error = None;
        }
        self.key = Some(key.to_owned());
        self.request = request;
        self.pending = true;
    }

    /// Lands a reply; a failed refresh keeps the last good data on screen.
    pub(crate) fn land(&mut self, request: u64, result: Result<T, String>) -> bool {
        if request != self.request {
            return false;
        }
        self.pending = false;
        match result {
            Ok(data) => {
                self.data = Some(data);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}

#[derive(Debug, Default)]
pub struct AutomationsUi {
    /// The project whose automations are read.
    pub project: Option<String>,
    pub list: Query<Vec<Automation>>,
    /// The automation the user picked; none shows the first on desktop, the list on a phone.
    pub chosen: Option<String>,
    pub detail: Query<Detail>,
    pub runs: Query<Vec<Run>>,
    /// The run that fills the pane.
    pub run_id: Option<String>,
    pub steps: Query<Vec<Step>>,
    pub busy: Option<Act>,
    /// The automation the delete confirm names, `(id, name)`, captured when it opened: the
    /// selection may move to another automation before the user confirms.
    pub deleting: Option<(String, String)>,
    pub cancelling: bool,
    /// The detail page's read-only diagram.
    pub diagram: FlowState,
    /// The run view's canvas, its inspected step and whether the step list is open.
    pub run_flow: FlowState,
    pub inspected: Option<String>,
    pub steps_closed: bool,
    /// The inspected step whose output is folded away; another step opens unfolded.
    pub output_folded: Option<String>,
    /// The approval park the open run was last seen on (`parkKey`): a new one opens its step.
    pub park: Option<(String, Option<u64>)>,
    /// The decision in flight: its run, and Approve (`true`) or Reject.
    pub deciding: Option<(String, bool)>,
    pub secrets: crate::automation_secrets::SecretsUi,
    /// The "Suggested" section above the list.
    pub suggested: crate::automation_suggestions::SuggestedUi,
    /// The agent picker's list of agents the host can launch.
    pub agents: crate::automation_agents::AgentsUi,
    /// Loop iterations the run view shows, by for_each id.
    pub picks: BTreeMap<String, u64>,
    /// The automation the editor is open on, and its draft.
    pub editing: Option<String>,
    pub editor: Option<crate::automation_editor::EditorUi>,
    /// The detail whose unseen failures were last marked seen, with the count.
    seen: Option<(String, u64)>,
    next_poll: f64,
    requests: u64,
    /// Calls made with no server link (a headless run or a test), oldest first.
    pub(crate) unsent: Vec<(AutoFetch, HttpRequest)>,
}

impl AutomationsUi {
    /// The automation the pane shows: the user's pick while it exists, else the first.
    pub fn selected(&self) -> Option<&str> {
        let list = self.list.data.as_deref();
        match (&self.chosen, list) {
            (Some(id), Some(list)) if list.iter().any(|a| a.id == *id) => Some(id),
            (Some(id), None) => Some(id),
            (_, Some(list)) => list.first().map(|a| a.id.as_str()),
            _ => None,
        }
    }

    pub fn open_run(&self) -> Option<&Run> {
        let id = self.run_id.as_deref()?;
        self.runs.data.as_ref()?.iter().find(|r| r.id == id)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }
}

pub(crate) fn message(error: HttpError) -> String {
    match error {
        HttpError::Refused { message, .. } => message,
        HttpError::Network(detail) => detail,
        HttpError::InProgress => "the first run of this command is still going".to_owned(),
    }
}

/// A reply parsed at the boundary: a shape the contract does not name is a failure.
pub fn decode<T: DeserializeOwned>(
    operation: &str,
    result: Result<Value, HttpError>,
) -> Result<T, String> {
    let data = result.map_err(|e| {
        let text = message(e);
        log::warn!("[automations] {operation} failed: {text}");
        text
    })?;
    serde_json::from_value(data).map_err(|e| {
        log::warn!("[automations] {operation} returned an unexpected shape: {e}");
        format!("unexpected reply: {e}")
    })
}

impl State {
    /// The project of an Automations tab in the visible workspace, when it is the active one.
    fn automations_project(&self) -> Option<String> {
        let active = self.active_project()?.id.clone();
        self.session.workspace.ready.then_some(())?;
        let open = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .any(|tab| matches!(tab, Tab::Automations { project_id, .. } if *project_id == active));
        open.then_some(active)
    }

    pub(crate) fn automation_send(&mut self, call: Call, tag: AutoFetch) {
        let route = call.route();
        let request = HttpRequest {
            method: match route.method {
                RouteMethod::Get => Method::Get,
                RouteMethod::Post => Method::Post,
                RouteMethod::Put => Method::Put,
                RouteMethod::Delete => Method::Delete,
            },
            path: route.path,
            body: route.body,
            command_id: None,
        };
        match &mut self.session.host {
            Some(host) => host.request(request, Fetch::Automation(tag)),
            None => self.session.automations.unsent.push((tag, request)),
        }
    }

    fn load_list(&mut self, project: &str) {
        let request = self.session.automations.next();
        self.session.automations.list.start(project, request);
        self.automation_send(
            Call::List {
                project_id: project.to_owned(),
            },
            AutoFetch::List {
                project: project.to_owned(),
                request,
            },
        );
    }

    fn load_detail(&mut self, id: &str) {
        let request = self.session.automations.next();
        self.session.automations.detail.start(id, request);
        self.automation_send(
            Call::Get { id: id.to_owned() },
            AutoFetch::Detail {
                id: id.to_owned(),
                request,
            },
        );
        self.load_runs(id);
    }

    fn load_runs(&mut self, id: &str) {
        let request = self.session.automations.next();
        self.session.automations.runs.start(id, request);
        self.automation_send(
            Call::ListRuns {
                id: id.to_owned(),
                limit: RUNS_PAGE,
            },
            AutoFetch::Runs {
                id: id.to_owned(),
                request,
            },
        );
    }

    fn load_steps(&mut self, run_id: &str) {
        let request = self.session.automations.next();
        self.session.automations.steps.start(run_id, request);
        self.automation_send(
            Call::RunSteps {
                run_id: run_id.to_owned(),
            },
            AutoFetch::Steps {
                run_id: run_id.to_owned(),
                request,
            },
        );
    }

    /// `reloadAll`: the list, the detail and its runs.
    pub(crate) fn automations_reload(&mut self) {
        if let Some(project) = self.session.automations.project.clone() {
            self.load_list(&project);
        }
        if let Some(id) = self.session.automations.detail.key.clone() {
            self.load_detail(&id);
        }
    }

    /// Keeps the reads current; the time of the next poll, if one is due.
    pub(crate) fn automations_tick(&mut self, now: f64) -> Option<f64> {
        let project = self.automations_project();
        if project != self.session.automations.project {
            let ui = &mut self.session.automations;
            ui.project = project.clone();
            ui.chosen = None;
            ui.run_id = None;
            ui.editing = None;
            ui.editor = None;
            ui.list = Query::default();
            ui.detail = Query::default();
            ui.runs = Query::default();
            ui.steps = Query::default();
            ui.diagram = FlowState::default();
            ui.suggested = Default::default();
            if let Some(project) = &project {
                log::info!("[automations] reading the automations of {project}");
                self.load_list(project);
            }
        }
        project.as_ref()?;
        self.panel_suggestions_sync();
        let selected = self.session.automations.selected().map(str::to_owned);
        if selected != self.session.automations.detail.key {
            self.session.automations.run_id = None;
            self.session.automations.editing = None;
            self.session.automations.editor = None;
            self.session.automations.diagram = FlowState::default();
            match &selected {
                Some(id) => self.load_detail(id),
                None => {
                    self.session.automations.detail = Query::default();
                    self.session.automations.runs = Query::default();
                }
            }
        }
        if let Some(run_id) = self.session.automations.run_id.clone()
            && self.session.automations.steps.key.as_deref() != Some(&run_id)
        {
            self.session.automations.run_flow = FlowState::default();
            self.load_steps(&run_id);
            self.session.automations.next_poll = now + RUNNING_POLL;
        }
        self.mark_seen();
        self.follow_park();
        let working = self
            .session.automations
            .open_run()
            .is_some_and(|r| r.status == RunStatus::Running && r.parked.is_none());
        if !working {
            return None;
        }
        if now >= self.session.automations.next_poll && !self.session.automations.steps.pending {
            // The run's status rides on the runs list, which the host's change event would
            // refresh; read it with the steps so a run that ends shows it.
            if let (Some(run_id), Some(id)) = (
                self.session.automations.run_id.clone(),
                self.session.automations.detail.key.clone(),
            ) {
                self.load_steps(&run_id);
                self.load_runs(&id);
            }
            self.session.automations.next_poll = now + RUNNING_POLL;
        }
        Some(self.session.automations.next_poll)
    }

    /// A park that begins while the run is open, or the park it opens on, brings its step into
    /// the inspector, in the iteration that waits.
    fn follow_park(&mut self) {
        let Some(run) = self.session.automations.open_run() else {
            return;
        };
        let key = model::automations::inspect::park_key(run);
        if key == self.session.automations.park {
            return;
        }
        let looped = key.as_ref().and_then(|(node, _)| {
            let steps = self
                .session.automations
                .steps
                .of(&run.id)
                .map_or(&[][..], Vec::as_slice);
            model::automations::run::overlay(run, steps, &self.session.automations.picks)
                .loop_of
                .get(node)
                .cloned()
        });
        self.session.automations.park = key.clone();
        if let Some((node, iteration)) = key {
            self.session.automations.inspected = Some(node);
            if let (Some(loop_id), Some(iteration)) = (looped, iteration) {
                self.session.automations.picks.insert(loop_id, iteration);
            }
        }
    }

    /// The runs list is on screen: its failures count as seen.
    fn mark_seen(&mut self) {
        let ui = &self.session.automations;
        if ui.run_id.is_some() || ui.editing.is_some() {
            return;
        }
        let Some(detail) = ui.detail.data.as_ref() else {
            return;
        };
        let (id, unseen) = (
            detail.automation.id.clone(),
            detail.automation.unseen_failures,
        );
        if unseen == 0 || ui.seen == Some((id.clone(), unseen)) {
            return;
        }
        self.session.automations.seen = Some((id.clone(), unseen));
        self.automation_send(Call::MarkSeen { id }, AutoFetch::Act(Act::Seen));
    }

    /// `automation_changed`; none means a change may have been missed, so everything shown
    /// is read again.
    pub(crate) fn automation_changed(&mut self, change: Option<Changed>) {
        let ui = &self.session.automations;
        let project_hit = change
            .as_ref()
            .is_none_or(|c| ui.project.as_deref() == Some(c.project_id.as_str()));
        let detail_hit = change
            .as_ref()
            .is_none_or(|c| c.automation_id.is_some() && c.automation_id == ui.detail.key);
        if project_hit && let Some(project) = ui.project.clone() {
            self.load_list(&project);
            self.panel_suggestions_reload();
        }
        if let (Some(change), Some(editor)) = (&change, &mut self.session.automations.editor)
            && change.automation_id.as_deref() == Some(editor.draft.base.id.as_str())
        {
            editor.by = change.proposed_by.clone();
        }
        if detail_hit && let Some(id) = self.session.automations.detail.key.clone() {
            self.load_detail(&id);
            if let Some(run_id) = self.session.automations.run_id.clone() {
                self.load_steps(&run_id);
            }
        }
    }

    /// A reply from the automation routes.
    pub(crate) fn automation_replied(&mut self, tag: AutoFetch, result: Result<Value, HttpError>) {
        let ui = &mut self.session.automations;
        match tag {
            AutoFetch::List { project, request } => {
                if ui.list.key.as_deref() == Some(&project) {
                    ui.list.land(request, decode("list", result));
                }
            }
            AutoFetch::Detail { id, request } => {
                if ui.detail.key.as_deref() == Some(&id)
                    && ui.detail.land(request, decode("get", result))
                {
                    let detail = ui.detail.data.clone();
                    if let (Some(detail), Some(editor)) = (detail, ui.editor.as_mut())
                        && editor.draft.base.id == id
                    {
                        editor.head(detail);
                    }
                }
            }
            AutoFetch::Runs { id, request } => {
                if ui.runs.key.as_deref() == Some(&id) {
                    ui.runs.land(request, decode("list_runs", result));
                }
            }
            AutoFetch::Steps { run_id, request } => {
                if ui.steps.key.as_deref() == Some(&run_id) {
                    ui.steps.land(request, decode("run_steps", result));
                }
            }
            AutoFetch::Act(act) => self.automation_acted(act, result),
            AutoFetch::Edit(id, edit) => self.automation_edit_replied(id, edit, result),
            AutoFetch::Vault(fetch) => self.secret_replied(fetch, result),
            AutoFetch::SchedulePreview { key } => self.schedule_preview_replied(key, result),
            AutoFetch::Suggest(fetch) => self.suggest_replied(fetch, result),
            AutoFetch::Agents { request } => self.agents_replied(request, result),
        }
    }

    fn automation_acted(&mut self, act: Act, result: Result<Value, HttpError>) {
        if let Act::Decide(run_id, approved) = &act {
            // Only the reply to the decision in flight frees the card.
            if self.session.automations.deciding.as_ref() == Some(&(run_id.clone(), *approved)) {
                self.session.automations.deciding = None;
            }
            match result {
                Err(e) => {
                    let text = message(e);
                    log::warn!("[automations] decide_approval failed: {text}");
                    self.toast_error(&format!("{}: {text}", act.failure()), "");
                    return;
                }
                Ok(decided) => {
                    if decided.as_bool() == Some(false) {
                        self.toasts.push(
                            self.now,
                            ui::overlay::ToastKind::Info,
                            "This run is no longer waiting for approval.",
                            None,
                        );
                    } else if decided.as_bool().is_none() {
                        log::warn!("[automations] decide_approval returned an unexpected shape");
                    }
                }
            }
            // `onDecided`: the steps again, then everything shown.
            if let Some(run_id) = self.session.automations.run_id.clone() {
                self.load_steps(&run_id);
            }
            self.automations_reload();
            return;
        }
        if act == Act::Cancel {
            self.session.automations.cancelling = false;
        } else if self.session.automations.busy.as_ref() == Some(&act) {
            self.session.automations.busy = None;
        }
        match (&act, result) {
            (Act::Seen, Err(e)) => log::warn!("[automations] mark_seen failed: {}", message(e)),
            (Act::Seen, Ok(_)) => {}
            (_, Err(e)) => {
                let text = message(e);
                log::warn!("[automations] {} failed", act.failure());
                self.toast_error(&format!("{}: {text}", act.failure()), "");
            }
            (Act::RunNow, Ok(run)) => match serde_json::from_value::<Run>(run) {
                Ok(run) => {
                    log::info!(
                        "[automations] run now automation={} run={}",
                        run.automation_id,
                        run.id
                    );
                    self.automation_open_run(run.id);
                }
                Err(e) => {
                    self.toast_error(&format!("{}: unexpected reply: {e}", act.failure()), "")
                }
            },
            (Act::Delete, Ok(_)) => {
                log::info!(
                    "[automations] deleted automation={:?}",
                    self.session.automations.detail.key
                );
                self.session.automations.chosen = None;
                self.session.automations.run_id = None;
            }
            (Act::Approve, Ok(_)) => log::info!(
                "[automations] approved automation={:?}",
                self.session.automations.detail.key
            ),
            _ => {}
        }
        if act == Act::Cancel {
            if let Some(id) = self.session.automations.detail.key.clone() {
                self.load_runs(&id);
            }
            return;
        }
        if act != Act::Seen {
            self.automations_reload();
        }
    }

    /// The rail's and the phone drawer's Automations: the active project's tab.
    pub fn open_automations(&mut self) {
        self.leave_ssh_workspace_if_open();
        let Some(id) = self.active_project().map(|p| p.id.clone()) else {
            return;
        };
        self.leave_quick_view("open-automations");
        self.session.workspace
            .step(model::workspace::Event::AddAutomationsTab(id, None));
    }

    // The detail's and the run view's actions.

    pub fn automation_select(&mut self, id: Option<String>) {
        self.session.automations.chosen = id;
        self.session.automations.run_id = None;
    }

    pub fn automation_open_run(&mut self, run_id: String) {
        self.session.automations.inspected = None;
        self.session.automations.output_folded = None;
        self.session.automations.park = None;
        self.session.automations.deciding = None;
        self.session.automations.picks.clear();
        self.session.automations.steps_closed = false;
        self.session.automations.run_id = Some(run_id);
    }

    pub fn automation_close_run(&mut self) {
        self.session.automations.run_id = None;
    }

    fn act(&mut self, act: Act, call: Call) {
        self.session.automations.busy = Some(act.clone());
        self.automation_send(call, AutoFetch::Act(act));
    }

    pub fn automation_set_enabled(&mut self, enabled: bool) {
        if let Some(id) = self.session.automations.detail.key.clone() {
            self.act(Act::Enable, Call::SetEnabled { id, enabled });
        }
    }

    pub fn automation_run_now(&mut self) {
        if let Some(id) = self.session.automations.detail.key.clone() {
            self.act(Act::RunNow, Call::RunNow { id });
        }
    }

    pub fn automation_approve(&mut self) {
        let Some(detail) = self.session.automations.detail.data.as_ref() else {
            return;
        };
        let (id, revision) = (detail.automation.id.clone(), detail.automation.revision);
        self.act(Act::Approve, Call::Approve { id, revision });
    }

    pub fn automation_ask_delete(&mut self) {
        let Some(detail) = self.session.automations.detail.data.as_ref() else {
            return;
        };
        self.session.automations.deleting =
            Some((detail.automation.id.clone(), detail.automation.name.clone()));
        self.overlays.open(DELETE_CONFIRM);
    }

    pub fn automation_cancel_delete(&mut self) {
        self.session.automations.deleting = None;
        self.close(DELETE_CONFIRM);
    }

    pub fn automation_confirm_delete(&mut self) {
        self.close(DELETE_CONFIRM);
        if let Some((id, _)) = self.session.automations.deleting.take() {
            self.act(Act::Delete, Call::Remove { id });
        }
    }

    /// Opens a step, or the trigger, in the run inspector; none closes it.
    pub fn automation_inspect_step(&mut self, id: Option<String>) {
        self.session.automations.inspected = id;
    }

    /// The iteration picker: the loop's steps show iteration `iteration`.
    pub fn automation_pick(&mut self, loop_id: String, iteration: u64) {
        self.session.automations.picks.insert(loop_id, iteration);
    }

    /// The output's fold toggle for the inspected step.
    pub fn automation_toggle_output(&mut self) {
        let ui = &mut self.session.automations;
        ui.output_folded = if ui.output_folded.is_some() && ui.output_folded == ui.inspected {
            None
        } else {
            ui.inspected.clone()
        };
    }

    /// Copy: the inspected step's whole output, built only now.
    pub fn automation_copy_output(&mut self, tx: &mut rune::Tx) {
        let ui = &self.session.automations;
        let (Some(run), Some(id)) = (ui.open_run(), ui.inspected.as_deref()) else {
            return;
        };
        let steps = ui.steps.of(&run.id).map_or(&[][..], Vec::as_slice);
        let overlay = model::automations::run::overlay(run, steps, &ui.picks);
        let Some(text) = overlay
            .rows
            .get(id)
            .and_then(|row| model::automations::inspect::output_text(&row.output))
        else {
            return;
        };
        tx.copy(text);
        self.toasts.push(
            self.now,
            ui::overlay::ToastKind::Success,
            "Output copied",
            None,
        );
    }

    /// The approval card's Approve or Reject, with React's gates: a read-only server, a
    /// decision in flight, and for Approve a message still loading, all refuse.
    pub fn automation_decide(&mut self, approved: bool) {
        if !self.writes_admitted() || self.session.automations.deciding.is_some() {
            return;
        }
        let Some(run) = self.session.automations.open_run() else {
            return;
        };
        let Some((node_id, _)) = model::automations::inspect::park_key(run) else {
            return;
        };
        let message = model::automations::inspect::approval_message(
            run,
            self.session.automations.steps.of(&run.id).map(Vec::as_slice),
        );
        if approved && message.is_none() {
            return;
        }
        let run_id = run.id.clone();
        self.session.automations.deciding = Some((run_id.clone(), approved));
        self.automation_send(
            Call::DecideApproval {
                run_id: run_id.clone(),
                node_id,
                approved,
            },
            AutoFetch::Act(Act::Decide(run_id, approved)),
        );
    }

    /// The approval card's "Try again" after its message failed to load.
    pub fn automation_retry_steps(&mut self) {
        if let Some(run_id) = self.session.automations.run_id.clone() {
            self.load_steps(&run_id);
        }
    }

    pub fn automation_cancel_run(&mut self) {
        let Some(run_id) = self.session.automations.run_id.clone() else {
            return;
        };
        self.session.automations.cancelling = true;
        self.automation_send(Call::CancelRun { run_id }, AutoFetch::Act(Act::Cancel));
    }
}
