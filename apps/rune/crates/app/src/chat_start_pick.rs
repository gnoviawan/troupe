//! An empty chat's working-copy pick (`ChatStartContextRow`, `useChatStartPick`,
//! `sendFromChatStart`): the start screen's composer foot holds the launcher's strip (Current
//! checkout, an existing worktree, or a new worktree from a base). Nothing moves while the user
//! picks; the first send applies the pick. When the chat runs elsewhere, it starts again in the
//! picked place through the launcher's path with this message and the same agent, and takes the
//! old chat's tab once it opens; the old empty chat goes.

use std::collections::BTreeMap;

use model::prefs::Worktree;
use model::worktrees as wt;
use serde_json::{Value, json};
use ui::composer::Send;
use ui::composer::view::{Mode, StripMenu, Workspace, WorkspaceAct, WorktreeChoice};

use crate::State;
use crate::launch::{Launch, LaunchWorktree};

/// One empty chat's pick, once the user chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartPick {
    pub mode: Mode,
    pub existing: Option<String>,
    pub base: Option<String>,
    pub open: Option<StripMenu>,
    /// The base came from the base menu: it is kept as picked. A restored base is checked
    /// against the branch list instead, which can be older than the menu's choices.
    pub base_picked: bool,
}

pub type StartPicks = BTreeMap<String, StartPick>;

/// A first send waiting for its project's branch list: the project, and the draft's text and
/// attachments at Send. It goes on only while the draft still holds those and no pick was made
/// meanwhile; otherwise the user sends again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartWaiting {
    pub project: String,
    pub text: String,
    pub attachments: Vec<String>,
}

/// Where an empty chat runs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Here {
    Project,
    Worktree(String),
    /// A folder the project does not list (or no folder known yet).
    Unknown,
}

/// Where the first send of an empty chat runs (`ChatStartTarget`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Stay,
    Move { cwd: String, worktree: Option<LaunchWorktree> },
    NewWorktree { root: String, base: String },
    Blocked(&'static str),
}

/// What the first send of an empty chat did (`ChatStartSend`).
pub(crate) enum StartSend {
    /// The pick changes nothing: send as usual.
    Normal(Send),
    /// The chat starts again in the picked place with this message.
    Restarted,
    /// The pick cannot apply: nothing was sent, the draft stays.
    Blocked,
}

fn same_dir(a: &str, b: &str) -> bool {
    !a.is_empty() && a.trim_end_matches('/') == b.trim_end_matches('/')
}

impl State {
    /// The folder the chat runs in: its own (`chat_cwd`), else the one it launched in.
    fn start_cwd(&self, session: &str) -> Option<String> {
        self.chat_cwd(session).or_else(|| self.session.composer.launched.get(session).map(|l| l.cwd.clone())).filter(|c| !c.is_empty())
    }

    fn chat_worktrees(&self, project: &str) -> Vec<Worktree> {
        self.project_by_id(project).and_then(|p| p.client.worktrees.clone()).unwrap_or_default()
    }

    /// `workingCopyOf(cwd, project)`: the project folder, a listed worktree, or neither.
    fn here(&self, session: &str, project: &str) -> Here {
        let Some(cwd) = self.start_cwd(session) else { return Here::Unknown };
        let root = self.project_by_id(project).and_then(|p| p.path.clone()).unwrap_or_default();
        if same_dir(&cwd, &root) {
            return Here::Project;
        }
        match self.chat_worktrees(project).into_iter().find(|w| same_dir(&w.path, &cwd)) {
            Some(w) => Here::Worktree(w.id),
            None => Here::Unknown,
        }
    }

    fn start_can_use_worktree(&self, project: &str) -> bool {
        self.writes_admitted() && self.project_by_id(project).is_some_and(|p| p.client.is_git_repo == Some(true))
    }

    /// The agent's saved New worktree choice, for a chat in the project folder that the user has
    /// not picked for (`useChatStartPick`'s restore): its base when it applies.
    fn restored_new(&self, session: &str, project: &str) -> Option<String> {
        if self.here(session, project) != Here::Project || !self.start_can_use_worktree(project) {
            return None;
        }
        let config = self.chat_config_id(session)?;
        let Some(crate::controls::SavedPicks::Read(saved)) = self.session.chat.saved_picks.get(&config) else { return None };
        let worktree = saved.get("isolationMode").and_then(serde_json::Value::as_str) == Some("worktree");
        let base = saved.get("baseBranch").and_then(serde_json::Value::as_str).filter(|b| worktree && !b.is_empty())?;
        Some(self.live_base(project, base.to_owned()))
    }

