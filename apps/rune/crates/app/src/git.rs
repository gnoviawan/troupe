//! The git driver: runs `model::git`'s calls on the server's `/git/*` routes, keeps the
//! active project's working copy fresh (on project change and every 30 s, as
//! `git-status-sources.ts` polls), copies its branch into the project (`useProjectGitBranch`),
//! and holds the panel's own state: the commit fields, the busy flags, the dialogs' input
//! and what each action does when its task settles (`use-git-actions.ts`).

use std::collections::{HashMap, HashSet};

use client::http::{HttpError, HttpRequest, Method};
use model::git::{self, Effect, Event, Failure, Outcome, TaskId};
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use model::workspace::{Tab, normalize_path};
use rune::TextEdit;
use rune_kit::diff::{Annotation, DiffMode, DiffState};
use ui::git::hunk::{self, HunkAction};
use ui::overlay::ToastKind;

use crate::State;

/// `GIT_STATUS_POLL_INTERVAL_MS`, in seconds.
const POLL_SECS: f64 = 30.0;

pub const BRANCH_MENU: &str = "git-branch-menu";
pub const CREATE_BRANCH: &str = "git-create-branch";
pub const SWITCH_BRANCH: &str = "git-switch-branch";
pub const STASH_MENU: &str = "git-stash-menu";
/// The Git tab's own branch and stash menus: apart from the side panel's, so each anchors to
/// and returns focus to the trigger that opened it.
pub const TAB_BRANCH_MENU: &str = "git-tab-branch-menu";
pub const TAB_STASH_MENU: &str = "git-tab-stash-menu";
pub const STASH_DIALOG: &str = "git-stash-dialog";
pub const DISCARD_CONFIRM: &str = "git-discard-confirm";
pub const AMEND_CONFIRM: &str = "git-amend-confirm";
/// The phone commit box's "More actions" menu (Publish branch) before an upstream exists.
pub const PUSH_MENU: &str = "git-push-menu";
/// The phone's Git changes sheet (`MobileWorkspaceShell`'s git sheet).
pub const GIT_SHEET: &str = "git-sheet";

/// What to do when an action's task settles.
#[derive(Clone, Debug)]
enum Then {
    /// A success toast (none for `None`) or `"{fail}: {error}"`.
    Toast {
        ok: Option<String>,
        fail: &'static str,
    },
    /// A stash apply, pop or drop: on failure the stash list is read again, since a lost
    /// reply may hide a drop that landed and shifted every index.
    Stash {
        cwd: String,
        ok: String,
        fail: &'static str,
    },
    Commit {
        amend: bool,
        cwd: String,
    },
    Push,
    /// A discard of files; on success the selection of the surface it came from clears.
    Discard {
        paths: Vec<String>,
        surface: Option<String>,
    },
    /// A stage or unstage of files (`runStage`, `runUnstage`): on success the selection of
    /// the surface it came from clears, as `use-git-actions` does after the write lands.
    Index {
        fail: &'static str,
        surface: Option<String>,
    },
    /// A chat's Changes panel's Discard all.
    ChatDiscard {
        session: String,
        cwd: String,
        root: String,
    },
    /// The diff read for this key ended.
    Diff(String),
    /// `handleExecuteSwitchBranch('stash')`: stash, then switch, then pop.
    StashThenSwitch {
        cwd: String,
        name: String,
    },
    SwitchThenPop {
        cwd: String,
        name: String,
    },
    Pop {
        name: String,
    },
    /// A staged diff read for the commit message generation started under this token.
    Generate {
        token: u64,
        cwd: String,
        path: String,
    },
}

/// A working-tree diff open in a tab or the phone sheet. `hunks` is captured with `text`:
/// a press sends the patch of the hunk as it was shown then, never a rebuilt one.
pub struct WorkingDiffView {
    pub text: String,
    pub view: DiffState,
    pub hunks: Vec<HunkAction>,
}

impl WorkingDiffView {
    fn new(text: String, path: &str, mode: DiffMode) -> WorkingDiffView {
        let files = rune_kit::diff::parse(&text);
        let hunks = hunk::actions(&text, &files, path);
        let mut view = DiffState::new(files);
        view.set_mode(mode);
        view.set_annotations(
            hunks
                .iter()
                .enumerate()
                .map(|(i, action)| {
                    Annotation::new(action.file, action.at, format!("hunk-action-{i}"))
                })
                .collect(),
        );
        WorkingDiffView { text, view, hunks }
    }

    pub(crate) fn empty() -> WorkingDiffView {
        WorkingDiffView::new(String::new(), "", DiffMode::Unified)
    }
}

