//! The launcher's Workspace pick and launching into a worktree (`LauncherContextStrip`,
//! `useLaunchWorkspace`, `useBaseBranchChoices`, `prepareLaunchWorktree`).
//!
//! The pick starts from the Workspace-switcher pick (a picked worktree is Existing worktree
//! on it, else Current checkout) and follows it until the user chooses. Existing worktree
//! launches in the listed worktree's folder. New worktree makes `chat/{id}` from the picked
//! base first, streaming git's progress into a `WorktreeCreationCard` (in the launcher while
//! git runs, then in the new chat after its first message), retries once under `-2` on a
//! collision, copies `.worktree-include` files, re-lists the project's worktrees, then starts
//! the agent there. Launching never changes the switcher pick.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::worktrees::{self as wt, BaseInfo, Op};
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::view::{Mode, StripMenu, Workspace, WorkspaceAct, WorktreeChoice};

use crate::State;
use crate::composer::Host;
use crate::controls::SavedPicks;
use crate::host::Fetch;
use crate::worktrees::WorktreeFetch;

/// Where a launch runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checkout {
    Current,
    /// A listed worktree's folder and branch.
    Existing { path: String, branch: String },
    /// A new worktree from this base.
    New(String),
}

/// One launcher's Workspace pick (per project).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaunchPick {
    /// A user choice stops the pick following the switcher.
    pub touched: bool,
    pub mode: Mode,
    pub existing: Option<String>,
    pub base: Option<String>,
    pub open: Option<StripMenu>,
    pub info: Option<BaseInfo>,
    /// The local branches, for the base picker.
    pub branches: Vec<String>,
    pub fetched: bool,
    /// Whether `branches` has been read.
    pub branches_read: bool,
    /// The agent whose New choice waits for its default base: a late base saves to it only.
    pub base_owner: Option<String>,
}

/// A launch's worktree being made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCreate {
    pub progress: String,
    pub project: String,
    pub root: String,
    pub base: String,
    pub id: String,
    pub retry: bool,
    pub path: Option<String>,
    /// `composer.launch_seq` when it began: a cancelled launch's create starts nothing.
    pub seq: u64,
    /// A named worktree's collision suffix (a short random one, as every Start on the same
    /// issue names the same branch); None for a random id's `-2`.
    pub suffix: Option<String>,
}

impl LaunchCreate {
    /// The worktree's name and branch (`chat/<id>`, `-<suffix>` on the retry).
    pub fn names(&self) -> (String, String) {
        match (&self.suffix, self.retry) {
            (Some(suffix), true) => (format!("{}-{suffix}", self.id), format!("chat/{}-{suffix}", self.id)),
            _ => wt::launch_names(&self.id, self.retry),
        }
    }
}

pub type Picks = BTreeMap<String, LaunchPick>;

impl State {
    fn switcher_pick(&self, project: &str) -> Option<String> {
        let p = self.project_by_id(project)?;
        let pick = self.layout.record.worktree_pick_by_project.get(project).map(String::as_str);
        wt::active_worktree(p, pick).map(|w| w.id.clone())
    }

    /// The mode and Existing pick a launcher of `project` shows (`useLaunchWorkspace`).
    pub(crate) fn effective_pick(&self, project: &str) -> (Mode, Option<String>) {
        let picked = self.switcher_pick(project);
        let saved = self.session.worktrees.picks.get(project).cloned().unwrap_or_default();
        let (mode, existing) = if saved.touched {
            // A read-only server can never be in New worktree (`canUseWorktree`).
            if saved.mode == Mode::New && !self.writes_admitted() {
                return (Mode::Current, None);
            }
            (saved.mode, saved.existing)
        } else if picked.is_some() {
            (Mode::Existing, picked.clone())
        } else {
            (if saved.mode == Mode::Existing { Mode::Current } else { saved.mode }, None)
        };
        if mode != Mode::Existing {
            return (mode, existing);
        }
        let selectable: Vec<String> = self
            .project_by_id(project)
            .and_then(|p| p.client.worktrees.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|w| w.outside_project_root != Some(true))
            .map(|w| w.id)
            .collect();
        match existing {
            Some(id) if selectable.contains(&id) => (Mode::Existing, Some(id)),
            None => match picked.or_else(|| selectable.first().cloned()) {
                Some(id) => (Mode::Existing, Some(id)),
                None => (Mode::Current, None),
            },
            Some(_) => (Mode::Current, None),
        }
    }

