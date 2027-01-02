//! Worktree creation (`NewWorktreeModal.tsx`, `worktree-progress-store.ts`,
//! `worktree-reconciler.ts`): the New Worktree dialog's state, its `/worktree/*` routes and the
//! progress ops `WorktreeCreationCard` draws. The rules are `model::worktrees`; the dialog is
//! `worktrees_view`.
//!
//! Create streams `POST /worktree/create` (`streamProgress`, NDJSON): each git line feeds the
//! op, the `result` frame settles it. Success re-lists the project's worktrees (the only
//! writer of `project.worktrees`), links the project's symlink directories, opens a terminal in
//! the new worktree and closes the dialog. Switching is `worktree_switcher`.

use std::collections::{BTreeMap, BTreeSet};

use client::http::{HttpError, HttpRequest, Method};
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, Project, ProjectUpdates};
use model::worktrees::{self as wt, Branch, BranchType, Form, Frame, Listed, Op};
use rune::TextEdit;
use serde_json::{Value, json};
use ui::overlay::ToastKind;

use crate::State;
use crate::host::Fetch;

/// The overlay key of the New Worktree dialog.
pub const NEW_WORKTREE: &str = "new-worktree";

/// Appended to the create toast when the project switched away before creation finished, so
/// the notice rides the same toast instead of hiding a warning behind a second one.
const TERMINAL_NOT_OPENED: &str = " Terminal not opened: no active pane to open a terminal in. Switch to a workspace pane first.";

/// What a `/worktree/*` reply is for.
#[derive(Clone, Debug, PartialEq)]
pub enum WorktreeFetch {
    /// `GET /worktree/branches` for one opening of the dialog.
    Branches { project: String, request: u64, root: String },
    /// The streamed `POST /worktree/create` of a progress op.
    Create { progress: String },
    /// `POST /worktree/create-symlinks` after the dialog's create; the terminal opens after it.
    Symlinks { name: String, branch: String, project: String, path: String, warning: Option<String> },
    /// `POST /worktree/list` re-listing a project's worktrees; only the latest read applies.
    List { project: String, root: String, request: u64 },
    /// `/worktree/resolve-base-branch` for a launcher's New worktree.
    BaseInfo { project: String },
    /// `/worktree/branches` for a launcher's base picker.
    LaunchBranches { project: String },
    /// `/worktree/copy-include-files` into a launch's new worktree.
    Include { progress: String },
    /// `/worktree/remove` of a called-off launch's new worktree.
    Remove { project: String, path: String },
    /// `/worktree/create-symlinks` after the switcher's create (non-blocking).
    SwitcherSymlinks,
    /// `/worktree/create-symlinks` for a worktree the reconciler listed (best-effort).
    ReconcilerSymlinks,
    /// `/worktree/resolve-base-branch` for a GitHub Start working's new worktree.
    HandoffBase,
}

/// The error a request with no host link settles with.
pub const NOT_CONNECTED: &str = "Not connected to the host";

/// The dialog's create in flight: what its result needs, kept apart from the dialog so it
/// still lands after the dialog closed or moved to another project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogCreate {
    pub progress: String,
    pub project: String,
    /// The symlink directories checked when Create was pressed.
    pub symlinks: Vec<String>,
    /// The repository the create was sent for: the symlinks come from it.
    pub root: String,
}

/// The New Worktree dialog.
#[derive(Default)]
pub struct Dialog {
    pub project: String,
    pub name: TextEdit,
    pub branch_type: BranchType,
    pub selected_branch: String,
    pub new_branch: TextEdit,
    pub start_ref: TextEdit,
    pub search: TextEdit,
    pub branches: Vec<Branch>,
    pub branches_loading: bool,
    /// The branch read failed (not an empty list).
    pub branches_failed: bool,
    /// The branch read this opening waits for.
    pub branches_request: u64,
    pub show_remote: bool,
    pub show_advanced: bool,
    pub show_symlinks: bool,
    pub symlinks: BTreeSet<String>,
    /// The create in flight this dialog shows, by progress id.
    pub creating: Option<String>,
    pub error: Option<String>,
}

impl Dialog {
    pub fn form(&self) -> Form {
        Form {
            branch_type: self.branch_type,
            selected_branch: self.selected_branch.clone(),
            new_branch_name: self.new_branch.text.clone(),
            start_ref: self.start_ref.text.clone(),
            worktree_name: self.name.text.clone(),
        }
    }
}

