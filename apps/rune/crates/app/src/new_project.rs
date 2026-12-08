//! The new project modal's effects (`NewProjectModal`) and the folder picker
//! (`DirectoryPicker`) its Browse button and the project settings Browse open.
//!
//! The desktop app on its own server asks the system folder dialog, as React's Tauri build
//! does; any other link (the web client, or a desktop window on a remote server) browses the
//! server's folders in the picker over `GET /fs/browse`, since the folder must exist there.
//!
//! Create runs `model::new_project::Creation`: make the root, init git when the Advanced
//! switch asked and the folder is still empty, scaffold the template, register the project
//! with its shell and env vars, then mark it a git repo when `.git` is there.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::new_project::{self as np, Answer, Call, Creation, Next, Plan, picker::Picker};
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use rune::TextEdit;
use serde_json::Value;
use ui::overlay::ToastKind;

use crate::State;
use crate::host::Fetch;
use crate::rail::NEW_PROJECT;

/// The picker's overlay key.
pub const PICKER: &str = "directory-picker";
/// How long the picker waits for the agent catalog to name the host's OS (F13).
const CATALOG_WAIT: f64 = 3.0;

/// Whose field a picked folder fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickFor {
    NewProject,
    ProjectSettings,
    /// Import the picked folder straight into this group (`Import project…`).
    GroupImport(String),
}

/// One creation in flight.
#[derive(Debug)]
pub struct Run {
    pub id: u64,
    pub creation: Creation,
    /// The call it waits on (`None` while it waits for `add_project`).
    pub waiting: Option<Call>,
    pub project_id: Option<String>,
    toast: u64,
    /// The request made while no server link existed; sent once one does.
    pub(crate) held: Option<HttpRequest>,
}

#[derive(Debug, Default)]
pub struct NewProjectUi {
    pub advanced: bool,
    /// The Project Template select's pick (`BUILT_IN_TEMPLATES` id).
    pub template: String,
    /// The Default Terminal select's shell name; `None` follows the detected default.
    pub shell: Option<String>,
    pub init_git: bool,
    /// The path the emptiness read last answered for, and whether it was empty.
    pub empty: Option<(String, bool)>,
    /// The path text the form last reacted to.
    pub seen_path: String,
    pub picker: Picker,
    pub pick_for: Option<PickFor>,
    /// When the picker gives up waiting for the catalog.
    pub catalog_deadline: Option<f64>,
    pub runs: Vec<Run>,
    /// Project id → (every importing group, name, folder, answered) for a group import whose
    /// registration or wait for the projects watch is in flight. Several groups can share one
    /// registration, as `inFlight` shares the promise. The flags are `answered` and `listed`.
    pub group_imports: BTreeMap<String, (Vec<String>, String, String, bool, bool)>,
    /// Project id → every importing group for an archived existing project whose restore is in flight.
    pub restore_group_imports: BTreeMap<String, Vec<String>>,
    /// Normalized folder → project id while its first import runs (`inFlight`).
    pub group_import_inflight: BTreeMap<String, String>,
    next_run: u64,
    /// The open effect ran (shells were asked for).
    opened: bool,
}

fn refusal(e: HttpError) -> String {
    match e {
        HttpError::Refused { message, .. } => message,
        other => other.to_string(),
    }
}

/// The fallback shell when detection found none (`navigator.platform`'s).
fn fallback_shell() -> &'static str {
    if client_windows() {
        "powershell"
    } else {
        "bash"
    }
}

/// `navigator.platform.startsWith('Win')`.
pub(crate) fn is_windows_platform(platform: &str) -> bool {
    platform.starts_with("Win")
}

/// Whether the client runs on Windows: the browser's own platform on the web build (the wasm
/// target has no OS of its own), the build's OS on the desktop.
pub(crate) fn client_windows() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.navigator().platform().ok())
            .is_some_and(|p| is_windows_platform(&p))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg!(windows)
    }
}

impl State {
    /// Resets the form for a fresh open (the modal's open effect).
    pub(crate) fn new_project_reset(&mut self) {
        let runs = std::mem::take(&mut self.new_project.runs);
        let next_run = self.new_project.next_run;
        let picker_session = self.new_project.picker.session;
        let group_imports = self.new_project.group_imports.clone();
        let restore_group_imports = self.new_project.restore_group_imports.clone();
        let group_import_inflight = self.new_project.group_import_inflight.clone();
        self.new_project = NewProjectUi {
            runs,
            next_run,
            group_imports,
            restore_group_imports,
            group_import_inflight,
            ..Default::default()
        };
        self.new_project.picker.session = picker_session;
        self.rail.project_path = TextEdit::new("");
        self.rail.project_name = TextEdit::new("");
        self.rail.project_colour = None;
    }

