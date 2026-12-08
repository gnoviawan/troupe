//! GitHub hand-offs and sign-in. The Agent actions bar's Start working, Ask and Review start
//! an agent chat through the launch path (`runGithubHandoff`); every chat is linked to its item
//! in the project's `github/chat-links/<project>` list (`github-chat-links-store.ts`), which
//! the item tab's Linked chats reads (`useGithubLinkedChats`). Ask and Review reopen their
//! chat, and their turns carry the CAP-6 read-only guard. Sign in opens a terminal in the
//! project and types the host's `gh auth login` command into its shell
//! (`openGithubSignInTerminal`).

use std::collections::HashMap;

use client::CallId;
use client::http::{HttpError, HttpRequest, Method};
use model::github::handoff::{self as ho, Action, ChatLink, GuardedItem};
use model::github::{ItemDetail, ItemRef};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::composer::Send;
use ui::overlay::ToastKind;

use crate::State;
use crate::composer::Host;
use crate::worktrees::WorktreeFetch;

/// `SHELL_READY_TIMEOUT_MS`: how long to wait for the new shell's first output before typing.
const SHELL_READY_SECS: f64 = 1.5;
/// The sign-in terminal's tab name.
pub const SIGN_IN_TAB: &str = "GitHub sign-in";
const SIGN_IN_FAILED: &str = "Could not open a terminal to sign in";
const LINKS_UNREADABLE: &str = "Couldn't read this project's linked chats. Try again.";

/// `PersistenceKeys.githubChatLinks` (device scope).
fn links_key(project: &str) -> String {
    format!("github/chat-links/{project}")
}

/// A links read or write, by project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinksCall {
    Read(String),
    Write(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hydration {
    Reading,
    Read,
}

/// A hand-off waiting on the project's links read, or on the default branch for its worktree.
#[derive(Clone, Debug, PartialEq)]
struct Wait {
    project: String,
    at: ItemRef,
    action: Action,
    base: bool,
    /// Fix CI's checks or Resolve comments' chosen threads.
    work: Option<crate::github_handoff_pr::PrWork>,
}

/// The sign-in terminal: being spawned, then waiting for its shell's first output.
#[derive(Clone, Debug, PartialEq)]
enum SignIn {
    Spawning {
        call: CallId,
        command: String,
    },
    Typing {
        terminal: String,
        command: String,
        since: f64,
    },
}

/// What a hand-off's launch carries past the plain launcher's.
#[derive(Clone, Debug, PartialEq)]
pub struct HandoffLaunch {
    /// The link to write once the chat exists; its session id is filled in then.
    pub link: ChatLink,
    /// The item tab the bar's spinner shows on.
    pub item_key: String,
    /// Left in the new chat's composer, unsent (Start's prompt, Ask's question).
    pub draft: Option<String>,
    /// The launch's send is the chat's first turn (Review, Fix CI, Resolve comments).
    pub sends: bool,
    /// Fix CI and Resolve comments: the PR checkout (and log reads) between the new worktree
    /// and the agent, which build the first turn.
    pub pr: Option<crate::github_handoff_pr::PrStep>,
}

#[derive(Default)]
pub struct HandoffUi {
    links: HashMap<String, Vec<ChatLink>>,
    hydration: HashMap<String, Hydration>,
    wait: Option<Wait>,
    sign_in: Option<SignIn>,
    /// Projects whose last links write failed and was sent again once.
    rewritten: std::collections::HashSet<String>,
    /// The Resolve comments picker: its item and the threads switched on.
    pub(crate) resolve: Option<crate::github_handoff_pr::ResolvePick>,
    /// PR step requests made with no host link, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(crate::github_handoff_pr::HandoffFetch, HttpRequest)>,
}

/// One row of an item's Linked chats.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedChat {
    pub link: ChatLink,
    /// The chat's title; empty when it has none yet.
    pub title: String,
    pub running: bool,
}

impl State {
    /// The project's links as this client holds them.
    pub(crate) fn github_links(&self, project: &str) -> &[ChatLink] {
        self.github
            .handoff
            .links
            .get(project)
            .map_or(&[], Vec::as_slice)
    }

    fn chat_exists(&self, session_id: &str) -> bool {
        self.chats.get(session_id).is_some() || self.chat.acp.sessions.contains_key(session_id)
    }