    /// A base the project's local branches no longer have falls back to the default base, as
    /// the launcher's restore does. Until the list is read the base is kept.
    fn live_base(&self, project: &str, base: String) -> String {
        let branches = self.session.worktrees.picks.get(project).map(|p| p.branches.as_slice()).unwrap_or_default();
        if !branches.is_empty() && !branches.contains(&base) {
            return self.default_base(project).unwrap_or(base);
        }
        base
    }

    /// Whether the project's local branches were read, so a New pick's base is checked.
    fn branches_read(&self, project: &str) -> bool {
        self.session.worktrees.picks.get(project).is_some_and(|p| p.branches_read)
    }

    /// What an empty chat's Send would capture now: its project, the draft's text and its
    /// attachments.
    fn start_capture(&self, session: &str, project: &str) -> StartWaiting {
        let draft = self.draft(&crate::composer::Host::Chat(session.to_owned()));
        StartWaiting {
            project: project.to_owned(),
            text: draft.map(|d| d.edit.text.clone()).unwrap_or_default(),
            attachments: draft.map(|d| d.attachments.iter().map(|a| a.id().to_owned()).collect()).unwrap_or_default(),
        }
    }

    /// The first sends that waited for `project`'s branch list go on, unless their draft's text
    /// or attachments changed meanwhile (the user sends again then).
    pub(crate) fn resume_start_sends(&mut self, project: &str) {
        let waiting: Vec<(String, StartWaiting)> =
            self.session.worktrees.start_waiting.iter().filter(|(_, w)| w.project == project).map(|(s, w)| (s.clone(), w.clone())).collect();
        for (session, captured) in waiting {
            self.session.worktrees.start_waiting.remove(&session);
            if self.start_capture(&session, project) != captured {
                log::info!("[chat-start] a waiting first send was dropped: its draft changed");
                continue;
            }
            let host = crate::composer::Host::Chat(session.clone());
            self.session.worktrees.start_resuming = Some(session);
            self.composer_send(&host);
            self.session.worktrees.start_resuming = None;
        }
    }

    /// Whether the chat is starting again elsewhere: its replacement has not opened yet. So is a
    /// teammate's, while they go on with another AI.
    pub(crate) fn restart_pending(&self, session: &str) -> bool {
        self.goes_on_elsewhere(session) || self.session.composer.launching.as_ref().is_some_and(|l| l.replaces.as_deref() == Some(session))
    }

    /// The project's resolved default base, unless its HEAD is detached.
    fn default_base(&self, project: &str) -> Option<String> {
        self.session.worktrees.picks.get(project).and_then(|p| p.info.as_ref()).filter(|i| !i.is_detached).map(|i| i.default_base.clone())
    }

    /// The pick that applies: the user's, else the restored New choice, else where the chat runs
    /// (its worktree, else Current checkout). The flag says whether a send applies it. A New pick
    /// without a base takes the default once the project's base info is read.
    fn start_pick(&self, session: &str, project: &str) -> (StartPick, bool) {
        if let Some(pick) = self.session.worktrees.start_picks.get(session) {
            let mut pick = pick.clone();
            if pick.mode == Mode::New {
                pick.base = match pick.base {
                    Some(base) if pick.base_picked => Some(base),
                    Some(base) => Some(self.live_base(project, base)),
                    None => self.default_base(project),
                };
            }
            return (pick, true);
        }
        if let Some(base) = self.restored_new(session, project) {
            return (StartPick { mode: Mode::New, base: Some(base), ..StartPick::default() }, true);
        }
        let pick = match self.here(session, project) {
            Here::Worktree(id) => StartPick { mode: Mode::Existing, existing: Some(id), ..StartPick::default() },
            _ => StartPick::default(),
        };
        (pick, false)
    }