    /// The strip a project's launcher shows; None for a non-git folder unless Troupe Connect has pickers.
    pub(crate) fn launch_workspace(&self, project: &str, branch: Option<&str>) -> Option<Workspace> {
        let cm = &self.troupe_connect.model;
        let is_http = crate::remote_hosts::page_protocol().as_deref() == Some("http:");
        let computers: Vec<ui::composer::view::ComputerChoice> = cm
            .fleet_hosts
            .iter()
            .map(|h| ui::composer::view::ComputerChoice {
                id: h.host_id.clone(),
                label: h.display_name.clone(),
                status: model::connect::human_fleet_status(h, is_http).to_owned(),
                online: h.online,
            })
            .collect();
        let project_paths: Vec<Option<String>> = self
            .session.projects
            .store
            .projects
            .iter()
            .map(|p| p.path.clone())
            .collect();
        let repos: Vec<ui::composer::view::RepoChoice> = cm
            .github_repos
            .iter()
            .map(|r| ui::composer::view::RepoChoice {
                full_name: r.full_name.clone(),
                cloned: model::connect::is_repo_registered(&r.full_name, &project_paths),
            })
            .collect();
        let current_computer_label = self.shown_computer_label();
        let current_computer = self.shown_host_id();
        let saved = self.session.worktrees.picks.get(project).cloned().unwrap_or_default();
        let p = self.project_by_id(project);
        let current_project_label = p.map(|proj| proj.name.clone());
        let is_git = p.is_some_and(|proj| proj.client.is_git_repo == Some(true));

        if !is_git {
            if !cm.has_composer_pickers() {
                return None;
            }
            return Some(Workspace {
                is_git_repo: false,
                computers,
                computer: cm.composer_target_host_id.clone(),
                current_computer_label,
                current_computer,
                repos,
                repo: cm.composer_target_repo.as_ref().map(|r| r.full_name.clone()),
                current_project_label,
                open: saved.open,
                ..Workspace::default()
            });
        }

        let p = p.expect("checked is_git");
        let (mode, existing) = self.effective_pick(project);
        let worktrees = p.client.worktrees.clone().unwrap_or_default();
        Some(Workspace {
            is_git_repo: true,
            computers,
            computer: cm.composer_target_host_id.clone(),
            current_computer_label,
            current_computer,
            repos,
            repo: cm.composer_target_repo.as_ref().map(|r| r.full_name.clone()),
            current_project_label,
            mode,
            existing,
            existing_reason: wt::existing_reason(&worktrees).map(str::to_owned),
            new_reason: (!self.writes_admitted()).then(|| ui::base::READ_ONLY_SERVER_REASON.to_owned()),
            worktrees: worktrees
                .iter()
                .map(|w| WorktreeChoice {
                    id: w.id.clone(),
                    label: wt::worktree_label(w).to_owned(),
                    disabled: w.outside_project_root == Some(true),
                })
                .collect(),
            base: saved.base.clone(),
            bases: wt::base_options(saved.info.as_ref(), branch, &saved.branches),
            detached: saved.info.as_ref().is_some_and(|i| i.is_detached),
            open: saved.open,
        })
    }