    /// `useGithubLinkedChats`: the chats started from `item_id`, newest first; chats that were
    /// deleted drop out.
    pub fn github_linked_chats(&self, project: &str, item_id: &str) -> Vec<LinkedChat> {
        ho::linked_to(self.github_links(project), item_id)
            .into_iter()
            .filter(|l| self.chat_exists(&l.session_id))
            .map(|l| LinkedChat {
                link: l.clone(),
                title: self
                    .chats
                    .get(&l.session_id)
                    .map(|c| c.label().to_owned())
                    .unwrap_or_default(),
                running: ui::chat::turn_active(&self.chat.acp, &l.session_id),
            })
            .collect()
    }

    /// Reads the project's links once (`hydrateGithubChatLinks`); a failed read is tried again
    /// on the next call.
    pub(crate) fn github_hydrate_links(&mut self, project: &str) {
        if self.github.handoff.hydration.contains_key(project) {
            return;
        }
        self.github
            .handoff
            .hydration
            .insert(project.to_owned(), Hydration::Reading);
        let key = self.device_key(&links_key(project));
        self.call(
            troupe_protocol::ws::WsRequestType::StoreRead,
            json!({ "key": key }),
            crate::sync::Pending::GithubLinks(LinksCall::Read(project.to_owned())),
        );
    }

    fn links_read(&self, project: &str) -> bool {
        self.github.handoff.hydration.get(project) == Some(&Hydration::Read)
    }

    pub(crate) fn github_links_replied(
        &mut self,
        call: LinksCall,
        result: Result<Option<Value>, WsError>,
    ) {
        let project = match call {
            LinksCall::Write(project) => {
                match result {
                    Ok(_) => {
                        self.github.handoff.rewritten.remove(&project);
                        log::info!("[github] chat links saved");
                    }
                    // One more try with the list as it is now; a second failure is left to the
                    // next link change, which writes the whole list again.
                    Err(e) if self.github.handoff.rewritten.insert(project.clone()) => {
                        log::warn!(
                            "[github] saving the chat links failed: {}; trying again",
                            e.code
                        );
                        self.github_write_links(&project);
                    }
                    Err(e) => {
                        log::warn!("[github] saving the chat links failed again: {}", e.code);
                        self.toast_error("Couldn't save this project's linked chats", "");
                    }
                }
                return;
            }
            LinksCall::Read(project) => project,
        };
        match result {
            Ok(reply) => {
                let persisted = crate::sync::stored_value(reply)
                    .map(|v| ho::parse_links(&v))
                    .unwrap_or_default();
                let live = self.github_links(&project).to_vec();
                let merged = ho::merge_hydrated(persisted, &live);
                log::info!("[github] {} chat links read", merged.len());
                self.set_links(&project, merged);
                self.github
                    .handoff
                    .hydration
                    .insert(project.clone(), Hydration::Read);
            }
            Err(e) => {
                log::warn!("[github] reading the chat links failed: {}", e.code);
                self.github.handoff.hydration.remove(&project);
            }
        }
        let waiting = self
            .github
            .handoff
            .wait
            .clone()
            .filter(|w| w.project == project && !w.base);
        if let Some(w) = waiting {
            self.github.handoff.wait = None;
            if self.links_read(&project) {
                self.github_handoff_go(&w.project, &w.at, w.action, w.work);
            } else {
                self.toast_error(LINKS_UNREADABLE, "");
            }
        }
    }

    /// Holds `links` for `project` and keeps the read-only guards of its Ask and Review chats.
    fn set_links(&mut self, project: &str, links: Vec<ChatLink>) {
        for link in &links {
            if let Some(guard) = link.guard() {
                self.chat
                    .acp
                    .book
                    .read_only_guards
                    .insert(link.session_id.clone(), guard);
            }
        }
        self.github.handoff.links.insert(project.to_owned(), links);
    }

    /// The store's `link`: held, then the whole list written.
    fn github_link(&mut self, project: &str, link: ChatLink) {
        let next = ho::link(self.github_links(project), link);
        self.set_links(project, next);
        self.github_write_links(project);
    }

    fn github_write_links(&mut self, project: &str) {
        let value =
            serde_json::to_value(self.github_links(project)).unwrap_or(Value::Array(Vec::new()));
        self.write(
            &links_key(project),
            value,
            crate::sync::Pending::GithubLinks(LinksCall::Write(project.to_owned())),
        );
    }