    /// The strip under an empty chat's composer: None for a folder that is not a git repo (unless
    /// Troupe Connect computer/repo pickers are active), or while the folder is not known.
    pub(crate) fn start_workspace(&self, session: &str, branch: Option<&str>) -> Option<Workspace> {
        let project = self.project_of(&crate::composer::Host::Chat(session.to_owned()))?;
        let p = self.project_by_id(&project)?;
        if self.here(session, &project) == Here::Unknown {
            return None;
        }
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
            .map(|proj| proj.path.clone())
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
        let current_project_label = Some(p.name.clone());
        let (pick, _) = self.start_pick(session, &project);

        if p.client.is_git_repo != Some(true) {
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
                open: pick.open,
                ..Workspace::default()
            });
        }

        let worktrees = self.chat_worktrees(&project);
        let shared = self.session.worktrees.picks.get(&project).cloned().unwrap_or_default();
        Some(Workspace {
            is_git_repo: true,
            computers,
            computer: cm.composer_target_host_id.clone(),
            current_computer_label,
            current_computer,
            repos,
            repo: cm.composer_target_repo.as_ref().map(|r| r.full_name.clone()),
            current_project_label,
            mode: pick.mode,
            existing: pick.existing.clone(),
            existing_reason: wt::existing_reason(&worktrees).map(str::to_owned),
            new_reason: (!self.writes_admitted()).then(|| ui::base::READ_ONLY_SERVER_REASON.to_owned()),
            worktrees: worktrees
                .iter()
                .map(|w| WorktreeChoice { id: w.id.clone(), label: wt::worktree_label(w).to_owned(), disabled: w.outside_project_root == Some(true) })
                .collect(),
            base: pick.base.clone(),
            bases: wt::base_options(shared.info.as_ref(), branch, &shared.branches),
            detached: shared.info.as_ref().is_some_and(|i| i.is_detached),
            open: pick.open,
        })
    }

    /// A press in an empty chat's strip. Only recorded (and saved as the agent's worktree
    /// preference, as the launcher does); the first send applies it.
    pub(crate) fn start_pick_act(&mut self, session: &str, act: WorkspaceAct) {
        let Some(project) = self.project_of(&crate::composer::Host::Chat(session.to_owned())) else { return };
        // A restart under way keeps the place it began with; only closing a menu goes through.
        if self.restart_pending(session) && act != WorkspaceAct::Open(None) {
            return;
        }
        let (mut pick, _) = self.start_pick(session, &project);
        if !matches!(act, WorkspaceAct::Open(_)) && self.session.worktrees.start_waiting.remove(session).is_some() {
            // A new pick drops the send that waited on the old one: the user sends again.
            log::info!("[chat-start] a waiting first send was dropped: the pick changed");
        }
        let admitted = self.writes_admitted();
        match act {
            WorkspaceAct::Open(menu) => {
                if menu.is_some() && pick.mode == Mode::New {
                    // A restored New pick's base menu needs the branch list too.
                    self.fetch_base(&project);
                }
                pick.open = menu;
                self.session.worktrees.start_picks.insert(session.to_owned(), pick);
                return;
            }
            WorkspaceAct::Computer(host_id) => {
                pick.open = None;
                self.troupe_connect.model.composer_target_host_id = host_id;
                self.session.worktrees.start_picks.insert(session.to_owned(), pick);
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
                self.session.worktrees.start_picks.insert(session.to_owned(), pick);
                return;
            }
            WorkspaceAct::Mode(Mode::New) if !admitted => return,
            WorkspaceAct::Mode(next) => {
                pick.open = None;
                pick.mode = next;
                if next == Mode::Existing && pick.existing.is_none() {
                    let here = match self.here(session, &project) {
                        Here::Worktree(id) => Some(id),
                        _ => None,
                    };
                    let first = self.chat_worktrees(&project).into_iter().find(|w| w.outside_project_root != Some(true)).map(|w| w.id);
                    pick.existing = here.or(first);
                }
                if next == Mode::New {
                    let shared = self.session.worktrees.picks.get(&project);
                    if pick.base.is_none() {
                        pick.base = shared.and_then(|p| p.info.as_ref()).filter(|i| !i.is_detached).map(|i| i.default_base.clone());
                    }
                    self.fetch_base(&project);
                }
            }
            WorkspaceAct::Worktree(id) => {
                pick.open = None;
                pick.existing = Some(id);
            }
            WorkspaceAct::Base(base) => {
                pick.open = None;
                pick.base = Some(base);
                pick.base_picked = true;
            }
        }
        log::info!("[chat-start] an empty chat picked {:?}", pick.mode);
        let worktree = pick.mode == Mode::New;
        let patch = json!({ "isolationMode": if worktree { "worktree" } else { "current" }, "baseBranch": pick.base.clone().filter(|_| worktree) });
        self.session.worktrees.start_picks.insert(session.to_owned(), pick);
        if self.start_can_use_worktree(&project)
            && let Some(config) = self.chat_config_id(session)
        {
            self.save_picks(config, patch);
        }
    }

    /// `chatStartTarget`: Current checkout and an existing worktree move the chat only when it
    /// runs elsewhere; New worktree always makes one, where the server admits writes.
    pub(crate) fn start_target(&self, session: &str) -> Target {
        let Some(project) = self.project_of(&crate::composer::Host::Chat(session.to_owned())) else { return Target::Stay };
        let (pick, applies) = self.start_pick(session, &project);
        let Some(root) = self.project_by_id(&project).and_then(|p| p.path.clone()) else { return Target::Stay };
        if !applies {
            return Target::Stay;
        }
        let here = self.here(session, &project);
        match pick.mode {
            Mode::New if !self.start_can_use_worktree(&project) => Target::Stay,
            Mode::New => match pick.base {
                Some(base) => Target::NewWorktree { root, base },
                None => Target::Blocked("Pick a base branch for the new worktree."),
            },
            Mode::Existing => {
                let worktree = self.chat_worktrees(&project).into_iter().find(|w| Some(&w.id) == pick.existing.as_ref());
                match worktree {
                    Some(w) if w.outside_project_root == Some(true) => Target::Blocked("That worktree is no longer available."),
                    None => Target::Blocked("That worktree is no longer available."),
                    Some(w) if here == Here::Worktree(w.id.clone()) => Target::Stay,
                    Some(w) => Target::Move { cwd: w.path.clone(), worktree: Some(LaunchWorktree { path: w.path, branch: w.branch }) },
                }
            }
            Mode::Current if here == Here::Project => Target::Stay,
            Mode::Current => Target::Move { cwd: root, worktree: None },
        }
    }

    /// `sendFromChatStart`: apply an empty chat's pick on its first send.
    pub(crate) fn send_from_chat_start(&mut self, session: &str, send: Send) -> StartSend {
        if self.restart_pending(session) {
            // The chat is about to be replaced and deleted: nothing may go to it meanwhile.
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, crate::launch::STILL_STARTING, Some("Send again once it opens."));
            return StartSend::Blocked;
        }
        if !ui::chat::timeline_empty(&self.session.chat.acp, session) {
            // The chat already started: the pick no longer applies.
            self.session.worktrees.start_picks.remove(session);
            return StartSend::Normal(send);
        }
        let chat_host = crate::composer::Host::Chat(session.to_owned());
        if let Some(dest_host_id) = self.resolve_different_target_host_id() {
            if self.troupe_connect.cross_host_intent.is_some() {
                self.toast_error(crate::settings_troupe_connect::HANDOFF_PENDING, "");
                return StartSend::Blocked;
            }
            let has_local_file = self.draft(&chat_host).is_some_and(|d| {
                d.attachments
                    .iter()
                    .any(|a| matches!(a, ui::composer::Attachment::FileRef { .. }))
            }) || crate::launch::sends_block(&send, "resource_link");
            if has_local_file {
                self.toast_error(
                    "Remove local file attachments before switching computers",
                    "Inline images and pasted text snippets transfer across computers, but local file paths only exist on this computer.",
                );
                return StartSend::Blocked;
            }
            let target_repo = self.troupe_connect.model.composer_target_repo.clone();
            let (preferred_agent_id, preferred_agent_name) = match self.shown_agent(&chat_host) {
                Some(agent) => (Some(agent.id.clone()), Some(agent.name.clone())),
                None => (None, None),
            };
            let (make_worktree, base_branch) = match self.project_of(&chat_host) {
                Some(project) => {
                    let (pick, _) = self.start_pick(session, &project);
                    match (&target_repo, pick.mode == Mode::New) {
                        (_, false) => (false, None),
                        // `launchBaseBranch`: the picked base names a branch of the open project.
                        (Some(repo), true) => (true, Some(repo.default_branch.clone()).filter(|b| !b.is_empty())),
                        (None, true) => (true, pick.base),
                    }
                }
                None => (false, None),
            };
            let computer = self.host_switcher.active_host_id.clone();
            let draft = self.draft_mut(&chat_host);
            let source = crate::settings_troupe_connect::SourceDraft {
                computer,
                host: chat_host.clone(),
                edit: draft.edit.clone(),
                attachments: draft.attachments.clone(),
            };
            draft.edit.clear();
            draft.attachments.clear();
            self.session.worktrees.start_picks.remove(session);
            self.troupe_connect.model.composer_target_host_id = None;
            self.troupe_connect.model.composer_target_repo = None;
            self.troupe_connect.cross_host_intent =
                Some(crate::settings_troupe_connect::CrossHostLaunchIntent {
                    target_host_id: dest_host_id.clone(),
                    send,
                    source: Some(source),
                    repo: target_repo,
                    preferred_agent_id,
                    preferred_agent_name,
                    make_worktree,
                    base_branch,
                    expires_at: self.now + crate::settings_troupe_connect::CROSS_HOST_INTENT_TTL_S,
                });
            self.troupe_connect_switch_to_host(&dest_host_id);
            return StartSend::Restarted;
        }
        if let Some(target_repo) = self.troupe_connect.model.composer_target_repo.clone() {
            let Some(project) = self.project_of(&chat_host) else {
                return StartSend::Normal(send);
            };
            let config = self.restart_config_id(session);
            let found = config.as_ref().and_then(|id| {
                self.session.composer
                    .agents
                    .iter()
                    .find(|a| &a.id == id)
                    .map(|a| (a.id.clone(), a.raw.clone()))
            });
            let Some((config_id, stored)) = found else {
                if config.is_some() && !self.session.composer.agents_read {
                    self.toasts.push(
                        self.now,
                        ui::overlay::ToastKind::Info,
                        "The agent is still loading",
                        Some("Send again once it's ready."),
                    );
                    return StartSend::Blocked;
                }
                if config.is_some() {
                    self.toast_error(
                        "This chat's agent is no longer available",
                        "Pick another agent, then send again.",
                    );
                    return StartSend::Blocked;
                }
                return StartSend::Normal(send);
            };
            if self.session.composer.launching.is_some() {
                self.toasts.push(
                    self.now,
                    ui::overlay::ToastKind::Info,
                    crate::launch::STILL_STARTING,
                    Some("Send again once it opens."),
                );
                return StartSend::Blocked;
            }
            let (pick, _) = self.start_pick(session, &project);
            // `launchBaseBranch`: the picked base names a branch of the open project, not the repo.
            let (make_worktree, worktree_base) = if pick.mode == Mode::New {
                (true, Some(target_repo.default_branch.clone()).filter(|b| !b.is_empty()))
            } else {
                (false, None)
            };
            match self.shown_restart_picks(session, &config_id) {
                Some(picks) => {
                    self.session.composer.restart_shown.insert(session.to_owned(), picks);
                }
                None => {
                    self.session.composer.restart_shown.remove(session);
                }
            }
            let spawn = json!({
                "config": crate::launch::spawn_config(&stored),
                "projectId": project,
            });
            self.troupe_connect.model.composer_target_repo = None;
            self.session.composer.launch_seq += 1;
            let seq = self.session.composer.launch_seq;
            self.troupe_connect.launch_source_project_id = Some(project.clone());
            self.session.composer.launching = Some(Launch {
                project_id: project,
                config_id,
                cwd: String::new(),
                send,
                pane: None,
                spawn,
                worktree_progress: None,
                worktree: None,
                handoff: None,
                replaces: Some(session.to_owned()),
                saved: None,
            });
            log::info!(
                "[chat-start] preparing GitHub repository {} for empty chat (seq={seq})",
                target_repo.full_name
            );
            self.troupe_connect_begin_repo_prep(
                seq,
                &target_repo.full_name,
                Some(target_repo.default_branch.as_str()),
                make_worktree,
                worktree_base,
                Some(target_repo.clone()),
            );
            return StartSend::Restarted;
        }
        let (cwd, worktree, new_base) = match self.start_target(session) {
            Target::Stay => match self.empty_chat_moves(session) {
                Some((cwd, worktree)) => (cwd, worktree, None),
                None => {
                    self.session.worktrees.start_picks.remove(session);
                    return StartSend::Normal(send);
                }
            },
            Target::Blocked(why) => {
                log::warn!("[chat-start] an empty chat's pick cannot apply");
                self.toast_error(why, "");
                return StartSend::Blocked;
            }
            Target::Move { cwd, worktree } => (cwd, worktree, None),
            Target::NewWorktree { root, base } => (root.clone(), None, Some((root, base))),
        };
        let Some(project) = self.project_of(&crate::composer::Host::Chat(session.to_owned())) else { return StartSend::Normal(send) };
        if new_base.is_some() && !self.branches_read(&project) && self.session.worktrees.start_resuming.as_deref() == Some(session) {
            // The list could not be read: a saved base cannot be checked, so nothing is made.
            log::warn!("[chat-start] the branch list could not be read; the first send was kept");
            self.toast_error("Couldn't read the branches", "Pick a base branch, then send again.");
            return StartSend::Blocked;
        }
        if new_base.is_some() && !self.branches_read(&project) {
            // A restored base may be gone: read the branch list first, then send again.
            let captured = self.start_capture(session, &project);
            log::info!("[chat-start] an empty chat's new worktree waits for the branch list");
            self.session.worktrees.start_waiting.insert(session.to_owned(), captured);
            self.fetch_base(&project);
            return StartSend::Blocked;
        }
        let config = self.restart_config_id(session);
        let found = config.as_ref().and_then(|id| self.session.composer.agents.iter().find(|a| &a.id == id).map(|a| (a.id.clone(), a.raw.clone())));
        let Some((config_id, stored)) = found else {
            if config.is_some() && !self.session.composer.agents_read {
                // The agent's settings are still being read: starting again needs them, and
                // sending in place would drop the pick. The draft stays.
                log::info!("[chat-start] an empty chat's first send waits for the agent's settings");
                self.toasts.push(self.now, ui::overlay::ToastKind::Info, "The agent is still loading", Some("Send again once it's ready."));
                return StartSend::Blocked;
            }
            if config.is_some() {
                // The list was read and no longer has this chat's agent: it cannot start again
                // in the picked place, and sending in place would drop the pick.
                log::warn!("[chat-start] an empty chat's agent is not in the agent list; the first send was kept");
                self.toast_error("This chat's agent is no longer available", "Pick another agent, then send again.");
                return StartSend::Blocked;
            }
            log::warn!("[chat-start] an empty chat has no agent config; sent in place");
            return StartSend::Normal(send);
        };
        if self.session.composer.launching.is_some() {
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, crate::launch::STILL_STARTING, Some("Send again once it opens."));
            return StartSend::Blocked;
        }
        let spawn = json!({ "config": crate::launch::spawn_config(&stored), "projectId": project });
        match self.shown_restart_picks(session, &config_id) {
            Some(picks) => {
                log::info!("[chat-start] an empty chat keeps the options on screen");
                self.session.composer.restart_shown.insert(session.to_owned(), picks);
            }
            None => {
                self.session.composer.restart_shown.remove(session);
            }
        }
        self.troupe_connect.launch_source_project_id = Some(project.clone());
        let launch = Launch { project_id: project, config_id, cwd, send, pane: None, spawn, worktree_progress: None, worktree, handoff: None, replaces: Some(session.to_owned()), saved: None };
        log::info!(
            "[chat-start] an empty chat starts again ({})",
            if new_base.is_some() { "new worktree" } else { "moved to the picked folder" }
        );
        self.session.composer.launching = Some(launch);
        self.session.composer.launch_seq += 1;
        match new_base {
            Some((root, base)) => self.begin_launch_worktree(&root, &base, None),
            None => self.launch_spawn(),
        }
        StartSend::Restarted
    }

    /// The new chat opened: it takes the old empty chat's tab (or removes the old tab from the
    /// originating project's parked tree and opens the new tab in the target project), its draft
    /// goes, and the old chat is closed and forgotten (`discardEmptyChat`).
    pub(crate) fn chat_start_replaced(
        &mut self,
        old: &str,
        new: &str,
        source_project: &str,
        target_project: &str,
    ) {
        let host = crate::composer::Host::Chat(old.to_owned());
        let held = self.session.composer.saved.by_host.get_mut(&host).and_then(|s| s.held.take());
        let draft = self.draft_mut(&host);
        draft.edit.clear();
        let sent = std::mem::take(&mut draft.attachments);
        self.register_sent_temps(new, &sent);
        if source_project == target_project {
            self.session.workspace
                .step(model::workspace::Event::RemapAgentChatSession(
                    old.to_owned(),
                    new.to_owned(),
                    None,
                ));
        } else {
            self.session.workspace.step(model::workspace::Event::RemoveTab(
                model::workspace::agent_chat_tab_id(old),
            ));
            if self.session.workspace.project() == Some(target_project) {
                self.session.workspace
                    .step(model::workspace::Event::AddAgentChatTab(new.to_owned(), None));
            }
        }
        self.session.worktrees.start_picks.remove(old);
        self.session.composer.replaced.insert(old.to_owned(), new.to_owned());
        if let Some(text) = held {
            // A saved draft that came back after Send is not lost with the old chat.
            self.restore_saved_text(&crate::composer::Host::Chat(new.to_owned()), &text);
        }
        log::info!("[chat-start] the new chat took the empty chat's tab");
        self.acp_step(model::acp::Event::CloseSession(old.to_owned()));
        // #2529: the host deletes the record only while it has no messages, so a chat
        // another client sent to in the meantime stays.
        let payload = serde_json::json!({ "sessionId": old, "onlyIfEmpty": true });
        self.call(
            troupe_protocol::ws::WsRequestType::DeleteSession,
            payload,
            crate::sync::Pending::DiscardEmptyChat(old.to_owned()),
        );
    }

    /// The host answered the empty-chat discard: a kept chat stays; otherwise the rest of the
    /// delete runs (`deleteHistorySession`). A failure only logs, like `discardEmptyChat`.
    pub(crate) fn empty_chat_discard_settled(&mut self, old: &str, result: Result<Option<serde_json::Value>, troupe_protocol::ws::WsError>) {
        match result {
            Ok(reply) if reply.as_ref().and_then(|r| r.get("kept")).and_then(serde_json::Value::as_bool) == Some(true) => {
                log::info!("[chat-start] kept the old chat: it has messages from another client");
            }
            Ok(_) => self.acp_step(model::acp::Event::DeleteHistorySession(old.to_owned())),
            // An older host refuses the unknown `onlyIfEmpty` field; it gets the plain delete.
            Err(e) if e.code == "unsupported" => self.acp_step(model::acp::Event::DeleteHistorySession(old.to_owned())),
            Err(e) => log::warn!("[chat-start] could not discard the empty chat: {}: {}", e.code, e.message),
        }
    }

    /// An empty chat that armed another agent remembers it at the pick (`replaceEmptyChat`,
    /// `rememberNewChatAgent`), as React does: the next launcher starts on it even before this
    /// chat sends. The armed target is written even before the composer's agent list loads: the
    /// model accepted the arm, so it is a real pick. A started chat leaves the new-chat agent
    /// alone.
    pub(crate) fn remember_armed_agent(&mut self, session: &str) {
        if !ui::chat::timeline_empty(&self.session.chat.acp, session) {
            return;
        }
        let Some(armed) = self.armed_config(session) else { return };
        if self.chat_config_id(session).as_deref() != Some(armed.as_str()) {
            self.remember_new_chat_agent(&armed);
        }
    }

    /// An empty chat that gives its armed switch up (the chat's own agent picked again,
    /// Cancel, or a model of the chat's agent) returns to that agent, and React remembers it
    /// then too (`replaceEmptyChat(configId)`): the next launcher starts on the agent this chat
    /// will actually run. Nothing is written when the new-chat agent already is that agent.
    pub(crate) fn remember_cancelled_switch(&mut self, session: &str) {
        if !ui::chat::timeline_empty(&self.session.chat.acp, session) {
            return;
        }
        let Some(config_id) = self.chat_config_id(session) else { return };
        if self.session.composer.picked.as_deref() == Some(config_id.as_str()) {
            return;
        }
        self.remember_new_chat_agent(&config_id);
    }

    /// Where an empty chat starts again on the agent that was picked for it (`replaceEmptyChat`):
    /// the place it runs in. It has nothing to hand over, so no switch is recorded and its
    /// transcript opens without a separator. None without a picked agent, or with messages waiting.
    fn empty_chat_moves(&self, session: &str) -> Option<(String, Option<LaunchWorktree>)> {
        let armed = self.armed_config(session)?;
        let acp = &self.session.chat.acp;
        if acp.prompt_queues.get(session).is_some_and(|q| !q.is_empty()) {
            return None;
        }
        self.session.composer.agents.iter().find(|agent| agent.id == armed)?;
        let project = self.project_of(&crate::composer::Host::Chat(session.to_owned()))?;
        let cwd = self.start_cwd(session)?;
        let worktree = match self.here(session, &project) {
            Here::Project => None,
            Here::Worktree(id) => self.chat_worktrees(&project).into_iter().find(|w| w.id == id).map(|w| LaunchWorktree { path: w.path, branch: w.branch }),
            // The worktrees aren't listed yet: the chat's own record names its one.
            Here::Unknown => {
                let recorded = |key: &str| acp.sessions.get(session)?.rest.get(key)?.as_str().filter(|v| !v.is_empty()).map(str::to_owned);
                recorded("worktreePath").map(|path| LaunchWorktree { path, branch: recorded("worktreeBranch").unwrap_or_default() })
            }
        };
        log::info!("[chat-start] an empty chat starts on the agent that was picked");
        Some((cwd, worktree))
    }

    /// The agent the restart starts: an armed switch's target when that agent is listed,
    /// otherwise the chat's own (`chatConfigId`).
    fn restart_config_id(&self, session: &str) -> Option<String> {
        if let Some(armed) = self.armed_config(session)
            && self.session.composer.agents.iter().any(|agent| agent.id == armed)
        {
            return Some(armed);
        }
        self.chat_config_id(session)
    }

    /// `shownOptions` then `optionsToPending`: what the empty chat's chips show, so the new
    /// session does not fall back to the agent's saved record.
    fn shown_restart_picks(&self, session: &str, config_id: &str) -> Option<Value> {
        let sess = self.session.chat.acp.sessions.get(session)?;
        let armed = self.armed_config(session);
        // The picks are the armed agent's: not for the chat's own, when that agent is gone.
        let pending = sess.rest.get("switching").and_then(|sw| sw.get("pendingOptions")).filter(|p| p.is_object() && armed.as_deref().is_none_or(|a| a == config_id));
        let (models, modes, options) = if armed.as_deref() == Some(config_id) {
            let cache = self.session.chat.acp.agent_options_cache.get(config_id);
            (
                cache.and_then(|c| c.get("models")).filter(|v| !v.is_null()).cloned(),
                cache.and_then(|c| c.get("modes")).filter(|v| !v.is_null()).cloned(),
                cache.and_then(|c| c.get("configOptions")).and_then(Value::as_array).cloned().unwrap_or_default(),
            )
        } else {
            (
                sess.rest.get("models").filter(|v| !v.is_null()).cloned(),
                sess.rest.get("modes").filter(|v| !v.is_null()).cloned(),
                sess.rest.get("configOptions").and_then(Value::as_array).cloned().unwrap_or_default(),
            )
        };
        let (models, modes, options) = overlay_pending(models, modes, options, pending);
        with_unlisted(picks_of(models.as_ref(), modes.as_ref(), &options), (lists(models.as_ref(), "availableModels"), lists(modes.as_ref(), "availableModes"), &options), pending)
    }
}