    /// A press in a launcher's strip.
    pub(crate) fn launch_workspace_act(&mut self, host: &Host, act: WorkspaceAct) {
        let project = match host {
            Host::Launcher(project) => project,
            Host::Chat(session) => return self.start_pick_act(session, act),
        };
        // A pending launch keeps the checkout it began with; only closing a menu goes through.
        if self.session.composer.launching.is_some() && act != WorkspaceAct::Open(None) {
            return;
        }
        let (mode, existing) = self.effective_pick(project);
        let admitted = self.writes_admitted();
        let owner = self.launcher_config(project);
        let pick = self.session.worktrees.picks.entry(project.clone()).or_default();
        match act {
            // Opening or closing a menu changes no choice: nothing to save.
            WorkspaceAct::Open(menu) => return pick.open = menu,
            WorkspaceAct::Computer(host_id) => {
                pick.open = None;
                self.troupe_connect.model.composer_target_host_id = host_id;
                return;
            }
            WorkspaceAct::Repo(slug) => {
                pick.open = None;
                self.troupe_connect.model.composer_target_repo = slug.and_then(|s| {
                    self.troupe_connect
                        .model
                        .github_repos
                        .iter()
                        .find(|r| r.full_name == s)
                        .cloned()
                });
                return;
            }
            WorkspaceAct::Mode(Mode::New) if !admitted => return,
            WorkspaceAct::Mode(next) => {
                pick.touched = true;
                pick.open = None;
                pick.mode = next;
                pick.existing = if next == Mode::Existing { existing } else { None };
                pick.base_owner = (next == Mode::New).then_some(owner).flatten();
                if next == Mode::New {
                    self.fill_base(project);
                    self.fetch_base(project);
                }
            }
            WorkspaceAct::Worktree(id) => {
                pick.touched = true;
                pick.open = None;
                pick.mode = mode;
                pick.existing = Some(id);
            }
            WorkspaceAct::Base(base) => {
                pick.open = None;
                pick.base = Some(base);
            }
        }
        self.persist_launch_isolation(project);
    }

    /// `canUseWorktree`: a git project on a server that admits this client's writes.
    fn can_use_worktree(&self, project: &str) -> bool {
        self.writes_admitted() && self.project_by_id(project).is_some_and(|p| p.client.is_git_repo == Some(true))
    }

    /// The launcher's agent config.
    fn launcher_config(&self, project: &str) -> Option<String> {
        self.shown_agent(&Host::Launcher(project.to_owned())).map(|a| a.id.clone())
    }

    /// `persistComposerOptions(configId, { isolationMode, baseBranch })`: the agent's next
    /// launch starts with the same worktree choice. Only where worktrees can be used, so a
    /// plain folder does not overwrite the saved choice.
    fn persist_launch_isolation(&mut self, project: &str) {
        if !self.can_use_worktree(project) {
            return;
        }
        let Some(config) = self.launcher_config(project) else { return };
        let (mode, _) = self.effective_pick(project);
        let worktree = mode == Mode::New;
        let base = self.session.worktrees.picks.get(project).and_then(|p| p.base.clone()).filter(|_| worktree);
        let patch = json!({ "isolationMode": if worktree { "worktree" } else { "current" }, "baseBranch": base });
        self.save_picks(config, patch);
    }

    /// The launcher of `project` takes its agent's saved worktree choice (`AgentLauncher`'s
    /// restore effect, on mount and on an agent change), reading it first when needed.
    pub(crate) fn restore_launch_isolation(&mut self, project: &str) {
        if project == crate::new_chat::QUICK || self.session.composer.launching.is_some() {
            return;
        }
        let Some(config) = self.launcher_config(project) else { return };
        match self.session.chat.saved_picks.get(&config) {
            Some(SavedPicks::Read(saved)) => {
                let saved = saved.clone();
                self.apply_launch_isolation(project, &saved);
            }
            Some(SavedPicks::Reading(_)) => {
                self.session.worktrees.restore_waiting.insert(project.to_owned(), config);
            }
            Some(SavedPicks::Unread(_)) | None => {
                self.session.worktrees.restore_waiting.insert(project.to_owned(), config.clone());
                self.read_saved_picks(config);
            }
        }
    }

    /// A config's saved picks landed: the launchers waiting on them restore.
    pub(crate) fn launch_isolation_read(&mut self, config: &str) {
        let waiting: Vec<String> =
            self.session.worktrees.restore_waiting.iter().filter(|(_, c)| c.as_str() == config).map(|(p, _)| p.clone()).collect();
        for project in waiting {
            self.session.worktrees.restore_waiting.remove(&project);
            if self.launcher_config(&project).as_deref() == Some(config)
                && let Some(SavedPicks::Read(saved)) = self.session.chat.saved_picks.get(config).cloned()
            {
                self.apply_launch_isolation(&project, &saved);
            }
        }
    }