    /// A chat deleted from the rail: its links go (`unlink`), so it never lists again.
    pub(crate) fn github_unlink_chat(&mut self, session_id: &str) {
        let projects: Vec<String> = self
            .github
            .handoff
            .links
            .iter()
            .filter(|(_, links)| links.iter().any(|l| l.session_id == session_id))
            .map(|(p, _)| p.clone())
            .collect();
        self.chat.acp.book.read_only_guards.remove(session_id);
        for project in projects {
            let next = ho::unlink(self.github_links(&project), session_id);
            self.set_links(&project, next);
            self.github_write_links(&project);
        }
    }

    /// The hand-off running for the item tab `key`, for the bar's spinner.
    pub fn github_handoff_running(&self, key: &str) -> Option<Action> {
        if let Some(w) = &self.github.handoff.wait {
            return (model::github::item_key(&w.at.cwd, w.at.repo, w.at.number) == key)
                .then_some(w.action);
        }
        let h = self.composer.launching.as_ref()?.handoff.as_ref()?;
        (h.item_key == key).then_some(h.link.action)
    }

    /// Whether a hand-off or another launch is under way: the bar's buttons are off.
    pub fn github_handoff_busy(&self) -> bool {
        self.github.handoff.wait.is_some() || self.composer.launching.is_some()
    }

    /// The bar's button: Resolve comments opens its thread picker first; Fix CI takes the
    /// current head's checks.
    pub fn github_handoff(&mut self, at: &ItemRef, action: Action) {
        let work = match action {
            Action::ResolveComments => return self.github_open_resolve(at),
            Action::FixCi => match self.github_current_checks(at) {
                Some(checks) => Some(crate::github_handoff_pr::PrWork::FixCi(checks)),
                None => return log::warn!("[github] Fix CI has no checks for the current head"),
            },
            _ => None,
        };
        self.github_handoff_with(at, action, work);
    }

    /// `runGithubHandoff`. Never fails loudly past a toast.
    pub(crate) fn github_handoff_with(
        &mut self,
        at: &ItemRef,
        action: Action,
        work: Option<crate::github_handoff_pr::PrWork>,
    ) {
        if self.github_handoff_busy() {
            log::info!("[github] a hand-off waits: another launch runs");
            self.toasts.push(
                self.now,
                ToastKind::Info,
                "A chat is still starting",
                Some("Try again once it opens."),
            );
            return;
        }
        let Some(project) = self.active_project().map(|p| p.id.clone()) else {
            return;
        };
        log::info!("[github] hand-off {action:?} started");
        if !self.links_read(&project) {
            // Before any link is written: a write replaces the persisted list.
            self.github.handoff.wait = Some(Wait {
                project: project.clone(),
                at: at.clone(),
                action,
                base: false,
                work,
            });
            self.github_hydrate_links(&project);
            return;
        }
        self.github_handoff_go(&project, at, action, work);
    }