/// Paint `pendingOptions` on the lists the chips read (`overlayPendingLauncherOptions`).
fn overlay_pending(mut models: Option<Value>, mut modes: Option<Value>, mut options: Vec<Value>, pending: Option<&Value>) -> (Option<Value>, Option<Value>, Vec<Value>) {
    let Some(pending) = pending else {
        return (models, modes, options);
    };
    if let Some(id) = pending.get("modelId").and_then(Value::as_str).filter(|id| !id.is_empty()) {
        if let Some(map) = models.as_mut().and_then(Value::as_object_mut) {
            map.insert("currentModelId".into(), json!(id));
        }
        for option in &mut options {
            if option.get("category").and_then(Value::as_str) != Some(model::selector::MODEL_CATEGORY) {
                continue;
            }
            let listed = model::selector::flatten_config_option_values(option).iter().any(|entry| entry.value == id);
            if listed {
                option["currentValue"] = json!(id);
            }
        }
    }
    if let Some(id) = pending.get("modeId").and_then(Value::as_str).filter(|id| !id.is_empty())
        && let Some(map) = modes.as_mut().and_then(Value::as_object_mut)
    {
        map.insert("currentModeId".into(), json!(id));
    }
    if let Some(values) = pending.get("configValues").and_then(Value::as_object) {
        for option in &mut options {
            let Some(id) = option.get("id").and_then(Value::as_str) else { continue };
            let Some(stored) = values.get(id).and_then(Value::as_str) else { continue };
            if let Some(wire) = model::selector::wire_config_value(option, stored) {
                option["currentValue"] = wire;
            }
        }
    }
    (models, modes, options)
}