#[derive(Default)]
pub struct WorktreesUi {
    pub dialog: Option<Dialog>,
    /// The progress ops by id (`useWorktreeProgressStore.ops`).
    pub ops: BTreeMap<String, Op>,
    /// The cards a reader collapsed, by progress id (absent is open).
    pub collapsed: BTreeSet<String>,
    /// The last branch read's number.
    pub branch_reads: u64,
    /// The last worktree listing's number.
    pub list_seq: u64,
    /// The latest worktree listing per project.
    pub list_reads: BTreeMap<String, u64>,
    /// The dialog's create in flight.
    pub dialog_create: Option<DialogCreate>,
    /// Launch creates called off before their reply, with their project and repository.
    pub abandoned: BTreeMap<String, (String, String)>,
    /// A launcher's failed worktree create, by project: its card shows the error until the
    /// next launch.
    pub failed_launch: BTreeMap<String, String>,
    /// Every `/worktree/*` request sent, for the tests.
    #[cfg(test)]
    pub sent: Vec<HttpRequest>,
    /// Tests stand in for a host link unless this says it is down.
    #[cfg(test)]
    pub offline: bool,
    /// Each launcher's Workspace pick, by project.
    pub picks: crate::worktree_launch::Picks,
    /// Empty chats' working-copy picks, by session (`useChatStartPickStore`).
    pub start_picks: crate::chat_start_pick::StartPicks,
    /// A launch's worktree being made.
    pub launch: Option<crate::worktree_launch::LaunchCreate>,
    /// The progress card a chat launched into a new worktree shows, by session.
    pub session_cards: BTreeMap<String, String>,
    /// The Rail worktree switcher.
    pub switcher: crate::worktree_switcher::Switcher,
    /// Launchers waiting for their agent's saved picks to restore the worktree choice: project
    /// to config.
    pub restore_waiting: BTreeMap<String, String>,
    /// Empty chats whose first send makes a worktree and waits for their project's branch
    /// list, by session, with what the Send captured.
    pub start_waiting: BTreeMap<String, crate::chat_start_pick::StartWaiting>,
    /// The empty chat whose waiting send is running again: it does not wait twice.
    pub start_resuming: Option<String>,
    /// The active project's re-list clock (`useWorktreeReconciler`).
    pub reconciler: Reconciler,
}

/// `useWorktreeReconciler`: React re-lists the active project's worktrees when the Rail mounts
/// and when the project changes, then every [`RECONCILE_EVERY_SECS`]. Here the clock is the
/// project on screen and the poll's time.
#[derive(Default)]
pub struct Reconciler {
    /// The project the clock runs for.
    project: Option<String>,
    /// When it lists again.
    due: Option<f64>,
}

/// `RECONCILE_INTERVAL_MS`: the hook's re-list period.
pub const RECONCILE_EVERY_SECS: f64 = 60.0;

fn epoch_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_millis() as f64)
    }
}

/// The host's message for a failed route.
pub(crate) fn reason(error: &HttpError) -> String {
    match error {
        HttpError::Refused { message, .. } => message.clone(),
        HttpError::Network(detail) => detail.clone(),
        HttpError::InProgress => "The first run of this create is still going".into(),
    }
}

pub(crate) fn error_code(error: &HttpError) -> &str {
    match error {
        HttpError::Refused { code, .. } => code,
        HttpError::Network(_) => "NETWORK_ERROR",
        HttpError::InProgress => "IN_PROGRESS",
    }
}

impl State {
    pub(crate) fn project_by_id(&self, id: &str) -> Option<&Project> {
        self.session.projects.store.projects.iter().find(|p| p.id == id)
    }