    fn github_handoff_go(
        &mut self,
        project: &str,
        at: &ItemRef,
        action: Action,
        work: Option<crate::github_handoff_pr::PrWork>,
    ) {
        let Some(detail) = self.github.cache.item(at).and_then(|r| r.data.clone()) else {
            return log::warn!("[github] hand-off {action:?} has no item loaded");
        };
        let item_id = ho::item_identity(&detail.repo, at.number);
        // A review reads one head: after a push, Review starts over on the new code.
        let head_sha = (action == Action::Review)
            .then(|| detail.pr.as_ref().map(|p| p.head_sha.clone()))
            .flatten();
        if action.reopens()
            && let Some(existing) = ho::reopen_target(
                self.github_links(project),
                &item_id,
                action,
                head_sha.as_deref(),
                |s| self.chat_exists(s),
            )
        {
            let session = existing.session_id.clone();
            log::info!("[github] hand-off {action:?} reopened its chat");
            return self.open_chat(&session);
        }
        if self.composer.agents.is_empty() {
            log::warn!("[github] hand-off {action:?} has no configured agent");
            return self.toast_error(
                "Set up an agent first",
                "Pick an agent for a new chat, then try again.",
            );
        }
        if !action.in_new_worktree() {
            return self.handoff_launch(project, at, &detail, action, None, None);
        }
        let Some(root) = self.project_by_id(project).and_then(|p| p.path.clone()) else {
            return;
        };
        self.github.handoff.wait = Some(Wait {
            project: project.to_owned(),
            at: at.clone(),
            action,
            base: true,
            work,
        });
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/resolve-base-branch".into(),
            body: Some(json!({ "projectPath": root })),
            command_id: None,
        };
        self.worktree_request(request, WorktreeFetch::HandoffBase);
    }

    /// The project's default branch for a Start's new worktree.
    pub(crate) fn github_handoff_base(&mut self, result: Result<Value, HttpError>) {
        let Some(w) = self.github.handoff.wait.take().filter(|w| w.base) else {
            return;
        };
        let base = result.and_then(client::http::decode::<model::worktrees::BaseInfo>);
        let Ok(info) = base else {
            log::error!(
                "[github] hand-off {:?} could not resolve a base branch",
                w.action
            );
            return self.toast_error(
                "Couldn't find the project's default branch for a new worktree",
                "",
            );
        };
        let Some(detail) = self.github.cache.item(&w.at).and_then(|r| r.data.clone()) else {
            return;
        };
        self.handoff_launch(
            &w.project,
            &w.at,
            &detail,
            w.action,
            Some(info.default_base),
            w.work,
        );
    }

    /// Starts the hand-off's chat: in the item tab's working copy, or in a new worktree off
    /// `base` (named after the issue for Start).
    fn handoff_launch(
        &mut self,
        project: &str,
        at: &ItemRef,
        detail: &ItemDetail,
        action: Action,
        base: Option<String>,
        work: Option<crate::github_handoff_pr::PrWork>,
    ) {
        let picked = self.composer.picked.clone();
        let agents = &self.composer.agents;
        let Some((config_id, config)) = picked
            .and_then(|id| agents.iter().find(|a| a.id == id))
            .or_else(|| agents.first())
            .map(|a| (a.id.clone(), crate::launch::spawn_config(&a.raw)))
        else {
            return;
        };
        let (draft, first) = match (action, &detail.pr) {
            (Action::Start, _) => (Some(ho::render(&ho::start_issue_prompt(detail))), None),
            (Action::Ask, _) => (Some(ho::ask_draft(at.kind).to_owned()), None),
            (Action::Review, Some(pr)) => {
                (None, Some(ho::render(&ho::review_pr_prompt(detail, pr))))
            }
            (Action::FixCi | Action::ResolveComments, Some(_)) if work.is_some() => (None, None),
            _ => return log::warn!("[github] hand-off {action:?} has nothing to start"),
        };
        let pr = work
            .map(|work| crate::github_handoff_pr::PrStep::new(work, detail.clone(), at.clone()));
        let item_id = ho::item_identity(&detail.repo, at.number);
        let head_sha = (action == Action::Review)
            .then(|| detail.pr.as_ref().map(|p| p.head_sha.clone()))
            .flatten();
        let link = ChatLink {
            session_id: String::new(),
            action,
            item_id,
            item: GuardedItem {
                repo: detail.repo.clone(),
                kind: at.kind,
                number: at.number,
            },
            created_at: String::new(),
            head_sha,
        };
        let sends = first.is_some();
        let handoff = HandoffLaunch {
            link,
            item_key: model::github::item_key(&at.cwd, at.repo, at.number),
            draft,
            sends,
            pr,
        };
        let root = self
            .project_by_id(project)
            .and_then(|p| p.path.clone())
            .unwrap_or_default();
        let launch = crate::launch::Launch {
            project_id: project.to_owned(),
            config_id,
            cwd: if base.is_some() {
                root.clone()
            } else {
                at.cwd.clone()
            },
            send: Send::Text {
                text: first.unwrap_or_default(),
            },
            pane: Some(self.workspace.tree().active_pane_id.clone()),
            spawn: json!({ "config": config, "projectId": project }),
            worktree_progress: None,
            worktree: None,
            handoff: Some(Box::new(handoff)),
            replaces: None,
        };
        self.composer.launch_chats = None;
        self.composer.launching = Some(launch);
        self.composer.launch_seq += 1;
        match base {
            Some(base) => {
                // Fix CI and Resolve comments move onto the PR head, so their branch never shows.
                let slug = (action == Action::Start)
                    .then(|| ho::issue_branch_slug(at.number, &detail.item.title));
                self.begin_launch_worktree(&root, &base, slug);
            }
            None => self.launch_spawn(),
        }
    }

    /// A hand-off's chat exists: its tab opens, it is linked to its item, and its draft or first
    /// turn goes in.
    pub(crate) fn handoff_opened(
        &mut self,
        session_id: String,
        launch: crate::launch::Launch,
        handoff: HandoffLaunch,
    ) {
        let project = launch.project_id.clone();
        self.composer
            .namespaces
            .insert(session_id.clone(), format!("config:{}", launch.config_id));
        self.composer.launched.insert(
            session_id.clone(),
            crate::composer::Launched {
                project_id: project.clone(),
                cwd: launch.cwd.clone(),
            },
        );
        let mut link = handoff.link;
        link.session_id = session_id.clone();
        link.created_at = model::snapshots::iso(crate::git_history::now_ms());
        let action = link.action;
        // Linked before the first turn goes, so the turn carries the read-only guard.
        self.github_link(&project, link);
        if self.workspace.project() == Some(project.as_str()) {
            self.workspace
                .step(model::workspace::Event::AddAgentChatTab(
                    session_id.clone(),
                    launch.pane.clone(),
                ));
        } else {
            self.open_chat(&session_id);
        }
        if let Some(text) = handoff.draft {
            let host = Host::Chat(session_id.clone());
            let draft = self.draft_mut(&host);
            draft.edit = ui::composer::field::edit_of(&ui::composer::Doc {
                parts: vec![ui::composer::Part::Text(text)],
            });
            let end = draft.edit.text.len();
            draft.edit.set_caret(end);
            self.composer_changed(&host);
        }
        log::info!("[github] hand-off {action:?} started its chat");
        if handoff.sends {
            self.send_launch(session_id, launch.send);
        }
    }

    /// Sign in (`openGithubSignInTerminal`): a terminal in the project's working copy, then
    /// the login command typed into its shell once it prints its prompt.
    pub fn github_sign_in(&mut self, login_command: &str) {
        if matches!(self.github.handoff.sign_in, Some(SignIn::Spawning { .. })) {
            return log::info!("[github] the sign-in terminal is already opening");
        }
        if !ho::login_command_ok(login_command) {
            log::warn!(
                "[github] refused a GitHub login command that is empty or carries control characters"
            );
            return self.toast_error(SIGN_IN_FAILED, "");
        }
        // The phone's GitHub sheet closes onto the new terminal (`onNavigate`).
        self.overlays.close(crate::github::GITHUB_SHEET);
        let cwd = self.github_cwd();
        match self.spawn_terminal_in(None, cwd) {
            Some(call) => {
                log::info!("[github] opening the sign-in terminal");
                self.github.handoff.sign_in = Some(SignIn::Spawning {
                    call,
                    command: login_command.to_owned(),
                });
            }
            None => self.toast_error(SIGN_IN_FAILED, ""),
        }
    }

    /// Whether `call` is the sign-in terminal's spawn: its failure says so.
    pub(crate) fn github_sign_in_spawn_failed(&mut self, call: CallId) -> bool {
        if !matches!(&self.github.handoff.sign_in, Some(SignIn::Spawning { call: c, .. }) if *c == call)
        {
            return false;
        }
        self.github.handoff.sign_in = None;
        log::warn!("[github] the sign-in terminal did not open");
        self.toast_error(SIGN_IN_FAILED, "");
        true
    }

    /// A terminal spawned: the sign-in one takes its name and waits for its shell.
    pub(crate) fn github_sign_in_spawned(&mut self, call: CallId, terminal: &str) {
        let Some(SignIn::Spawning { call: c, command }) = self.github.handoff.sign_in.clone()
        else {
            return;
        };
        if c != call {
            return;
        }
        self.terms
            .names
            .insert(terminal.to_owned(), SIGN_IN_TAB.to_owned());
        self.github.handoff.sign_in = Some(SignIn::Typing {
            terminal: terminal.to_owned(),
            command,
            since: self.now,
        });
    }

    /// Terminal `id` printed: the sign-in shell is ready for its command.
    pub(crate) fn github_sign_in_output(&mut self, id: &str) {
        if matches!(&self.github.handoff.sign_in, Some(SignIn::Typing { terminal, .. }) if terminal == id)
        {
            self.github_sign_in_type();
        }
    }

    /// Types the command once its shell printed or the wait ran out; when to look again.
    pub(crate) fn github_sign_in_tick(&mut self) -> Option<f64> {
        let Some(SignIn::Typing { since, .. }) = &self.github.handoff.sign_in else {
            return None;
        };
        let due = since + SHELL_READY_SECS;
        if self.now < due {
            return Some(due);
        }
        self.github_sign_in_type();
        None
    }

    fn github_sign_in_type(&mut self) {
        let Some(SignIn::Typing {
            terminal, command, ..
        }) = self.github.handoff.sign_in.take()
        else {
            return;
        };
        log::info!("[github] typing the login command into the sign-in terminal");
        self.terminal_write(&terminal, &format!("{command}\r"));
    }
}

#[cfg(test)]
#[path = "github_handoff_tests.rs"]
mod tests;