/// Whether an agent's `models` or `modes` name any: an empty list tells nothing about a pick.
fn lists(of: Option<&Value>, key: &str) -> bool {
    of.and_then(|v| v.get(key)).and_then(Value::as_array).is_some_and(|all| !all.is_empty())
}

/// `shown` with the pending picks this client has no list for: an agent it never ran has none, and
/// its picks go to the new chat as they are, as a switch sends them.
fn with_unlisted(shown: Option<Value>, (models, modes, options): (bool, bool, &[Value]), pending: Option<&Value>) -> Option<Value> {
    let Some(pending) = pending else { return shown };
    let mut picks = shown.unwrap_or_else(|| json!({ "modelId": null, "modeId": null, "configValues": {} }));
    let model_option = options.iter().any(|o| o.get("category").and_then(Value::as_str) == Some(model::selector::MODEL_CATEGORY));
    for (key, listed) in [("modelId", models || model_option), ("modeId", modes)] {
        if !listed && picks[key].is_null() && let Some(id) = pending.get(key).and_then(Value::as_str).filter(|id| !id.is_empty()) {
            picks[key] = json!(id);
        }
    }
    for (id, value) in pending.get("configValues").and_then(Value::as_object).into_iter().flatten() {
        if !options.iter().any(|o| o.get("id").and_then(Value::as_str) == Some(id)) {
            picks["configValues"][id] = value.clone();
        }
    }
    let any = !picks["modelId"].is_null() || !picks["modeId"].is_null() || picks["configValues"].as_object().is_some_and(|values| !values.is_empty());
    any.then_some(picks)
}

/// The displayed model, mode and option values as saved picks.
fn picks_of(models: Option<&Value>, modes: Option<&Value>, options: &[Value]) -> Option<Value> {
    let picks = model::acp::shown_picks(models, modes, options);
    if picks.model_id.is_none() && picks.mode_id.is_none() && picks.config_values.is_none() {
        return None;
    }
    Some(json!({ "modelId": picks.model_id, "modeId": picks.mode_id, "configValues": picks.config_values.unwrap_or_default() }))
}