    /// The New Worktree dialog for `project` (the rail's New worktree, the `worktreeCreate`
    /// key): the form reset, the project's symlink directories checked and its branches read.
    pub(crate) fn open_new_worktree(&mut self, project: &str) {
        let Some(p) = self.project_by_id(project).cloned() else {
            return;
        };
        // The project's create still running keeps its dialog: reopening shows it.
        if self.session.worktrees.dialog.as_ref().is_some_and(|d| d.creating.is_some() && d.project == project) {
            self.overlays.open(NEW_WORKTREE);
            return;
        }
        // Another project's dialog opens reset (`NewWorktreeModal` resets on open); a create
        // still running settles in the background, holding the operation lock until it does.
        let dialog = Dialog {
            project: p.id.clone(),
            symlinks: p.client.symlink_dirs.iter().flatten().cloned().collect(),
            branches_loading: p.path.is_some(),
            ..Dialog::default()
        };
        self.session.worktrees.dialog = Some(dialog);
        self.overlays.open(NEW_WORKTREE);
        if p.path.is_some() {
            self.fetch_dialog_branches();
            self.reconcile_worktrees(&p.id);
        }
    }

    /// Reads the dialog project's branches (again, after a failed read).
    pub(crate) fn fetch_dialog_branches(&mut self) {
        self.session.worktrees.branch_reads += 1;
        let request = self.session.worktrees.branch_reads;
        let Some(d) = &mut self.session.worktrees.dialog else { return };
        let Some(path) = self.session.projects.store.projects.iter().find(|p| p.id == d.project).and_then(|p| p.path.clone()) else { return };
        d.branches_request = request;
        d.branches_loading = true;
        d.branches_failed = false;
        let project = d.project.clone();
        let http = HttpRequest::get(&format!("/worktree/branches?projectPath={}", ui::composer::encode_query(&path)));
        self.worktree_request(http, WorktreeFetch::Branches { project, request, root: path });
    }

    /// The `worktreeCreate` key: the dialog for the active project when it is a git repo.
    pub(crate) fn worktree_create_shortcut(&mut self) {
        let Some(p) = self.active_project() else {
            return;
        };
        if p.client.is_git_repo == Some(true) {
            let id = p.id.clone();
            self.open_new_worktree(&id);
        }
    }

    pub(crate) fn close_new_worktree(&mut self) {
        self.overlays.close(NEW_WORKTREE);
        self.session.worktrees.dialog = None;
    }

    pub(crate) fn worktree_request(&mut self, request: HttpRequest, tag: WorktreeFetch) {
        self.worktree_send(request, tag, false);
    }

    /// A streamed `/worktree/create`.
    pub(crate) fn worktree_stream(&mut self, request: HttpRequest, tag: WorktreeFetch) {
        self.worktree_send(request, tag, true);
    }

    /// Sends a `/worktree/*` request; with no host link it fails at once, so nothing waits on a
    /// reply that never comes.
    fn worktree_send(&mut self, request: HttpRequest, tag: WorktreeFetch, stream: bool) {
        #[cfg(test)]
        self.session.worktrees.sent.push(request.clone());
        if let Some(host) = &mut self.session.host {
            if stream {
                host.stream(request, Fetch::Worktree(tag));
            } else {
                host.request(request, Fetch::Worktree(tag));
            }
            return;
        }
        #[cfg(test)]
        if !self.session.worktrees.offline {
            return;
        }
        log::warn!("[worktree] no host link; {} fails", request.path);
        self.worktree_replied(tag, Err(HttpError::Network(NOT_CONNECTED.into())));
    }

    /// `reconcileProjectWorktrees`: re-list `project`'s worktrees from git.
    pub(crate) fn reconcile_worktrees(&mut self, project: &str) {
        let Some(root) = self.project_by_id(project).and_then(|p| p.path.clone()) else {
            return;
        };
        self.reconcile_worktrees_at(project, root);
    }

    /// The host renamed a worktree's branch, for this client or another: the listed worktree
    /// has the new name now, not at the next listing.
    pub(crate) fn worktree_branch_renamed(&mut self, renamed: &Value) {
        let (Some(path), Some(branch)) = (renamed["worktreePath"].as_str(), renamed["newBranch"].as_str()) else {
            return;
        };
        let key = model::workspace::normalize_path(path);
        let mut updates = Vec::new();
        for project in &self.session.projects.store.projects {
            let mut worktrees = project.client.worktrees.clone().unwrap_or_default();
            let mut changed = false;
            for worktree in worktrees.iter_mut().filter(|w| w.branch != branch && model::workspace::normalize_path(&w.path) == key) {
                worktree.branch = branch.to_owned();
                changed = true;
            }
            if changed {
                updates.push((project.id.clone(), worktrees));
            }
        }
        for (project, worktrees) in updates {
            log::info!("[worktree] a worktree branch of project {project} was renamed");
            self.update_client(&project, ClientFields { worktrees: Some(worktrees), ..ClientFields::default() });
        }
    }