    /// A restored `worktree` choice applies only where worktrees can be used and when the
    /// switcher pick is the project folder; a base the branch list no longer has falls back
    /// to the default.
    fn apply_launch_isolation(&mut self, project: &str, saved: &Value) {
        let base = saved.get("baseBranch").and_then(Value::as_str).filter(|b| !b.is_empty());
        let worktree = saved.get("isolationMode").and_then(Value::as_str) == Some("worktree");
        let Some(base) = base.filter(|_| worktree && self.can_use_worktree(project)) else {
            // A saved Current choice: a New pick left from before follows the switcher again
            // (a fresh launcher starts there); an Existing choice stays.
            if self.session.worktrees.picks.get(project).is_some_and(|p| p.mode == Mode::New) {
                self.reset_launch_workspace(project);
            }
            return;
        };
        if self.switcher_pick(project).is_some() {
            return;
        }
        let pick = self.session.worktrees.picks.entry(project.to_owned()).or_default();
        let gone = !pick.branches.is_empty() && !pick.branches.iter().any(|b| b == base);
        let base = match (&pick.info, gone) {
            (Some(info), true) => info.default_base.clone(),
            _ => base.to_owned(),
        };
        log::info!("[launcher] restored the agent's New worktree choice");
        pick.touched = true;
        pick.mode = Mode::New;
        pick.existing = None;
        pick.base = Some(base);
        self.fetch_base(project);
    }

    /// `resetWorkspace` on an agent change: the pick follows the switcher again.
    pub(crate) fn reset_launch_workspace(&mut self, project: &str) {
        if let Some(pick) = self.session.worktrees.picks.get_mut(project) {
            pick.touched = false;
            pick.base_owner = None;
            pick.mode = Mode::Current;
            pick.existing = None;
            pick.base = None;
            pick.open = None;
        }
    }

    /// Entering New worktree fills the resolved default, except on a detached HEAD.
    fn fill_base(&mut self, project: &str) {
        let Some(pick) = self.session.worktrees.picks.get_mut(project) else { return };
        if pick.mode != Mode::New || pick.base.is_some() {
            return;
        }
        if let Some(info) = pick.info.as_ref().filter(|i| !i.is_detached) {
            pick.base = Some(info.default_base.clone());
        }
    }