#[derive(Default)]
pub struct GitUi {
    pub cache: git::State,
    then: HashMap<TaskId, Then>,
    /// Calls made with no server link (a headless run or a test), oldest first.
    pub(crate) unsent: Vec<(TaskId, HttpRequest)>,
    /// The command journal (`command-engine.ts`): per ledgered intent (kind and entity key),
    /// the id whose outcome is unknown, which the next non-fresh call of that intent reuses.
    journal: HashMap<(&'static str, String), String>,
    /// Ledgered calls in flight, by task.
    sent: HashMap<TaskId, Sent>,
    /// The working copy the commit box, the selection and the dialogs belong to.
    draft_cwd: Option<String>,
    /// The diff revision the open diff views were last checked at.
    diffs_seen: Option<u64>,
    /// Trailing diff-stat reads, by working copy, due at (ms).
    due: Vec<(String, f64)>,
    /// The diff keys being read.
    reading: HashSet<String>,
    pub summary: TextEdit,
    pub description: TextEdit,
    pub amend: bool,
    pub filter: TextEdit,
    pub committing: bool,
    pub pushing: bool,
    /// `isGenerating`: a commit message is being generated.
    pub generating: bool,
    /// The generation in flight, kept until it settles even when the repository changed.
    pub(crate) generation: Option<crate::git_generate::Generation>,
    /// `generationToken`: bumped by each generation and by a repository change.
    pub(crate) generation_token: u64,
    pub mutating: bool,
    /// The working copy the open discard, branch or stash dialog acts on: the one of the
    /// surface (side panel or Git tab) it was opened from.
    pub(crate) dialog_cwd: Option<String>,
    /// The working copy the selected file belongs to.
    pub selected_cwd: Option<String>,
    /// The Git tabs' working copies apart from the panel's: when each was last refreshed.
    tab_reads: HashMap<String, f64>,
    /// The paths the discard confirm names.
    pub discard: Vec<String>,
    /// The branch the uncommitted-changes dialog switches to.
    pub pending_branch: Option<String>,
    pub new_branch: TextEdit,
    pub stash_message: TextEdit,
    pub stash_untracked: bool,
    /// Whether the selected file's staged side is the one shown.
    pub selected_staged: bool,
    /// The Changes lists' multi-selections (`use-git-selection.ts`), one per surface as each
    /// React panel has its own: `"panel"` for the side panel and the phone sheet, else the
    /// Git tab's id.
    pub selections: HashMap<String, model::git::selection::Selection>,
    /// The surface the open discard confirm was asked from.
    pub(crate) discard_surface: Option<String>,
    /// The working copy the poll last refreshed, and when (seconds).
    read: Option<(String, f64)>,
    /// Per diff tab: the diff text its view was built from, the view, and its hunk actions.
    pub diff_views: HashMap<String, WorkingDiffView>,
    /// The layout every diff view takes, saved for this device.
    pub diff_mode: crate::git_diff::SavedDiffMode,
    /// The commit boxes of the Git tabs on other working copies than the panel's (a
    /// worktree), by normalized working copy path: each Git tab keeps its own message (`useGitActions` per
    /// `GitPanel`). The panel's box is `summary`, `description` and `amend`.
    pub(crate) others: HashMap<String, CommitDraft>,
    /// What an unknown working copy's box shows.
    blank: TextEdit,
    /// The working copy the open amend confirm commits in.
    pub(crate) amend_cwd: Option<String>,
    /// The folder the phone Git sheet was opened on, and the project then active
    /// (`useGitSheetStore`'s `cwd` and `projectId`): a worktree chat's Open in Git shows its
    /// own folder.
    pub(crate) sheet: Option<(String, String)>,
}

/// A Git tab's commit box on a working copy apart from the panel's.
#[derive(Clone, Debug, Default)]
pub(crate) struct CommitDraft {
    pub summary: TextEdit,
    pub description: TextEdit,
    pub amend: bool,
}

impl GitUi {
    /// Whether a write or a generation is running, so the panel's write controls are off.
    pub fn busy(&self) -> bool {
        self.mutating || self.committing || self.pushing || self.generating
    }
}

/// The ledger verdicts the web client turns into `AcpTransportError` codes.
fn ledger_code(code: &str) -> Option<&'static str> {
    match code {
        "PRECONDITION_FAILED" => Some(git::PRECONDITION_FAILED),
        "OUTCOME_UNKNOWN" => Some("outcome_unknown"),
        "COMMAND_CONFLICT" => Some("command_conflict"),
        "INVALID_COMMAND_ID" => Some("invalid_command_id"),
        _ => None,
    }
}

fn failure(error: HttpError) -> Failure {
    match error {
        HttpError::Refused { code, message, .. } => Failure {
            message,
            code: ledger_code(&code).map(str::to_owned),
        },
        HttpError::Network(detail) => Failure::new(detail),
        HttpError::InProgress => Failure::new("the first run of this command is still going"),
    }
}

/// A ledgered call in flight: its journal key, the id it carries, and whether it is fresh.
#[derive(Clone, Debug)]
struct Sent {
    key: (&'static str, String),
    id: String,
    fresh: bool,
}

/// Whether a failure leaves the command's outcome unknown, so the id stays unresolved and
/// a later call of the same intent resends it (`runIpcCommand`'s lost-reply rule).
fn unresolved(error: &HttpError) -> bool {
    matches!(error, HttpError::Network(_) | HttpError::InProgress)
}

#[cfg(test)]
pub(crate) fn tests_request(path: &str) -> HttpRequest {
    let call = match path {
        "/git/commit" => git::Call::Commit {
            cwd: "/p".into(),
            summary: "s".into(),
            description: String::new(),
            amend: false,
            expected_head: "h".into(),
        },
        _ => git::Call::Status { cwd: "/p".into() },
    };
    let command_id = call.ledger().map(|_| crate::ids::uuid());
    to_http(call.route(), command_id)
}

fn to_http(route: git::Route, command_id: Option<String>) -> HttpRequest {
    HttpRequest {
        method: if route.post {
            Method::Post
        } else {
            Method::Get
        },
        path: route.path,
        body: route.body,
        command_id,
    }
}

impl State {
    /// The active project's folder: the working copy the panel shows.
    pub fn git_cwd(&self) -> Option<String> {
        self.active_project()?
            .path
            .clone()
            .filter(|p| !p.is_empty())
    }

    /// Whether `cwd`'s commit box is the panel's (`summary`, `description`, `amend`).
    fn panel_draft(&self, cwd: &str) -> bool {
        self.git_cwd()
            .is_some_and(|panel| normalize_path(&panel) == normalize_path(cwd))
    }

    /// `cwd`'s commit summary.
    pub(crate) fn git_summary(&self, cwd: &str) -> &TextEdit {
        if self.panel_draft(cwd) {
            return &self.git.summary;
        }
        self.git
            .others
            .get(&normalize_path(cwd))
            .map_or(&self.git.blank, |d| &d.summary)
    }