    /// `reconcileWorktreeOwnerOf`: after a branch switch in `cwd`, re-list the worktrees of the
    /// project that lists it, so its chip and chats show the new branch now.
    pub(crate) fn reconcile_worktree_owner_of(&mut self, cwd: &str) {
        let key = model::workspace::normalize_path(cwd);
        let lists = |p: &&Project| p.client.worktrees.as_deref().is_some_and(|ws| ws.iter().any(|w| model::workspace::normalize_path(&w.path) == key));
        let Some(owner) = self.session.projects.store.projects.iter().find(lists).map(|p| p.id.clone()) else {
            return;
        };
        log::info!("[worktree-reconciler] branch switch in a worktree of project {owner}: reconcile worktrees");
        self.reconcile_worktrees(&owner);
    }

    /// `useWorktreeReconciler`: re-list the active project's worktrees when it comes on screen
    /// (the hook's mount and project change) and every `RECONCILE_EVERY_SECS` after, so a
    /// worktree made outside the app (`git worktree add`) shows up without a worktree action.
    /// Returns when it lists next.
    pub(crate) fn worktree_reconcile_tick(&mut self, now: f64) -> Option<f64> {
        if self.session.status != client::link::Status::Live {
            return None;
        }
        let Some(project) = self.active_project().map(|p| p.id.clone()) else {
            return None;
        };
        if self.session.worktrees.reconciler.project.as_deref() != Some(project.as_str()) {
            log::debug!("[worktree-reconciler] project on screen: re-list its worktrees");
            self.session.worktrees.reconciler.project = Some(project.clone());
            self.session.worktrees.reconciler.due = Some(now + RECONCILE_EVERY_SECS);
            self.reconcile_worktrees(&project);
            return self.session.worktrees.reconciler.due;
        }
        if self.session.worktrees.reconciler.due.is_some_and(|due| due <= now) {
            log::debug!("[worktree-reconciler] minute up: re-list the active project's worktrees");
            self.session.worktrees.reconciler.due = Some(now + RECONCILE_EVERY_SECS);
            self.reconcile_worktrees(&project);
        }
        self.session.worktrees.reconciler.due
    }

    /// `reconcileProjectWorktrees` when the caller already holds the root, as a group import does
    /// before the projects watch has listed the registration.
    pub(crate) fn reconcile_worktrees_at(&mut self, project: &str, root: String) {
        self.session.worktrees.list_seq += 1;
        let request = self.session.worktrees.list_seq;
        self.session.worktrees.list_reads.insert(project.to_owned(), request);
        let http = HttpRequest {
            method: Method::Post,
            path: "/worktree/list".into(),
            body: Some(json!({ "projectPath": root })),
            command_id: None,
        };
        self.worktree_request(http, WorktreeFetch::List { project: project.to_owned(), root, request });
    }