    /// `resolveBaseBranch` then the local branches, once per project.
    pub(crate) fn fetch_base(&mut self, project: &str) {
        let Some(root) = self.project_by_id(project).and_then(|p| p.path.clone()) else { return };
        let pick = self.session.worktrees.picks.entry(project.to_owned()).or_default();
        if pick.fetched {
            return;
        }
        pick.fetched = true;
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/resolve-base-branch".into(),
            body: Some(json!({ "projectPath": root })),
            command_id: None,
        };
        if let Some(host) = &mut self.session.host {
            host.request(request, Fetch::Worktree(WorktreeFetch::BaseInfo { project: project.to_owned() }));
        }
    }

    pub(crate) fn base_info_replied(&mut self, project: &str, result: Result<Value, HttpError>) {
        let info = match result.and_then(|v| client::http::decode::<BaseInfo>(v)) {
            Ok(info) => info,
            Err(e) => {
                log::warn!("[launcher] resolveBaseBranch failed code={}", crate::worktrees::error_code(&e));
                // The next New worktree pick asks again.
                if let Some(pick) = self.session.worktrees.picks.get_mut(project) {
                    pick.fetched = false;
                }
                return self.resume_start_sends(project);
            }
        };
        let root = self.project_by_id(project).and_then(|p| p.path.clone());
        if let Some(pick) = self.session.worktrees.picks.get_mut(project) {
            pick.info = Some(info);
        }
        let had_base = self.session.worktrees.picks.get(project).is_some_and(|p| p.base.is_some());
        self.fill_base(project);
        // The default base a New pick waited for is the agent's saved base too.
        let filled = self.session.worktrees.picks.get(project).is_some_and(|p| p.touched && p.mode == Mode::New && p.base.is_some());
        // Only for the agent that chose New, and only while the launcher still shows it.
        let owner = self.session.worktrees.picks.get(project).and_then(|p| p.base_owner.clone());
        if filled && !had_base && owner.is_some() && owner == self.launcher_config(project) {
            self.persist_launch_isolation(project);
        }
        if let (Some(root), Some(host)) = (root, &mut self.session.host) {
            let request = HttpRequest::get(&format!("/worktree/branches?projectPath={}", ui::composer::encode_query(&root)));
            host.request(request, Fetch::Worktree(WorktreeFetch::LaunchBranches { project: project.to_owned() }));
        }
    }

    pub(crate) fn launch_branches_replied(&mut self, project: &str, result: Result<Value, HttpError>) {
        self.read_launch_branches(project, result);
        // An empty chat's first send that waited for the list goes on, read or not.
        self.resume_start_sends(project);
    }

    fn read_launch_branches(&mut self, project: &str, result: Result<Value, HttpError>) {
        let Some(pick) = self.session.worktrees.picks.get_mut(project) else { return };
        let Ok(branches) = result.and_then(|v| client::http::decode::<Vec<wt::Branch>>(v)) else {
            // The next New worktree pick asks again.
            pick.fetched = false;
            return;
        };
        pick.branches = branches.into_iter().filter(|b| !b.is_remote).map(|b| b.name).collect();
        pick.branches_read = true;
        // A restored branch may be gone once the list loads: use the default then.
        if let Some(base) = &pick.base
            && !pick.branches.is_empty()
            && !pick.branches.contains(base)
            && let Some(info) = &pick.info
        {
            pick.base = Some(info.default_base.clone());
        }
    }

    /// Where a launch of `project` runs, or why it cannot start.
    pub(crate) fn launch_checkout(&self, project: &str) -> Result<Checkout, String> {
        if project == crate::new_chat::QUICK || self.project_by_id(project).is_none_or(|p| p.client.is_git_repo != Some(true)) {
            return Ok(Checkout::Current);
        }
        match self.effective_pick(project) {
            (Mode::Current, _) => Ok(Checkout::Current),
            (Mode::Existing, id) => self
                .project_by_id(project)
                .and_then(|p| p.client.worktrees.as_ref())
                .and_then(|ws| ws.iter().find(|w| Some(&w.id) == id.as_ref() && w.outside_project_root != Some(true)))
                .map(|w| Checkout::Existing { path: w.path.clone(), branch: w.branch.clone() })
                .ok_or_else(|| "That worktree is no longer available.".to_owned()),
            (Mode::New, _) => self
                .session.worktrees
                .picks
                .get(project)
                .and_then(|p| p.base.clone())
                .map(Checkout::New)
                .ok_or_else(|| "Pick a base branch for the worktree".to_owned()),
        }
    }

    /// Makes the launch's worktree before its agent starts: `chat/<slug>` when the caller names
    /// it (`branchSlug`), else a random id.
    pub(crate) fn begin_launch_worktree(&mut self, root: &str, base: &str, slug: Option<String>) {
        let Some(project) = self.session.composer.launching.as_ref().map(|l| l.project_id.clone()) else { return };
        let progress = crate::ids::uuid();
        let hex = |n: usize| -> String { crate::ids::uuid().chars().filter(char::is_ascii_hexdigit).take(n).collect() };
        let suffix = slug.is_some().then(|| hex(4));
        let id = slug.unwrap_or_else(|| hex(8));
        if let Some(launch) = &mut self.session.composer.launching {
            launch.worktree_progress = Some(progress.clone());
        }
        self.clear_failed_launch_card(&project);
        self.session.worktrees.launch = Some(LaunchCreate {
            progress,
            project,
            root: root.to_owned(),
            base: base.to_owned(),
            id,
            retry: false,
            path: None,
            seq: self.session.composer.launch_seq,
            suffix,
        });
        self.send_launch_create();
    }

    fn send_launch_create(&mut self) {
        let Some(c) = self.session.worktrees.launch.clone() else { return };
        let (name, branch) = c.names();
        // A fresh begin resets the card for the retry; the failed attempt's lines go.
        self.session.worktrees.ops.insert(c.progress.clone(), Op::begin(Some(branch.clone())));
        let request = wt::CreateRequest {
            project_path: c.root.clone(),
            name,
            branch,
            is_new_branch: true,
            start_ref: Some(c.base.clone()),
        };
        let http = HttpRequest {
            method: Method::Post,
            path: "/worktree/create".into(),
            body: Some(request.body(&c.progress)),
            command_id: Some(crate::ids::uuid()),
        };
        log::info!("[launch] making the chat's worktree (retry: {})", c.retry);
        self.worktree_stream(http, WorktreeFetch::Create { progress: c.progress });
    }

    /// Whether `progress` is the launch's worktree.
    pub(crate) fn is_launch_progress(&self, progress: &str) -> bool {
        self.session.worktrees.launch.as_ref().is_some_and(|c| c.progress == progress)
    }

    pub(crate) fn launch_created_worktree(&mut self, result: Result<Value, HttpError>) {
        let Some(c) = self.session.worktrees.launch.clone() else { return };
        let created = result.and_then(|v| client::http::decode::<wt::Listed>(v));
        let created = match created {
            Ok(created) => created,
            Err(HttpError::Refused { code, .. }) if !c.retry && wt::is_collision(&code) => {
                log::warn!("[launch] worktree name collision ({code}); retrying with -2");
                if let Some(launch) = &mut self.session.worktrees.launch {
                    launch.retry = true;
                }
                return self.send_launch_create();
            }
            Err(e) => {
                let why = format!("Worktree creation failed: {}", crate::worktrees::reason(&e));
                log::warn!("[launch] worktree create failed");
                self.session.worktrees.launch = None;
                if self.session.composer.launch_seq != c.seq || self.session.composer.launching.is_none() {
                    self.session.worktrees.ops.remove(&c.progress);
                    return;
                }
                // The launcher's card shows the failure (`progressStore.finish(id, error)`).
                if let Some(op) = self.session.worktrees.ops.get_mut(&c.progress) {
                    op.finish(Some(why.clone()));
                }
                self.session.worktrees.failed_launch.insert(c.project.clone(), c.progress.clone());
                self.launch_ended();
                self.toast_error(&why, "");
                return;
            }
        };
        if let Some(warning) = &created.warning {
            self.toasts.push(self.now, ui::overlay::ToastKind::Warning, "Worktree created with warnings", Some(warning));
        }
        if let Some(launch) = &mut self.session.worktrees.launch {
            launch.path = Some(created.path.clone());
        }
        // CAP-5: `.worktree-include` files; best effort, the launch goes on either way. The host first
        // links the folders the project shares: a file copied into one would make a real folder of it.
        let symlinks = self.project_by_id(&c.project).and_then(|p| p.client.symlink_dirs.clone()).unwrap_or_default();
        if let Some(op) = self.session.worktrees.ops.get_mut(&c.progress) {
            op.append_line("Copying .worktree-include files\u{2026}");
        }
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/copy-include-files".into(),
            body: Some(json!({ "projectPath": c.root, "worktreePath": created.path, "symlinkDirs": symlinks })),
            command_id: None,
        };
        #[cfg(test)]
        self.session.worktrees.sent.push(request.clone());
        match &mut self.session.host {
            Some(host) => host.request(request, Fetch::Worktree(WorktreeFetch::Include { progress: c.progress })),
            None => self.launch_include_copied(&c.progress, Ok(Value::Null)),
        }
    }

    pub(crate) fn launch_include_copied(&mut self, progress: &str, result: Result<Value, HttpError>) {
        if let Some((project, _)) = self.session.worktrees.abandoned.remove(progress) {
            return self.reconcile_worktrees(&project);
        }
        if let Err(e) = result {
            log::warn!("[launch] copyIncludeFiles failed code={}", crate::worktrees::error_code(&e));
        }
        // A reply of an earlier, called-off launch leaves the current one's slot alone.
        if !self.is_launch_progress(progress) {
            return;
        }
        let Some(c) = self.session.worktrees.launch.take() else { return };
        let Some(path) = c.path.clone() else { return };
        self.reconcile_worktrees(&c.project);
        if let Some(op) = self.session.worktrees.ops.get_mut(progress) {
            op.finish(None);
        }
        if self.session.composer.launch_seq != c.seq || self.session.composer.launching.is_none() {
            log::info!("[launch] the launch was called off; its worktree goes");
            self.session.worktrees.ops.remove(progress);
            return self.remove_launch_worktree(&c.project, &c.root, &path);
        }
        log::info!("[launch] the chat's worktree is ready");
        let (_, branch) = c.names();
        if let Some(launch) = &mut self.session.composer.launching {
            launch.cwd = path.clone();
            launch.worktree = Some(crate::launch::LaunchWorktree { path, branch });
        }
        self.launch_checkout_ready();
    }

    /// Drops the failed worktree card `project`'s launcher showed.
    pub(crate) fn clear_failed_launch_card(&mut self, project: &str) {
        if let Some(progress) = self.session.worktrees.failed_launch.remove(project) {
            self.session.worktrees.ops.remove(&progress);
            self.session.worktrees.collapsed.remove(&progress);
        }
    }

    /// `removeLaunchWorktree`: a called-off launch's new worktree (and its `chat/` branch) goes,
    /// forced, as the desktop's `worktreeApi.remove(root, path, true)`.
    pub(crate) fn remove_launch_worktree(&mut self, project: &str, root: &str, path: &str) {
        log::info!("[launch] removing the worktree of a called-off launch");
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/remove".into(),
            body: Some(json!({ "projectPath": root, "worktreePath": path, "force": true })),
            command_id: Some(crate::ids::uuid()),
        };
        self.worktree_request(request, WorktreeFetch::Remove { project: project.to_owned(), path: path.to_owned() });
    }

    pub(crate) fn launch_worktree_removed(&mut self, project: &str, path: &str, result: Result<Value, HttpError>) {
        if let Err(e) = result {
            log::warn!("[launch] could not remove the worktree of a called-off launch code={}", crate::worktrees::error_code(&e));
            self.toast_error(&format!("Couldn't remove the unused worktree {path}. Remove it from the worktree list."), "");
            return;
        }
        self.reconcile_worktrees(project);
    }

    /// A closed chat's worktree card goes with it.
    pub(crate) fn forget_session_card(&mut self, session: &str) {
        let Some(progress) = self.session.worktrees.session_cards.remove(session) else { return };
        if !self.session.worktrees.session_cards.values().any(|p| *p == progress) && !self.is_launch_progress(&progress) {
            self.session.worktrees.ops.remove(&progress);
            self.session.worktrees.collapsed.remove(&progress);
        }
    }

    /// A chat's tab moved to another session: its card follows.
    pub(crate) fn move_session_card(&mut self, from: &str, to: &str) {
        if from != to
            && let Some(progress) = self.session.worktrees.session_cards.remove(from)
        {
            self.session.worktrees.session_cards.insert(to.to_owned(), progress);
        }
    }

    /// The card of a chat launched into a new worktree.
    pub(crate) fn session_worktree_card(&self, t: &'static Tokens, session: &str) -> Option<El> {
        let progress = self.session.worktrees.session_cards.get(session)?;
        let op = self.session.worktrees.ops.get(progress)?;
        let id = progress.clone();
        let open = !self.session.worktrees.collapsed.contains(progress);
        Some(
            rune::col().w_full().px(4.0).py(4.0).child(ui::chat::worktree_card::card(
                t,
                &format!("worktree-card-{session}"),
                &op.card(),
                &op.lines,
                open,
                move |s: &mut State| s.toggle_worktree_card(&id),
            )),
        )
    }

    /// The card in the launcher while its worktree is made, or after making it failed.
    pub(crate) fn launcher_worktree_card(&self, t: &'static Tokens, project: &str) -> Option<El> {
        let progress = match self.session.worktrees.launch.as_ref().filter(|c| c.project == project) {
            Some(c) => &c.progress,
            None => self.session.worktrees.failed_launch.get(project)?,
        };
        let op = self.session.worktrees.ops.get(progress)?;
        let id = progress.clone();
        let open = !self.session.worktrees.collapsed.contains(progress);
        Some(
            rune::col().w_full().px(8.0).pt(6.0).child(ui::chat::worktree_card::card(
                t,
                "launcher-worktree-card",
                &op.card(),
                &op.lines,
                open,
                move |s: &mut State| s.toggle_worktree_card(&id),
            )),
        )
    }
}