    /// The shell Create submits: the pick, else the detected default's name, else the fallback.
    pub(crate) fn new_project_shell(&self) -> String {
        if let Some(name) = &self.new_project.shell {
            return name.clone();
        }
        let default = self.settings_ui.shells_default.as_deref();
        self.shells()
            .iter()
            .find(|s| Some(s.path.as_str()) == default)
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| fallback_shell().to_owned())
    }

    /// `handleSelectTemplate`: a template's own shell, else back to the default.
    pub(crate) fn pick_template(&mut self, index: usize) {
        let Some(t) = np::templates().get(index) else {
            return;
        };
        self.new_project.template = t.id.clone();
        self.new_project.shell = t.default_shell.clone();
    }

    /// `handlePathChange`, once per text change: the name follows the folder, the git switch
    /// resets, and the folder is read for emptiness.
    pub(crate) fn new_project_tick(&mut self) -> bool {
        if !self.overlays.is_open(NEW_PROJECT) {
            return false;
        }
        if !self.new_project.opened {
            // The open effect: shells feed the Default Terminal select.
            self.new_project.opened = true;
            self.fetch_shells();
        }
        let path = self.rail.project_path.text.clone();
        if path == self.new_project.seen_path {
            return false;
        }
        self.new_project.seen_path = path.clone();
        self.new_project.init_git = false;
        let name = np::derive_name(&path);
        let len = name.len();
        self.rail.project_name = TextEdit::new(&name);
        self.rail.project_name.anchor = len;
        self.rail.project_name.focus = len;
        let trimmed = path.trim().to_owned();
        self.new_project.empty = None;
        if !trimmed.is_empty()
            && let Some(host) = &mut self.host
        {
            host.fetch(
                format!("/fs/ls?path={}", np::encode(&trimmed)),
                Fetch::FolderEmpty(trimmed),
            );
        }
        true
    }

    /// The emptiness read: kept only while the field still holds that path. A missing folder
    /// counts as empty (Create makes it); a read that failed otherwise does not.
    pub(crate) fn folder_emptiness(&mut self, path: String, result: Result<Value, HttpError>) {
        if self.rail.project_path.text.trim() != path {
            return;
        }
        let empty = match result {
            Ok(v) => v.as_array().is_none_or(Vec::is_empty),
            Err(HttpError::Refused { .. }) => true,
            Err(_) => false,
        };
        self.new_project.empty = Some((path, empty));
    }

    /// Whether the folder in the field read empty (the git switch shows).
    pub(crate) fn new_project_folder_empty(&self) -> bool {
        self.new_project
            .empty
            .as_ref()
            .is_some_and(|(p, empty)| *empty && p == self.rail.project_path.text.trim())
    }

    /// Create: closes the modal and starts the run (`handleCreate`).
    pub(crate) fn create_project(&mut self) {
        // A path typed since the last poll still names the project.
        self.new_project_tick();
        let path = self.rail.project_path.text.trim().to_owned();
        let name = self.rail.project_name.text.trim().to_owned();
        if path.is_empty() || name.is_empty() {
            return;
        }
        let ui = &self.new_project;
        let plan = Plan {
            name,
            path,
            color: self
                .rail
                .project_colour
                .unwrap_or_else(|| self.default_project_colour())
                .to_owned(),
            shell: self.new_project_shell(),
            template: if ui.template.is_empty() {
                "empty".into()
            } else {
                ui.template.clone()
            },
            init_git: ui.init_git && self.new_project_folder_empty(),
        };
        let mut creation = Creation::new(plan);
        let toast = self.toasts.push(
            self.now,
            ToastKind::Message,
            creation.loading_message(),
            None,
        );
        self.toasts.stick(toast);
        self.new_project.next_run += 1;
        let id = self.new_project.next_run;
        log::info!("[new-project] run {id}: {}", creation.template().id);
        let next = creation.start();
        self.new_project.runs.push(Run {
            id,
            creation,
            waiting: None,
            project_id: None,
            toast,
            held: None,
        });
        self.close(NEW_PROJECT);
        self.advance_run(id, next);
    }

    /// The app's default project colour (`defaultProjectColor`).
    fn default_project_colour(&self) -> &'static str {
        let chosen = self
            .settings
            .get("defaultProjectColor")
            .as_str()
            .unwrap_or("blue");
        crate::settings_pages::COLOURS
            .iter()
            .copied()
            .find(|c| *c == chosen)
            .unwrap_or("blue")
    }

    fn advance_run(&mut self, id: u64, next: Next) {
        let Some(at) = self.new_project.runs.iter().position(|r| r.id == id) else {
            return;
        };
        match next {
            Next::Http(call) => {
                let request = match &call {
                    Call::Get(path) => HttpRequest {
                        method: Method::Get,
                        path: path.clone(),
                        body: None,
                        command_id: None,
                    },
                    Call::Post(path, body) => HttpRequest {
                        method: Method::Post,
                        path: (*path).to_owned(),
                        body: Some(body.clone()),
                        command_id: Some(self.workspace.ids().next_id()),
                    },
                };
                self.new_project.runs[at].waiting = Some(call);
                match &mut self.host {
                    Some(host) => host.request(request, Fetch::NewProject(id)),
                    None => {
                        log::info!("[new-project] run {id}: held until the server link exists");
                        self.new_project.runs[at].held = Some(request);
                    }
                }
            }
            Next::Register => {
                let run = &mut self.new_project.runs[at];
                run.waiting = None;
                let plan = run.creation.plan.clone();
                let fields = ClientFields {
                    default_shell: Some(plan.shell.clone()),
                    env_vars: run.creation.template().project_env(),
                    ..Default::default()
                };
                let project = crate::ids::uuid();
                run.project_id = Some(project.clone());
                // Remembered first: the watch frame that lists it can land before the reply.
                self.projects_step(ProjectEvent::RememberProjectPrefs(project.clone(), fields));
                self.register_project(&project, &plan.name, &plan.path, &plan.color);
            }
            Next::Done { git_repo } => {
                let run = self.new_project.runs.remove(at);
                if let Some(project) = &run.project_id {
                    if self
                        .projects
                        .store
                        .projects
                        .iter()
                        .any(|p| &p.id == project)
                    {
                        let updates = ProjectUpdates {
                            client: ClientFields {
                                is_git_repo: Some(git_repo),
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        self.projects_step(ProjectEvent::UpdateProject(project.clone(), updates));
                        self.projects_step(ProjectEvent::PersistProjectPrefs);
                    } else {
                        // Not listed yet: the listing picks this up with the shell and env vars.
                        let fields = ClientFields {
                            default_shell: Some(run.creation.plan.shell.clone()),
                            env_vars: run.creation.template().project_env(),
                            is_git_repo: Some(git_repo),
                            ..Default::default()
                        };
                        self.projects_step(ProjectEvent::RememberProjectPrefs(
                            project.clone(),
                            fields,
                        ));
                    }
                }
                self.toasts.dismiss(run.toast);
                self.toasts.push(
                    self.now,
                    ToastKind::Success,
                    run.creation.success_message(),
                    None,
                );
            }
            Next::Failed(message) => {
                let run = self.new_project.runs.remove(at);
                log::warn!("[new-project] run {id} failed");
                self.toasts.dismiss(run.toast);
                self.toast_error(&format!("Setup failed: {message}"), "");
            }
        }
    }

    /// The server link is being replaced: the old server's answers never come, so a run with
    /// a call out to it fails, and a listing in flight shows its error, instead of either
    /// waiting forever. Runs still holding a call (no server yet) send it to the new one.
    pub(crate) fn new_project_link_replaced(&mut self) {
        const SWITCHED: &str = "The server connection changed";
        let stuck: Vec<u64> = self
            .new_project
            .runs
            .iter()
            .filter(|r| r.held.is_none())
            .map(|r| r.id)
            .collect();
        for id in stuck {
            log::info!("[new-project] run {id}: the server changed while it ran");
            self.advance_run(id, Next::Failed(SWITCHED.to_owned()));
        }
        if !self.new_project.group_imports.is_empty()
            || !self.new_project.restore_group_imports.is_empty()
        {
            self.new_project.group_imports.clear();
            self.new_project.restore_group_imports.clear();
            self.new_project.group_import_inflight.clear();
            self.toast_error(
                "Error",
                "The server connection changed before the project import finished.",
            );
        }
        let picker = &mut self.new_project.picker;
        if picker.loading {
            let (session, path) = (picker.session, picker.current.clone());
            picker.listed(session, &path, Err(SWITCHED.to_owned()));
        }
    }

    /// Sends the calls runs held while there was no server link (Create before the setup or
    /// token screen connected).
    pub(crate) fn new_project_flush(&mut self) {
        let Some(host) = &mut self.host else { return };
        for run in &mut self.new_project.runs {
            if let Some(request) = run.held.take() {
                host.request(request, Fetch::NewProject(run.id));
            }
        }
    }

    /// An HTTP answer for run `id`.
    pub(crate) fn new_project_answered(&mut self, id: u64, result: Result<Value, HttpError>) {
        self.answer_run(id, result.map_err(refusal));
    }

    pub(crate) fn answer_run(&mut self, id: u64, answer: Answer) {
        let Some(run) = self.new_project.runs.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let next = run.creation.answer(answer);
        self.advance_run(id, next);
    }

    /// `add_project`'s reply, when a run registered `project`. True when a run took it.
    pub(crate) fn new_project_registered(
        &mut self,
        project: &str,
        result: Result<(), String>,
    ) -> bool {
        let Some(id) = self
            .new_project
            .runs
            .iter()
            .find(|r| r.project_id.as_deref() == Some(project))
            .map(|r| r.id)
        else {
            return false;
        };
        if result.is_err() {
            self.projects_step(ProjectEvent::ForgetProjectPrefs(project.to_owned()));
        }
        self.answer_run(id, result.map(|()| Value::Null));
        true
    }

    // The picker.

    /// Browse: the system dialog on the desktop app's own server, else the server picker.
    pub(crate) fn browse_folder(&mut self, pick_for: PickFor, tx: &mut rune::Tx) {
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .first_run
            .config
            .as_ref()
            .is_some_and(|c| c.host_local.is_some())
        {
            let options = rune::FileDialogOptions {
                title: "Select Project Folder".into(),
                ..Default::default()
            };
            let picked_for = pick_for.clone();
            tx.open_folder(options, move |s: &mut State, answer, _tx| match answer {
                Ok(Some(path)) => s.folder_picked(picked_for.clone(), &path.to_string_lossy()),
                Ok(None) => log::info!("[new-project] folder dialog cancelled"),
                Err(e) => {
                    log::warn!("[new-project] the folder dialog failed: {e}");
                    s.toast_error("Could not open the folder dialog", "");
                }
            });
            return;
        }
        let _ = tx;
        self.open_picker(pick_for);
    }

    /// Opens the server picker; it starts where the host's OS roots its folders.
    pub(crate) fn open_picker(&mut self, pick_for: PickFor) {
        let ui = &mut self.new_project;
        ui.pick_for = Some(pick_for);
        ui.picker.entries.clear();
        ui.picker.error = None;
        ui.picker.current.clear();
        ui.picker.loading = true;
        ui.picker.session += 1;
        self.overlays.open(PICKER);
        if let Some(catalog) = &self.composer.selector.acp_catalog {
            let start = np::picker::initial_path(np::picker::host_os(catalog), client_windows());
            self.folder_picker_load(&start);
            return;
        }
        self.new_project.picker.awaiting_root = true;
        self.new_project.catalog_deadline = Some(self.now + CATALOG_WAIT);
        self.fetch_acp_catalog();
        if self.host.is_none() {
            self.folder_picker_catalog_settled();
        }
    }

    /// The agent catalog answered (or failed): a picker waiting on it starts listing.
    pub(crate) fn folder_picker_catalog_settled(&mut self) {
        if !self.new_project.picker.awaiting_root || !self.overlays.is_open(PICKER) {
            return;
        }
        let os = self
            .composer
            .selector
            .acp_catalog
            .as_ref()
            .and_then(np::picker::host_os)
            .map(str::to_owned);
        let start = np::picker::initial_path(os.as_deref(), client_windows());
        self.folder_picker_load(&start);
    }

    /// The catalog wait's deadline; past it the picker starts at the client platform's root.
    pub(crate) fn folder_picker_tick(&mut self, now: f64) -> Option<f64> {
        let deadline = self.new_project.catalog_deadline?;
        if !self.new_project.picker.awaiting_root || !self.overlays.is_open(PICKER) {
            self.new_project.catalog_deadline = None;
            return None;
        }
        if now < deadline {
            return Some(deadline);
        }
        log::info!(
            "[new-project] the agent catalog did not answer; the picker starts at the client's root"
        );
        self.folder_picker_load(&np::picker::initial_path(None, client_windows()));
        None
    }

    pub(crate) fn folder_picker_load(&mut self, path: &str) {
        self.new_project.catalog_deadline = None;
        let session = self.new_project.picker.load(path);
        match &mut self.host {
            Some(host) => host.fetch(
                format!("/fs/browse?path={}", np::encode(path)),
                Fetch::Browse {
                    session,
                    path: path.to_owned(),
                },
            ),
            None => {
                self.new_project
                    .picker
                    .listed(session, path, Err("No server connection".into()));
            }
        }
    }

    pub(crate) fn folder_picker_listed(
        &mut self,
        session: u64,
        path: &str,
        result: Result<Value, HttpError>,
    ) {
        if !self.overlays.is_open(PICKER) {
            return;
        }
        self.new_project
            .picker
            .listed(session, path, result.map_err(refusal));
    }

    pub(crate) fn folder_picker_up(&mut self) {
        if self.new_project.picker.loading {
            return;
        }
        if let Some(parent) = self.new_project.picker.up() {
            self.folder_picker_load(&parent);
        }
    }

    pub(crate) fn folder_picker_into(&mut self, index: usize) {
        let Some(entry) = self.new_project.picker.entries.get(index) else {
            return;
        };
        let next = self.new_project.picker.into_entry(entry);
        self.folder_picker_load(&next);
    }

    /// Select Current Folder.
    pub(crate) fn folder_picker_select(&mut self) {
        let current = self.new_project.picker.current.clone();
        let pick_for = self.new_project.pick_for.clone();
        self.close(PICKER);
        if let (false, Some(pick_for)) = (current.is_empty(), pick_for) {
            self.folder_picked(pick_for, &current);
        }
    }

    /// The picker closed: drop what it held, so a late listing never lands.
    pub(crate) fn folder_picker_closed(&mut self) {
        let p = &mut self.new_project.picker;
        p.session += 1;
        p.entries.clear();
        p.error = None;
        p.current.clear();
        p.loading = false;
        p.awaiting_root = false;
        self.new_project.catalog_deadline = None;
        self.new_project.pick_for = None;
    }

    /// `addFolderAsProject` for a group's Import project item: reuse (and restore) a project
    /// already registered for the folder, else register it in the default colour. The group
    /// move waits for the host command that makes the project usable.
    pub(crate) fn import_project_into_group(&mut self, group_id: &str, path: &str) {
        let key = model::workspace::normalize_path(path);
        // `inFlight`: a second import of the same folder joins the first registration or
        // restore instead of adding a duplicate project.
        if let Some(project) = self.new_project.group_import_inflight.get(&key).cloned() {
            if let Some((groups, _, _, _, _)) = self.new_project.group_imports.get_mut(&project) {
                groups.push(group_id.to_owned());
            }
            if let Some(groups) = self.new_project.restore_group_imports.get_mut(&project) {
                groups.push(group_id.to_owned());
            }
            return;
        }
        let existing = self
            .projects
            .store
            .projects
            .iter()
            .find(|p| p.path.as_deref().map(model::workspace::normalize_path) == Some(key.clone()))
            .map(|p| (p.id.clone(), p.name.clone(), p.is_archived == Some(true)));
        if let Some((project, name, archived)) = existing {
            if archived {
                log::info!("[projects] restore before group import");
                self.new_project
                    .group_import_inflight
                    .insert(key, project.clone());
                self.new_project
                    .restore_group_imports
                    .entry(project.clone())
                    .or_default()
                    .push(group_id.to_owned());
                self.restore_project(&project);
                return;
            }
            self.group_step(ProjectEvent::MoveProjectToGroup(
                project.clone(),
                Some(group_id.to_owned()),
                None,
            ));
            self.select_project(&project);
            self.toasts.push(
                self.now,
                ToastKind::Message,
                "Project moved",
                Some(&format!(
                    "\"{name}\" was already a project. Moved it to the group."
                )),
            );
            return;
        }
        let name = match np::derive_name(path) {
            n if n.is_empty() => "New Project".to_owned(),
            n => n,
        };
        let color = self.default_project_colour().to_owned();
        let project = crate::ids::uuid();
        log::info!("[projects] import a folder into a group");
        self.new_project
            .group_import_inflight
            .insert(key, project.clone());
        self.new_project.group_imports.insert(
            project.clone(),
            (
                vec![group_id.to_owned()],
                name.clone(),
                path.to_owned(),
                false,
                false,
            ),
        );
        self.register_project(&project, &name, path, &color);
    }

    /// An `add_project` reply for a group import. True when the id was one. React's
    /// `addProject` resolves only once the projects watch lists the registration, so a success
    /// before that frame waits here; failure leaves the groups untouched.
    pub(crate) fn group_import_registered(&mut self, project: &str, ok: bool) -> bool {
        if !self.new_project.group_imports.contains_key(project) {
            return false;
        }
        if !ok {
            self.new_project.group_imports.remove(project);
            self.new_project
                .group_import_inflight
                .retain(|_, id| id != project);
            return true;
        }
        if self.projects.store.projects.iter().any(|p| p.id == project) {
            self.finish_group_import(project);
        } else if let Some((_, _, _, answered, listed)) =
            self.new_project.group_imports.get_mut(project)
        {
            if *listed {
                self.finish_group_import(project);
                return true;
            }
            *answered = true;
        }
        true
    }

    /// The projects watch listed registrations group imports wait on.
    pub(crate) fn group_imports_listed(&mut self) {
        for (project, (_, _, _, _, listed)) in &mut self.new_project.group_imports {
            if self
                .projects
                .store
                .projects
                .iter()
                .any(|p| p.id == *project)
            {
                *listed = true;
            }
        }
        let ready: Vec<String> = self
            .new_project
            .group_imports
            .iter()
            .filter(|(_, (_, _, _, answered, listed))| *answered && *listed)
            .map(|(project, _)| project.clone())
            .collect();
        for project in ready {
            self.finish_group_import(&project);
        }
    }

    /// `addProject` resolved: every joined caller moves the project into its group and reports,
    /// and the folder's git worktrees reconcile once.
    fn finish_group_import(&mut self, project: &str) {
        let Some((groups, name, path, _, _)) = self.new_project.group_imports.remove(project)
        else {
            return;
        };
        self.new_project
            .group_import_inflight
            .retain(|_, id| id != project);
        for group in groups {
            self.group_step(ProjectEvent::MoveProjectToGroup(
                project.to_owned(),
                Some(group),
                None,
            ));
            self.toasts.push(
                self.now,
                ToastKind::Message,
                "Project created",
                Some(&format!("Created project \"{name}\" and added to group.")),
            );
        }
        self.reconcile_worktrees_at(project, path);
    }

    /// A restored existing project can now join the group its import chose.
    pub(crate) fn group_import_restored(&mut self, project: &str) {
        let Some(groups) = self.new_project.restore_group_imports.remove(project) else {
            return;
        };
        self.new_project
            .group_import_inflight
            .retain(|_, id| id != project);
        let name = self
            .project_by_id(project)
            .map_or_else(|| "The project".to_owned(), |p| p.name.clone());
        for group in groups {
            self.group_step(ProjectEvent::MoveProjectToGroup(
                project.to_owned(),
                Some(group),
                None,
            ));
            self.toasts.push(
                self.now,
                ToastKind::Message,
                "Project moved",
                Some(&format!(
                    "\"{name}\" was already a project. Moved it to the group."
                )),
            );
        }
        self.select_project(project);
    }

    /// A failed restore for a group import does not move the project.
    pub(crate) fn group_import_restore_failed(&mut self, project: &str) {
        self.new_project.restore_group_imports.remove(project);
        self.new_project
            .group_import_inflight
            .retain(|_, id| id != project);
    }

    /// A folder came back from the dialog or the picker.
    fn folder_picked(&mut self, pick_for: PickFor, path: &str) {
        match pick_for {
            PickFor::NewProject if self.overlays.is_open(NEW_PROJECT) => {
                let mut edit = TextEdit::new(path);
                edit.anchor = path.len();
                edit.focus = path.len();
                self.rail.project_path = edit;
            }
            PickFor::ProjectSettings if self.overlays.is_open(crate::project_settings::PROJECT) => {
                self.project_ui.path = TextEdit::new(path);
            }
            PickFor::GroupImport(group) => self.import_project_into_group(&group, path),
            _ => log::info!("[new-project] a picked folder found its form closed"),
        }
    }
}