    /// `cwd`'s commit description.
    pub(crate) fn git_description(&self, cwd: &str) -> &TextEdit {
        if self.panel_draft(cwd) {
            return &self.git.description;
        }
        self.git
            .others
            .get(&normalize_path(cwd))
            .map_or(&self.git.blank, |d| &d.description)
    }

    /// Whether `cwd`'s commit box amends.
    pub(crate) fn git_amend(&self, cwd: &str) -> bool {
        if self.panel_draft(cwd) {
            self.git.amend
        } else {
            self.git
                .others
                .get(&normalize_path(cwd))
                .is_some_and(|d| d.amend)
        }
    }

    /// `cwd`'s commit box to edit: summary, description and amend.
    pub(crate) fn git_draft_mut(&mut self, cwd: &str) -> (&mut TextEdit, &mut TextEdit, &mut bool) {
        if self.panel_draft(cwd) {
            let g = &mut self.git;
            return (&mut g.summary, &mut g.description, &mut g.amend);
        }
        let d = self.git.others.entry(normalize_path(cwd)).or_default();
        (&mut d.summary, &mut d.description, &mut d.amend)
    }

    /// The folder the phone Git sheet shows: the one it was opened on, else the project's.
    pub(crate) fn git_sheet_cwd(&self) -> Option<String> {
        self.git
            .sheet
            .as_ref()
            .map(|(cwd, _)| cwd.clone())
            .or_else(|| self.git_cwd())
    }

    /// `openGitSheet`: the phone Git sheet on `cwd`, or on the active working copy when None.
    /// A worktree no longer listed does not open it.
    pub(crate) fn open_git_sheet(&mut self, cwd: Option<String>) {
        let Some(project) = self.active_project().map(|p| p.id.clone()) else {
            return;
        };
        let cwd = match cwd.filter(|c| !c.trim().is_empty()) {
            Some(cwd) => cwd,
            None => match self.active_working_copy() {
                Some(model::working_copies::ActiveCopy::Resolved(path)) => path,
                Some(model::working_copies::ActiveCopy::Unresolved) => {
                    log::warn!("[git] Git sheet not opened: the working copy is no longer listed");
                    self.toast_error(
                        "This worktree is no longer available",
                        "Troupe is refreshing the worktree list.",
                    );
                    return;
                }
                None => return,
            },
        };
        if self
            .git
            .sheet
            .as_ref()
            .is_none_or(|(open, _)| normalize_path(open) != normalize_path(&cwd))
        {
            // Another folder's (or a closed sheet's) diff view does not carry over.
            self.git.diff_views.remove(GIT_SHEET);
        }
        log::info!("[git] Git sheet opened");
        self.git.sheet = Some((cwd, project));
        self.overlays.open(GIT_SHEET);
    }

    /// The sheet's folder is a snapshot: the sheet closes when another project becomes active
    /// or the active project has no path (`useTabOpeners`' close effect); a closed sheet
    /// forgets its folder.
    fn git_sheet_tick(&mut self) {
        if !self.overlays.is_open(GIT_SHEET) {
            if self.git.sheet.take().is_some() {
                // A closed sheet's diff view goes with its folder.
                self.git.diff_views.remove(GIT_SHEET);
            }
            return;
        }
        let active = self.active_project().map(|p| {
            (
                p.id.clone(),
                p.path
                    .as_deref()
                    .is_some_and(|path| !path.trim().is_empty()),
            )
        });
        let moved = self
            .git
            .sheet
            .as_ref()
            .is_some_and(|(_, project)| active.as_ref().map(|(id, _)| id) != Some(project));
        let no_path = !active.is_some_and(|(_, has_path)| has_path);
        if moved || no_path {
            log::info!("[git] Git sheet closed: its project is no longer the active one");
            self.close(GIT_SHEET);
            self.git.sheet = None;
        }
    }

    /// The working copies shown apart from the panel's: the Git tabs', and the phone sheet's
    /// while it is open.
    pub(crate) fn git_other_cwds(&self) -> Vec<String> {
        let mut cwds = self.git_tab_cwds();
        if self.overlays.is_open(GIT_SHEET)
            && let Some((cwd, _)) = &self.git.sheet
            && !cwds.contains(cwd)
        {
            cwds.push(cwd.clone());
        }
        cwds
    }

    /// Applies one git event and carries out its effects.
    pub(crate) fn git_step(&mut self, event: Event) -> Option<TaskId> {
        let step = git::step(&mut self.git.cache, event, self.now * 1000.0);
        self.run_git(step.effects);
        step.task
    }

    /// Starts an action whose settle runs `then`.
    fn git_action(&mut self, event: Event, then: Then) {
        let step = git::step(&mut self.git.cache, event, self.now * 1000.0);
        if let Some(task) = step.task {
            self.git.then.insert(task, then);
        }
        self.run_git(step.effects);
    }