    /// The name follows the branch while it is empty (`NewWorktreeModal`'s auto-fill effect).
    pub(crate) fn worktree_autoname(&mut self) -> bool {
        let Some(d) = &mut self.session.worktrees.dialog else {
            return false;
        };
        match d.form().auto_name() {
            Some(name) if name != d.name.text => {
                d.name.replace_text(&name);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn worktree_pick_branch(&mut self, name: String) {
        if let Some(d) = &mut self.session.worktrees.dialog {
            d.selected_branch = name;
        }
    }

    pub(crate) fn worktree_dialog(&mut self, edit: impl FnOnce(&mut Dialog)) {
        if let Some(d) = &mut self.session.worktrees.dialog {
            edit(d);
        }
    }

    /// Create & open: validate, then stream the create with a live progress op.
    pub(crate) fn create_worktree(&mut self) {
        let locked = self.session.projects.store.is_worktree_operation_locked;
        let Some(d) = &self.session.worktrees.dialog else {
            return;
        };
        if d.creating.is_some() || d.name.text.trim().is_empty() {
            return;
        }
        let Some(project) = self.project_by_id(&d.project).cloned() else {
            return;
        };
        let form = d.form();
        let symlinks: Vec<String> = d.symlinks.iter().cloned().collect();
        if let Some(error) = form.validate(&project, locked) {
            self.worktree_dialog(|d| d.error = Some(error));
            return;
        }
        let request = form.request(project.path.as_deref().unwrap_or_default());
        let progress = crate::ids::uuid();
        self.session.worktrees.ops.insert(progress.clone(), Op::begin(Some(request.branch.clone())));
        self.session.worktrees.dialog_create =
            Some(DialogCreate { progress: progress.clone(), project: project.id.clone(), symlinks, root: request.project_path.clone() });
        self.worktree_dialog(|d| {
            d.creating = Some(progress.clone());
            d.error = None;
        });
        self.projects_step(ProjectEvent::SetWorktreeOperationLock(true));
        let http = HttpRequest {
            method: Method::Post,
            path: "/worktree/create".into(),
            body: Some(request.body(&progress)),
            command_id: Some(crate::ids::uuid()),
        };
        log::info!("[worktree] create start (new branch: {})", request.is_new_branch);
        self.worktree_stream(http, WorktreeFetch::Create { progress });
    }

    /// One streamed frame of a create.
    pub(crate) fn worktree_frame(&mut self, tag: &WorktreeFetch, frame: &Value) {
        let WorktreeFetch::Create { progress } = tag else {
            return;
        };
        let Some(op) = self.session.worktrees.ops.get_mut(progress) else {
            return;
        };
        match Frame::of(frame) {
            Some(Frame::Preparing) => op.handle_line("preparing"),
            Some(Frame::Progress(line)) => op.handle_line(&line),
            _ => {}
        }
    }

    pub(crate) fn worktree_replied(&mut self, tag: WorktreeFetch, result: Result<Value, HttpError>) {
        match tag {
            WorktreeFetch::Branches { project, request, root } => {
                // A reply for a folder the project no longer has is dropped.
                if self.project_by_id(&project).and_then(|p| p.path.as_deref()) == Some(root.as_str()) {
                    self.worktree_branches(&project, request, result);
                }
            }
            WorktreeFetch::Create { progress } => self.worktree_created(&progress, result),
            WorktreeFetch::Symlinks { name, branch, project, path, warning } => {
                let (kind, title, mut detail) = self.worktree_symlinked(&name, &branch, warning.as_deref(), result);
                if !self.open_worktree_terminal(&project, path) {
                    detail.push_str(TERMINAL_NOT_OPENED);
                }
                self.toasts.push(self.now, kind, title, Some(&detail));
            }
            WorktreeFetch::List { project, root, request } => {
                if self.session.worktrees.list_reads.get(&project) == Some(&request) {
                    self.worktrees_listed(&project, &root, result);
                }
            }
            WorktreeFetch::BaseInfo { project } => self.base_info_replied(&project, result),
            WorktreeFetch::LaunchBranches { project } => self.launch_branches_replied(&project, result),
            WorktreeFetch::Include { progress } => self.launch_include_copied(&progress, result),
            WorktreeFetch::Remove { project, path } => self.launch_worktree_removed(&project, &path, result),
            WorktreeFetch::SwitcherSymlinks => self.switcher_symlinked(result),
            WorktreeFetch::ReconcilerSymlinks => {
                // Best-effort, as the React reconciler's `ensureSymlinks` calls are.
                if let Err(e) = &result {
                    log::debug!("[worktree-reconciler] symlink setup failed code={}", error_code(e));
                }
            }
            WorktreeFetch::HandoffBase => self.github_handoff_base(result),
        }
    }

    fn worktree_branches(&mut self, project: &str, request: u64, result: Result<Value, HttpError>) {
        let Some(d) = self.session.worktrees.dialog.as_mut().filter(|d| d.project == project && d.branches_request == request) else {
            return;
        };
        d.branches_loading = false;
        match result.and_then(|v| client::http::decode::<Vec<Branch>>(v)) {
            Ok(branches) => {
                d.branches = branches;
                d.branches_failed = false;
            }
            Err(_) => {
                d.branches = Vec::new();
                d.branches_failed = true;
            }
        }
    }

    fn worktree_created(&mut self, progress: &str, result: Result<Value, HttpError>) {
        if self.is_switcher_progress(progress) {
            return self.switcher_created(result);
        }
        if self.is_launch_progress(progress) {
            return self.launch_created_worktree(result);
        }
        if let Some((project, root)) = self.session.worktrees.abandoned.remove(progress) {
            // A called-off launch's worktree landed after all: it goes (`removeLaunchWorktree`).
            return match result.and_then(|v| client::http::decode::<Listed>(v)) {
                Ok(created) => self.remove_launch_worktree(&project, &root, &created.path),
                Err(_) => self.reconcile_worktrees(&project),
            };
        }
        let created = result.and_then(|v| client::http::decode::<Listed>(v));
        self.session.worktrees.ops.remove(progress);
        self.session.worktrees.collapsed.remove(progress);
        // Only the dialog's create holds the lock; any other reply leaves it.
        let Some(job) = self.session.worktrees.dialog_create.take_if(|c| c.progress == progress) else {
            return;
        };
        self.projects_step(ProjectEvent::SetWorktreeOperationLock(false));
        // The dialog may have closed, or opened for another project, while git ran.
        let shown = match self.session.worktrees.dialog.as_mut().filter(|d| d.creating.as_deref() == Some(progress)) {
            Some(d) => {
                d.creating = None;
                true
            }
            None => false,
        };
        let created = match created {
            Ok(created) => created,
            Err(e) => {
                log::warn!("[worktree] create failed code={}", error_code(&e));
                let why = reason(&e);
                if shown {
                    self.worktree_dialog(|d| d.error = Some(why.clone()));
                }
                self.toast_error("Failed to create worktree", &why);
                // git may have made the checkout before the reply was lost: list what exists.
                self.reconcile_worktrees(&job.project);
                return;
            }
        };
        let DialogCreate { project, symlinks, root, .. } = job;
        log::info!("[worktree] create ok");
        self.reconcile_worktrees(&project);
        if shown {
            self.close_new_worktree();
        }
        if symlinks.is_empty() {
            let (kind, title, mut detail) = match &created.warning {
                Some(warning) => (
                    ToastKind::Warning,
                    "Worktree created with warnings",
                    format!("\"{}\" created successfully on branch \"{}\". {warning}", created.name, created.branch),
                ),
                None => (
                    ToastKind::Info,
                    "Worktree created",
                    format!("\"{}\" created successfully on branch \"{}\".", created.name, created.branch),
                ),
            };
            if !self.open_worktree_terminal(&project, created.path) {
                detail.push_str(TERMINAL_NOT_OPENED);
            }
            self.toasts.push(self.now, kind, title, Some(&detail));
            return;
        }
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/create-symlinks".into(),
            body: Some(json!({ "projectPath": root, "worktreePath": created.path, "symlinkDirs": symlinks })),
            command_id: None,
        };
        // The terminal waits for the links, so its shell starts with them in place.
        let tag = WorktreeFetch::Symlinks { name: created.name, branch: created.branch, project, path: created.path, warning: created.warning };
        self.worktree_request(request, tag);
    }

    /// Opens a terminal in a new worktree when its project is on screen. Returns whether one
    /// opened; the caller folds the not-opened notice into its own toast so a warning is not
    /// hidden behind a second toast in the collapsed stack.
    fn open_worktree_terminal(&mut self, project: &str, path: String) -> bool {
        if self.active_project().map(|p| p.id.as_str()) == Some(project) {
            self.spawn_terminal_in(None, Some(path));
            true
        } else {
            false
        }
    }

    fn worktree_symlinked(&mut self, name: &str, branch: &str, warning: Option<&str>, result: Result<Value, HttpError>) -> (ToastKind, &'static str, String) {
        if let Err(e) = &result {
            log::warn!("[worktree] symlink setup failed code={}", error_code(e));
        }
        let statuses: Option<Vec<String>> = result.ok().and_then(|v| {
            v.as_array().map(|rows| {
                rows.iter()
                    .map(|r| r.get("status").and_then(Value::as_str).unwrap_or_default().to_owned())
                    .collect()
            })
        });
        let (title, detail) = match statuses {
            Some(statuses) => {
                let count = |s: &str| statuses.iter().filter(|x| *x == s).count();
                let (created, skipped, failed) = (count("created"), count("skipped"), count("failed"));
                if failed > 0 {
                    log::warn!("[worktree] symlink setup partial: failed={failed} skipped={skipped}");
                    (
                        "Worktree created with symlink warnings",
                        format!("{created} symlink(s) created, {skipped} skipped, {failed} failed."),
                    )
                } else {
                    ("Worktree created", format!("\"{name}\" created on branch \"{branch}\" with {created} symlink(s)."))
                }
            }
            None => ("Worktree created", format!("\"{name}\" created on branch \"{branch}\". Symlink setup had issues.")),
        };
        match warning {
            Some(warning) => (ToastKind::Warning, "Worktree created with warnings", format!("{detail} {warning}")),
            None => (ToastKind::Info, title, detail),
        }
    }

    /// The switcher's symlink setup: non-blocking (the worktree exists), but a failed request
    /// or folder is said.
    fn switcher_symlinked(&mut self, result: Result<Value, HttpError>) {
        let failed = match &result {
            Err(e) => {
                log::warn!("[workspace-switcher] symlink setup failed code={}", error_code(e));
                None
            }
            Ok(v) => Some(v.as_array().map_or(0, |rows| rows.iter().filter(|r| r.get("status").and_then(Value::as_str) == Some("failed")).count())),
        };
        let detail = match failed {
            Some(0) => return,
            Some(n) => format!("{n} symlink(s) failed."),
            None => "Symlink setup had issues.".to_owned(),
        };
        self.toasts.push(self.now, ToastKind::Info, "Worktree created with symlink warnings", Some(&detail));
    }

    /// Merge a listing into the project's worktrees (a failed listing leaves them).
    fn worktrees_listed(&mut self, project: &str, root: &str, result: Result<Value, HttpError>) {
        let Some(p) = self.project_by_id(project) else {
            return;
        };
        if p.path.as_deref().map(model::workspace::normalize_path) != Some(model::workspace::normalize_path(root)) {
            return;
        }
        let listed = match result.and_then(|v| client::http::decode::<Vec<Listed>>(v)) {
            Ok(listed) => listed,
            Err(e) => {
                let c = error_code(&e);
                log::debug!("[worktree-reconciler] list failed code={c}");
                if (c == "NOT_A_GIT_REPO" || c == "GIT_NOT_FOUND") && p.client.is_git_repo != Some(false) {
                    self.update_client(project, ClientFields { is_git_repo: Some(false), ..ClientFields::default() });
                }
                return;
            }
        };
        let stored = p.client.worktrees.clone().unwrap_or_default();
        let merged = wt::merge_worktrees(&stored, &listed, root, &model::snapshots::iso(epoch_ms()));
        // Only a repository has a listing: `git init` can have come after the last look, and one
        // without a commit has no branch that would say so.
        let is_git_repo = (p.client.is_git_repo != Some(true)).then_some(true);
        let worktrees = (merged != stored).then_some(merged);
        if is_git_repo.is_some() || worktrees.is_some() {
            self.update_client(project, ClientFields { is_git_repo, worktrees, ..ClientFields::default() });
        }
        self.settle_pending_pick(project);
        self.reconciler_symlinks(project, root);
    }

    /// `useWorktreeReconciler`'s `ensureSymlinks`: a worktree made outside Troupe (`git worktree
    /// add`) gets the project's `symlinkDirs` on the next reconcile. Best-effort, as in React.
    fn reconciler_symlinks(&mut self, project: &str, root: &str) {
        let Some(p) = self.project_by_id(project) else {
            return;
        };
        let dirs = p.client.symlink_dirs.clone().unwrap_or_default();
        if p.client.is_git_repo != Some(true) || dirs.is_empty() {
            return;
        }
        let paths: Vec<String> = p.client.worktrees.clone().unwrap_or_default().into_iter().map(|w| w.path).collect();
        for path in paths {
            let request = HttpRequest {
                method: Method::Post,
                path: "/worktree/create-symlinks".into(),
                body: Some(json!({ "projectPath": root, "worktreePath": path, "symlinkDirs": dirs.clone() })),
                command_id: None,
            };
            self.worktree_request(request, WorktreeFetch::ReconcilerSymlinks);
        }
    }

    fn update_client(&mut self, project: &str, client: ClientFields) {
        self.projects_step(ProjectEvent::UpdateProject(
            project.to_owned(),
            ProjectUpdates { client, ..ProjectUpdates::default() },
        ));
    }

    /// Open or collapse a progress card.
    pub(crate) fn toggle_worktree_card(&mut self, progress: &str) {
        if !self.session.worktrees.collapsed.remove(progress) {
            self.session.worktrees.collapsed.insert(progress.to_owned());
        }
    }
}