    fn run_git(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Call { task, call } => {
                    let command_id = call.ledger().map(|ledger| {
                        let key = (ledger.kind, ledger.entity);
                        let reused = (!ledger.fresh)
                            .then(|| self.git.journal.get(&key).cloned())
                            .flatten();
                        let id = reused.unwrap_or_else(crate::ids::uuid);
                        self.git.sent.insert(
                            task,
                            Sent {
                                key,
                                id: id.clone(),
                                fresh: ledger.fresh,
                            },
                        );
                        id
                    });
                    let request = to_http(call.route(), command_id);
                    match &mut self.host {
                        Some(host) => host.request(request, crate::host::Fetch::Git(task)),
                        None => self.git.unsent.push((task, request)),
                    }
                }
                Effect::Log { message, .. } => log::warn!("{message}"),
                Effect::Toast { message } => self.toast_error(&message, ""),
                Effect::ReconcileWorktree { cwd } => {
                    log::info!(
                        "[git-status] branch switched in {cwd}; worktree owners re-list on the next projects frame"
                    );
                }
                Effect::ScheduleDiffStat { cwd, at } => self.git.due.push((cwd, at)),
                Effect::Settled { task, outcome } => self.git_settled(task, outcome),
            }
        }
    }

    /// The server answered a git call.
    pub(crate) fn git_replied(
        &mut self,
        task: TaskId,
        result: Result<serde_json::Value, HttpError>,
    ) {
        if let Err(e) = &result {
            log::warn!("[git] call failed: task={task} {e}");
        }
        if let Some(sent) = self.git.sent.remove(&task) {
            match &result {
                Err(e) if unresolved(e) && !sent.fresh => {
                    log::info!(
                        "[git] {} outcome unknown; a retry resends its id",
                        sent.key.0
                    );
                    self.git.journal.insert(sent.key, sent.id);
                }
                _ => {
                    if self.git.journal.get(&sent.key) == Some(&sent.id) {
                        self.git.journal.remove(&sent.key);
                    }
                }
            }
        }
        self.git_step(Event::Reply(task, result.map_err(failure)));
    }

    fn git_settled(&mut self, task: TaskId, outcome: Outcome) {
        let Some(then) = self.git.then.remove(&task) else {
            return;
        };
        let failed = outcome.as_ref().err().map(Failure::shown);
        match then {
            Then::Toast { ok, fail } => {
                self.git.mutating = false;
                match failed {
                    Some(error) => self.toast_error(&format!("{fail}: {error}"), ""),
                    None => {
                        if let Some(ok) = ok {
                            self.git_toast(ToastKind::Success, &ok);
                        }
                    }
                }
            }
            Then::Stash { cwd, ok, fail } => {
                self.git.mutating = false;
                match failed {
                    Some(error) => {
                        self.toast_error(&format!("{fail}: {error}"), "");
                        self.git_step(Event::FetchStashes(cwd));
                    }
                    None => self.git_toast(ToastKind::Success, &ok),
                }
            }
            Then::Commit { amend, cwd } => {
                self.git.committing = false;
                self.git.amend_cwd = None;
                self.overlays.close(AMEND_CONFIRM);
                match failed {
                    Some(error) => self.toast_error(&format!("Failed to commit: {error}"), ""),
                    None => {
                        let (summary, description, amend_on) = self.git_draft_mut(&cwd);
                        *summary = TextEdit::default();
                        *description = TextEdit::default();
                        *amend_on = false;
                        let done = if amend {
                            "Commit amended"
                        } else {
                            "Changes committed"
                        };
                        self.git_toast(ToastKind::Success, done);
                    }
                }
            }
            Then::Index { fail, surface } => {
                self.git.mutating = false;
                match failed {
                    Some(error) => self.toast_error(&format!("{fail}: {error}"), ""),
                    None => {
                        if let Some(surface) = surface {
                            self.git.selections.remove(&surface);
                        }
                    }
                }
            }
            Then::Push => {
                self.git.pushing = false;
                match failed {
                    Some(error) => self.toast_error(&format!("Failed to push: {error}"), ""),
                    None => self.git_toast(ToastKind::Success, "Pushed to remote"),
                }
            }
            Then::Discard { paths, surface } => {
                self.git.mutating = false;
                self.overlays.close(DISCARD_CONFIRM);
                self.git.discard.clear();
                match failed {
                    Some(error) => {
                        self.toast_error(&format!("Failed to discard changes: {error}"), "")
                    }
                    None => {
                        if self
                            .git
                            .cache
                            .selected_file
                            .as_ref()
                            .is_some_and(|f| paths.contains(f))
                        {
                            self.git_step(Event::SetSelectedFile(None));
                        }
                        if let Some(surface) = surface {
                            self.git.selections.remove(&surface);
                        }
                    }
                }
            }
            Then::ChatDiscard { session, cwd, root } => {
                self.chat_discard_settled(session, cwd, root, failed)
            }
            Then::Diff(key) => {
                self.git.reading.remove(&key);
            }
            Then::Generate { token, cwd, path } => {
                self.git_generation_diff_read(token, &cwd, &path)
            }
            Then::StashThenSwitch { cwd, name } => match failed {
                Some(error) => self.switch_failed(&error),
                None => self.git_action(
                    Event::BranchSwitch(cwd.clone(), name.clone()),
                    Then::SwitchThenPop { cwd, name },
                ),
            },
            Then::SwitchThenPop { cwd, name } => match failed {
                Some(error) => self.switch_failed(&error),
                None => self.git_action(Event::StashPop(cwd, 0), Then::Pop { name }),
            },
            Then::Pop { name } => {
                self.git.mutating = false;
                match failed {
                    Some(_) => self.git_toast(ToastKind::Warning, &format!("Switched to branch {name}, but changes were left in stash@{{0}} due to conflicts")),
                    None => self.git_toast(ToastKind::Success, &format!("Switched to branch {name} and reapplied changes")),
                }
            }
        }
    }

    fn git_toast(&mut self, kind: ToastKind, title: &str) {
        self.toasts.push(self.now, kind, title, None);
    }

    fn switch_failed(&mut self, error: &str) {
        self.git.mutating = false;
        self.toast_error(&format!("Failed to switch branch: {error}"), "");
    }

    /// Each frame: the poll, trailing diff-stat reads, diffs the open diff tabs need, and the
    /// project's branch. Returns the next time it wants to run.
    pub(crate) fn git_tick(&mut self) -> Option<f64> {
        // Before the link check: a project switch closes the sheet even while offline.
        self.git_sheet_tick();
        if self.status != client::link::Status::Live {
            return None;
        }
        let now_ms = self.now * 1000.0;
        let due: Vec<String> = {
            let (ready, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.git.due)
                .into_iter()
                .partition(|(_, at)| *at <= now_ms);
            self.git.due = later;
            ready.into_iter().map(|(cwd, _)| cwd).collect()
        };
        for cwd in due {
            self.git_step(Event::DiffStatDue(cwd));
        }
        let cwd = self.git_cwd()?;
        let fresh =
            matches!(&self.git.read, Some((read, at)) if *read == cwd && self.now - at < POLL_SECS);
        if !fresh {
            let first = self.git.read.as_ref().is_none_or(|(read, _)| *read != cwd);
            self.git.read = Some((cwd.clone(), self.now));
            if first {
                self.git_reset_drafts(&cwd);
                self.git_step(Event::WatchDiffStat(cwd.clone()));
                self.git_step(Event::FetchStashes(cwd.clone()));
                self.git_step(Event::FetchBranches(cwd.clone()));
            }
            self.git_step(Event::RefreshWorkingCopy(cwd.clone()));
        }
        let tab_next = self.refresh_tab_cwds(&cwd);
        self.read_open_diffs();
        self.copy_branch(&cwd);
        let next = self
            .git
            .read
            .as_ref()
            .map(|(_, at)| at + POLL_SECS)
            .into_iter()
            .chain(tab_next)
            .reduce(f64::min);
        let trailing = self
            .git
            .due
            .iter()
            .map(|(_, at)| at / 1000.0)
            .reduce(f64::min);
        [next, trailing].into_iter().flatten().reduce(f64::min)
    }

    /// The working copies of the open Git tabs (`GitPanel cwd={tab.cwd}`), each once.
    pub(crate) fn git_tab_cwds(&self) -> Vec<String> {
        let Some(root) = self.workspace.record().map(|_| self.workspace.root()) else {
            return Vec::new();
        };
        let mut cwds: Vec<String> = Vec::new();
        for tab in model::workspace::leaves(root)
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
        {
            if let Tab::Git { cwd, .. } = tab
                && !cwd.is_empty()
                && !cwds.contains(cwd)
            {
                cwds.push(cwd.clone());
            }
        }
        cwds
    }

    /// A Git tab on another working copy than the panel's (a worktree) reads its own status,
    /// branches and stashes on the same 30 s poll. Returns when the next read is due.
    fn refresh_tab_cwds(&mut self, panel: &str) -> Option<f64> {
        let cwds: Vec<String> = self
            .git_other_cwds()
            .into_iter()
            .filter(|c| c != panel)
            .collect();
        self.git.tab_reads.retain(|cwd, _| cwds.contains(cwd));
        // A closed Git tab's message goes with it, as its `GitPanel` unmounts.
        let shown: HashSet<String> = cwds.iter().map(|c| normalize_path(c)).collect();
        self.git.others.retain(|cwd, _| shown.contains(cwd));
        for cwd in &cwds {
            let read = self.git.tab_reads.get(cwd).copied();
            if read.is_some_and(|at| self.now - at < POLL_SECS) {
                continue;
            }
            self.git.tab_reads.insert(cwd.clone(), self.now);
            if read.is_none() {
                self.git_step(Event::FetchStashes(cwd.clone()));
                self.git_step(Event::FetchBranches(cwd.clone()));
            }
            self.git_step(Event::RefreshWorkingCopy(cwd.clone()));
        }
        self.git
            .tab_reads
            .values()
            .map(|at| at + POLL_SECS)
            .reduce(f64::min)
    }

    /// `use-git-actions`' reset when the repo changes: the commit box, amend and its confirm,
    /// the selection, the filter, and the dialogs that name this working copy's files or
    /// branches, so nothing typed or picked in one project acts on another.
    pub(crate) fn git_reset_drafts(&mut self, cwd: &str) {
        if self.git.draft_cwd.as_deref() == Some(cwd) {
            return;
        }
        self.git.draft_cwd = Some(cwd.to_owned());
        // A generation still running answers into nothing: its token is stale now.
        self.git.generation_token += 1;
        self.git.summary = TextEdit::default();
        self.git.description = TextEdit::default();
        self.git.amend = false;
        self.git.filter = TextEdit::default();
        self.git.discard.clear();
        self.git.pending_branch = None;
        self.git.new_branch = TextEdit::default();
        self.git.stash_message = TextEdit::default();
        self.git.selected_staged = false;
        self.git.selected_cwd = None;
        self.git.selections.clear();
        self.git.discard_surface = None;
        self.git.dialog_cwd = None;
        self.git.amend_cwd = None;
        let menus = [
            BRANCH_MENU,
            STASH_MENU,
            TAB_BRANCH_MENU,
            TAB_STASH_MENU,
            PUSH_MENU,
        ];
        for key in [
            AMEND_CONFIRM,
            DISCARD_CONFIRM,
            SWITCH_BRANCH,
            CREATE_BRANCH,
            STASH_DIALOG,
        ]
        .into_iter()
        .chain(menus)
        {
            self.overlays.close(key);
        }
        if self.git.cache.selected_file.is_some() {
            self.git_step(Event::SetSelectedFile(None));
        }
    }

    /// `useProjectGitBranch`: the active project takes its working copy's branch.
    fn copy_branch(&mut self, cwd: &str) {
        let Some(context) = self.git.cache.commit_context(cwd) else {
            return;
        };
        let branch = context.branch.clone();
        let has_head = context.has_head;
        let Some(project) = self.active_project() else {
            return;
        };
        let stamp_repo = has_head && project.client.is_git_repo != Some(true);
        if project.client.git_branch == branch && !stamp_repo {
            return;
        }
        let id = project.id.clone();
        let mut client = ClientFields {
            git_branch: branch,
            ..ClientFields::default()
        };
        if stamp_repo {
            client.is_git_repo = Some(true);
        }
        self.projects_step(ProjectEvent::UpdateProject(
            id,
            ProjectUpdates {
                client,
                ..ProjectUpdates::default()
            },
        ));
    }

    /// The diff tabs of the visible project: read each one's diff once, and rebuild a view
    /// whose text changed.
    fn read_open_diffs(&mut self) {
        let revision = self.git.cache.diff_revision();
        let rebuild = self.git.diffs_seen != Some(revision);
        self.git.diffs_seen = Some(revision);
        let Some(root) = self
            .workspace
            .record()
            .map(|_| self.workspace.root().clone())
        else {
            return;
        };
        let tabs: Vec<(String, String, String, bool)> = model::workspace::leaves(&root)
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Diff {
                    id,
                    cwd,
                    path,
                    staged,
                } => Some((id.clone(), cwd.clone(), path.clone(), *staged)),
                // A Git tab shows the selected file when it belongs to the tab's working copy.
                Tab::Git { id, cwd } => {
                    let file = self.git.cache.selected_file.clone()?;
                    (self.git.selected_cwd.as_deref() == Some(cwd.as_str()))
                        .then(|| (id.clone(), cwd.clone(), file, self.git.selected_staged))
                }
                _ => None,
            })
            .chain(self.sheet_diff())
            .collect();
        if !tabs.is_empty() {
            self.read_diff_mode();
        }
        for (id, cwd, path, staged) in tabs {
            match self.git.cache.diff(&cwd, &path, staged) {
                // Compared only after the cache changed, or for a view not built yet.
                Some(text) if rebuild || !self.git.diff_views.contains_key(&id) => {
                    let current = self
                        .git
                        .diff_views
                        .get(&id)
                        .is_some_and(|diff| diff.text.as_str() == text);
                    if !current {
                        let text = text.to_owned();
                        self.git.diff_views.insert(
                            id,
                            WorkingDiffView::new(text, &path, self.git.diff_mode.mode),
                        );
                    }
                }
                Some(_) => {}
                None if self.git.cache.diff_error(&cwd, &path, staged).is_none() => {
                    self.read_diff(cwd, path, staged)
                }
                None => {}
            }
        }
    }

    /// The phone sheet's open diff, under the sheet's own view key.
    pub(crate) fn sheet_diff(&self) -> Option<(String, String, String, bool)> {
        if !self.overlays.is_open(GIT_SHEET) {
            return None;
        }
        let file = self.git.cache.selected_file.clone()?;
        let cwd = self.git_sheet_cwd()?;
        if self.git.selected_cwd.as_deref() != Some(cwd.as_str()) {
            return None;
        }
        Some((GIT_SHEET.to_owned(), cwd, file, self.git.selected_staged))
    }

    /// `DiffTab`'s `load`: one quiet read per key at a time.
    pub(crate) fn read_diff(&mut self, cwd: String, path: String, staged: bool) {
        let key = git::diff_key(&cwd, &path, staged);
        if self.git.reading.insert(key.clone()) {
            let quiet = Some(git::FetchDiffOptions {
                notify: Some(false),
            });
            self.git_action(Event::FetchDiff(cwd, path, staged, quiet), Then::Diff(key));
        }
    }

    /// A staged diff read for the generation started under `token`.
    pub(crate) fn git_generation_read(&mut self, cwd: String, path: String, token: u64) {
        let quiet = Some(git::FetchDiffOptions {
            notify: Some(false),
        });
        let event = Event::FetchDiff(cwd.clone(), path.clone(), true, quiet);
        self.git_action(event, Then::Generate { token, cwd, path });
    }

    /// The diff keys an open diff tab, Git tab or the phone sheet shows.
    pub(crate) fn git_shown_diff(&self, cwd: &str, path: &str, staged: bool) -> bool {
        let key = git::diff_key(cwd, path, staged);
        let Some(root) = self.workspace.record().map(|_| self.workspace.root()) else {
            return false;
        };
        let selected = self.git.cache.selected_file.as_deref() == Some(path)
            && self.git.selected_staged == staged
            && self
                .git
                .selected_cwd
                .as_deref()
                .is_some_and(|c| git::diff_key(c, path, staged) == key);
        selected
            || model::workspace::leaves(root).into_iter().flat_map(|leaf| leaf.tabs.iter()).any(|tab| {
                matches!(tab, Tab::Diff { cwd: c, path: p, staged: st, .. } if git::diff_key(c, p, *st) == key)
            })
    }

    /// Stages (`stage`) or unstages `paths`; a landed write clears `surface`'s selection.
    pub(crate) fn git_index(
        &mut self,
        stage: bool,
        cwd: String,
        paths: Vec<String>,
        surface: Option<String>,
    ) {
        if paths.is_empty() || self.git.busy() {
            return;
        }
        self.git.mutating = true;
        let (event, fail) = if stage {
            (Event::StageFiles(cwd, paths), "Failed to stage")
        } else {
            (Event::UnstageFiles(cwd, paths), "Failed to unstage")
        };
        self.git_action(event, Then::Index { fail, surface });
    }

    /// `runStageHunk`: apply the single-hunk patch captured when the diff was drawn.
    pub(crate) fn git_stage_hunk(&mut self, cwd: String, path: String, hunk_patch: String) {
        if self.git.busy() {
            return;
        }
        log::info!("[git] stage hunk write started");
        self.git.mutating = true;
        self.git_action(
            Event::StageHunk(cwd, path, hunk_patch),
            Then::Toast {
                ok: None,
                fail: "Failed to stage hunk",
            },
        );
    }

    /// `runUnstageHunk`: reverse the staged hunk's captured patch in the index.
    pub(crate) fn git_unstage_hunk(&mut self, cwd: String, path: String, hunk_patch: String) {
        if self.git.busy() {
            return;
        }
        log::info!("[git] unstage hunk write started");
        self.git.mutating = true;
        self.git_action(
            Event::UnstageHunk(cwd, path, hunk_patch),
            Then::Toast {
                ok: None,
                fail: "Failed to unstage hunk",
            },
        );
    }

    /// Discards `paths` (relative to `root`) for a chat's Changes panel.
    pub(crate) fn git_chat_discard(
        &mut self,
        session: String,
        cwd: String,
        root: String,
        paths: Vec<String>,
    ) {
        self.git_action(
            Event::DiscardFiles(root.clone(), paths),
            Then::ChatDiscard { session, cwd, root },
        );
    }

    /// `requestDiscard`: the confirm names the paths.
    pub(crate) fn git_request_discard(&mut self, cwd: String, paths: Vec<String>) {
        if paths.is_empty() || self.git.generating {
            return;
        }
        self.git.dialog_cwd = Some(cwd);
        self.git.discard = paths;
        self.git.discard_surface = None;
        self.overlays.open(DISCARD_CONFIRM);
    }

    pub(crate) fn git_confirm_discard(&mut self) {
        // A project switch closes the confirm and forgets its working copy.
        let Some(cwd) = self.git.dialog_cwd.clone() else {
            return;
        };
        let paths = self.git.discard.clone();
        if paths.is_empty() || self.git.mutating {
            return;
        }
        self.git.mutating = true;
        let surface = self.git.discard_surface.take();
        self.git_action(
            Event::DiscardFiles(cwd, paths.clone()),
            Then::Discard { paths, surface },
        );
    }

    /// `handleToggleAmend` on the panel's working copy.
    #[cfg(test)]
    pub(crate) fn git_toggle_amend(&mut self) {
        if let Some(cwd) = self.git_cwd() {
            self.git_toggle_amend_in(&cwd);
        }
    }

    /// `handleToggleAmend`: amending fills empty fields with the last commit's message, and
    /// turning it off clears fields that still hold it.
    pub(crate) fn git_toggle_amend_in(&mut self, cwd: &str) {
        let context = self.git.cache.commit_context(cwd).cloned();
        let (subject, body) = context
            .as_ref()
            .map_or((String::new(), String::new()), |c| {
                (c.last_subject.clone(), c.last_body.clone())
            });
        let has_head = context.as_ref().is_some_and(|c| c.has_head);
        let (summary, description, amend) = self.git_draft_mut(cwd);
        let next = !*amend;
        *amend = next;
        if next && has_head {
            if summary.text.trim().is_empty() && description.text.trim().is_empty() {
                *summary = TextEdit::new(&subject);
                *description = TextEdit::new(&body);
            }
        } else if !next && summary.text == subject && description.text == body {
            *summary = TextEdit::default();
            *description = TextEdit::default();
        }
    }

    /// `canCommit` on the panel's working copy.
    pub fn git_can_commit(&self) -> bool {
        self.git_cwd()
            .is_some_and(|cwd| self.git_can_commit_in(&cwd))
    }

    /// `canCommit`.
    pub fn git_can_commit_in(&self, cwd: &str) -> bool {
        let context = self.git.cache.commit_context(cwd);
        let staged = context.map_or(0, |c| c.staged_count);
        !self.git_summary(cwd).text.trim().is_empty()
            && !self.git.committing
            && !self.git.generating
            && !self.git.pushing
            && if self.git_amend(cwd) {
                context.is_some_and(|c| c.has_head)
            } else {
                staged > 0
            }
    }

    /// `handleCommit` on the panel's working copy.
    pub(crate) fn git_commit(&mut self, confirmed: bool) {
        if let Some(cwd) = self.git_cwd() {
            self.git_commit_in(&cwd, confirmed);
        }
    }

    /// `handleCommit` in `cwd` (the panel's working copy or a Git tab's): amending a commit
    /// already pushed asks first.
    pub(crate) fn git_commit_in(&mut self, cwd: &str, confirmed: bool) {
        if self.panel_draft(cwd)
            && self
                .git
                .draft_cwd
                .as_deref()
                .is_none_or(|d| normalize_path(d) != normalize_path(cwd))
        {
            // The draft was typed for another working copy.
            self.git_reset_drafts(cwd);
            return;
        }
        if !self.git_can_commit_in(cwd) {
            return;
        }
        let amend = self.git_amend(cwd);
        let pushed = self
            .git
            .cache
            .commit_context(cwd)
            .is_some_and(|c| c.has_upstream && c.ahead == 0);
        if amend && pushed && !confirmed {
            self.git.amend_cwd = Some(cwd.to_owned());
            self.overlays.open(AMEND_CONFIRM);
            return;
        }
        self.git.committing = true;
        let event = Event::Commit(
            cwd.to_owned(),
            self.git_summary(cwd).text.clone(),
            self.git_description(cwd).text.clone(),
            amend,
        );
        self.git_action(
            event,
            Then::Commit {
                amend,
                cwd: cwd.to_owned(),
            },
        );
    }

    /// The amend confirm's Amend: the commit it asked about.
    pub(crate) fn git_confirm_amend(&mut self) {
        match self.git.amend_cwd.clone() {
            // Its Git tab or sheet closed meanwhile: nothing is committed there.
            Some(cwd) if !self.git_shows_box(&cwd) => {
                log::info!("[git] amend confirm closed: its working copy is no longer shown");
                self.git.amend_cwd = None;
                self.close(AMEND_CONFIRM);
                self.toast_error(
                    "This working copy is no longer open",
                    "Open it again to amend the commit.",
                );
            }
            Some(cwd) => self.git_commit_in(&cwd, true),
            None => self.git_commit(true),
        }
    }

    pub(crate) fn git_push(&mut self, cwd: String) {
        if self.git.pushing || self.git.committing || self.git.generating {
            return;
        }
        self.git.pushing = true;
        self.git_action(Event::Push(cwd), Then::Push);
    }

    /// `handleSwitchBranch`: with uncommitted changes, ask how to carry them first.
    pub(crate) fn git_switch_branch(&mut self, cwd: String, name: String) {
        self.overlays.close(BRANCH_MENU);
        self.overlays.close(TAB_BRANCH_MENU);
        if self.git.generating {
            return;
        }
        if !self.git.cache.statuses(&cwd).is_empty() {
            self.git.dialog_cwd = Some(cwd);
            self.git.pending_branch = Some(name);
            self.overlays.open(SWITCH_BRANCH);
            return;
        }
        self.git.mutating = true;
        let ok = Some(format!("Switched to branch {name}"));
        self.git_action(
            Event::BranchSwitch(cwd, name),
            Then::Toast {
                ok,
                fail: "Failed to switch branch",
            },
        );
    }

    /// `handleExecuteSwitchBranch`: bring the changes along, or stash, switch and pop.
    pub(crate) fn git_execute_switch(&mut self, stash: bool) {
        let (Some(cwd), Some(name)) = (self.git.dialog_cwd.clone(), self.git.pending_branch.take())
        else {
            return;
        };
        self.overlays.close(SWITCH_BRANCH);
        self.git.mutating = true;
        if stash {
            let message = format!("Auto-stash before checkout to {name}");
            self.git_action(
                Event::StashSave(cwd.clone(), Some(message), Some(true)),
                Then::StashThenSwitch { cwd, name },
            );
        } else {
            let ok = Some(format!("Switched to branch {name} (changes carried over)"));
            self.git_action(
                Event::BranchSwitch(cwd, name),
                Then::Toast {
                    ok,
                    fail: "Failed to switch branch",
                },
            );
        }
    }

    /// Opens a dialog (create branch, stash) for the working copy of the surface pressed.
    pub(crate) fn git_open_dialog(&mut self, cwd: String, dialog: &str) {
        self.git.dialog_cwd = Some(cwd);
        self.overlays.open(dialog);
    }

    pub(crate) fn git_create_branch(&mut self) {
        let Some(cwd) = self.git.dialog_cwd.clone() else {
            return;
        };
        if self.git.generating {
            return;
        }
        let name = self.git.new_branch.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.overlays.close(CREATE_BRANCH);
        self.git.new_branch = TextEdit::default();
        self.git.mutating = true;
        let ok = Some(format!("Created and switched to branch {name}"));
        self.git_action(
            Event::BranchCreate(cwd, name),
            Then::Toast {
                ok,
                fail: "Failed to create branch",
            },
        );
    }

    pub(crate) fn git_stash_save(&mut self) {
        let Some(cwd) = self.git.dialog_cwd.clone() else {
            return;
        };
        if self.git.generating {
            return;
        }
        let message = Some(self.git.stash_message.text.trim().to_owned()).filter(|m| !m.is_empty());
        let untracked = self.git.stash_untracked;
        self.overlays.close(STASH_DIALOG);
        self.git.stash_message = TextEdit::default();
        self.git.mutating = true;
        let event = Event::StashSave(cwd, message, Some(untracked));
        self.git_action(
            event,
            Then::Toast {
                ok: Some("Changes stashed successfully".into()),
                fail: "Failed to stash changes",
            },
        );
    }

    /// Apply, pop or drop stash `index`.
    pub(crate) fn git_stash(&mut self, cwd: String, op: StashOp, index: u32) {
        self.overlays.close(STASH_MENU);
        self.overlays.close(TAB_STASH_MENU);
        if self.git.generating {
            return;
        }
        self.git.mutating = true;
        let (event, done, fail) = match op {
            StashOp::Apply => (
                Event::StashApply(cwd.clone(), index),
                "applied",
                "Failed to apply stash",
            ),
            StashOp::Pop => (
                Event::StashPop(cwd.clone(), index),
                "popped",
                "Failed to pop stash",
            ),
            StashOp::Drop => (
                Event::StashDrop(cwd.clone(), index),
                "dropped",
                "Failed to drop stash",
            ),
        };
        self.git_action(
            event,
            Then::Stash {
                cwd,
                ok: format!("Stash@{{{index}}} {done}"),
                fail,
            },
        );
    }

    /// A file row's click in the Git tab `tab_id`: select it; the tab shows its diff beside
    /// the list.
    pub(crate) fn git_select_in_tab(
        &mut self,
        tab_id: &str,
        cwd: String,
        path: String,
        staged: bool,
    ) {
        self.git_step(Event::SetSelectedFile(Some(path.clone())));
        self.git.selected_staged = staged;
        self.git.selected_cwd = Some(cwd.clone());
        self.git.diff_views.remove(tab_id);
        self.read_diff(cwd, path, staged);
    }

    /// A file row's plain click: select it and open its diff tab. In the phone sheet the
    /// selection is the stack pointer: the sheet shows that file's diff in place.
    pub(crate) fn git_open_diff(&mut self, path: String, staged: bool) {
        let sheet = self.overlays.is_open(GIT_SHEET);
        let Some(cwd) = (if sheet {
            self.git_sheet_cwd()
        } else {
            self.git_cwd()
        }) else {
            return;
        };
        self.git_step(Event::SetSelectedFile(Some(path.clone())));
        self.git.selected_staged = staged;
        self.git.selected_cwd = Some(cwd.clone());
        if sheet {
            self.git.diff_views.remove(GIT_SHEET);
            self.read_diff(cwd, path, staged);
            return;
        }
        self.workspace
            .step(model::workspace::Event::AddDiffTab(cwd, path, staged, None));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StashOp {
    Apply,
    Pop,
    Drop,
}
