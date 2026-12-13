//! The rail's live state: the host's `chat_activity` watch (`chat-activity-sync.ts`), each
//! chat's live state (`useChatLiveState`), each project's status marks (`useProjectRail`,
//! `useAgentChatProjectSignals`), its chat list scoped by the worktree pick
//! (`useProjectChats`), and the needs-you count's open (`openOutsideNeedsYou`).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use model::acp::types::SessionStatus;
use model::chat_activity::{ChatActivity, LiveState, live_state};
use model::chats::Chat;
use model::projects::Project;
use model::workspace::Tab;
use serde_json::Value;

use crate::State;

/// How long terminal output keeps its project's activity spinner on (`use-terminal-fit`'s
/// 2 s quiet), in seconds of the frame clock.
const OUTPUT_QUIET: f64 = 2.0;

/// What the rail knows of live work.
#[derive(Default)]
pub struct Live {
    /// The host's chat records.
    pub activity: ChatActivity,
    /// When each terminal last printed, on the frame clock.
    pub output_at: BTreeMap<String, f64>,
}

/// `ProjectRowStatus`, plus the first needs-you chat the count opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectStatus {
    /// Terminal output or an agent chat working now (the primary spinner).
    pub activity: bool,
    /// Needs-you chats the visible rows do not already show.
    pub attention: usize,
    /// A terminal of the project exited or was lost.
    pub crashed: bool,
    /// The needs-you chat the count opens.
    pub first: Option<String>,
}

impl State {
    /// A `chat_activity` frame: the whole state, or one chat's record.
    pub(crate) fn chat_activity_watched(&mut self, state: Option<Value>, delta: Option<Value>) {
        let activity = &mut self.rail.live.activity;
        if let Some(state) = state {
            match activity.replace(state) {
                Ok(n) => log::info!("[rail] chat activity state received for {n} chats"),
                Err(e) => log::warn!("[rail] unreadable chat_activity state: {e}"),
            }
        }
        if let Some(delta) = delta
            && let Err(e) = activity.apply(delta)
        {
            log::warn!("[rail] unreadable chat_activity delta: {e}");
        }
    }

    /// Terminal `id` printed at `now`.
    pub(crate) fn rail_terminal_output(&mut self, id: &str, now: f64) {
        self.rail.live.output_at.insert(id.to_owned(), now);
    }

    /// Drops terminal output older than the quiet window: true when a spinner went out, and the
    /// next time one will.
    pub(crate) fn rail_live_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let before = self.rail.live.output_at.len();
        self.rail.live.output_at.retain(|_, at| now < *at + OUTPUT_QUIET);
        let next = self.rail.live.output_at.values().copied().reduce(f64::min).map(|at| at + OUTPUT_QUIET);
        (self.rail.live.output_at.len() != before, next)
    }

    /// This client's own turn on a live chat, before the host echoes it back.
    fn local_busy(&self, session_id: &str) -> bool {
        self.session.chat.acp.sessions.get(session_id).is_some_and(|s| s.status == SessionStatus::Active && s.turn_busy())
    }

    /// The chats on screen (`viewingSessionIds`): the open quick chat alone, none under its
    /// launcher, else every pane's active chat. A shown chat never shows its own unread dot.
    pub(crate) fn viewing(&self) -> BTreeSet<String> {
        match &self.new_chat.quick {
            Some(crate::new_chat::QuickView::Chat(id)) => return BTreeSet::from([id.clone()]),
            Some(_) => return BTreeSet::new(),
            None => {}
        }
        if self.session.workspace.record().is_none() || self.session.workspace.project() != self.active_project().map(|p| p.id.as_str()) {
            return BTreeSet::new();
        }
        model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .filter_map(|leaf| leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()))
            .filter_map(|tab| match tab {
                Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
                _ => None,
            })
            .collect()
    }

    /// A turn is open (`turnBusy`): the host's record says busy, or this client's live session
    /// does. Warm-pool sessions are never busy.
    pub(crate) fn chat_turn_busy(&self, session_id: &str) -> bool {
        !self.session.chat.acp.is_ephemeral_session(session_id)
            && (self.rail.live.activity.get(session_id).is_some_and(|r| r.busy) || self.local_busy(session_id))
    }

    /// `useChatLiveState`: the host's record, plus this client's own running turn.
    pub(crate) fn chat_live_state(&self, session_id: &str) -> LiveState {
        if self.session.chat.acp.is_ephemeral_session(session_id) {
            return LiveState::Idle;
        }
        let record = self.rail.live.activity.get(session_id);
        let busy = self.chat_turn_busy(session_id);
        let unread = record.is_some_and(|r| r.unread) && !self.viewing().contains(session_id);
        live_state(record.is_some_and(|r| r.needs_you), busy, unread)
    }

    /// The chat's project: the host's record, else this client's session (`chatProjectId`).
    fn chat_project(&self, session_id: &str) -> Option<String> {
        let record = self.rail.live.activity.get(session_id).and_then(|r| r.project());
        record.or_else(|| self.session.chat.acp.session_project_id(session_id)).map(str::to_owned)
    }

    /// `chatNeedsYou` for one chat; `open` when this client shows it in a tab, so its own
    /// session counts too (a failed resume, Codex signed out, a disconnected agent).
    pub(crate) fn chat_needs_you(&self, session_id: &str, open: bool) -> bool {
        let session = if open { self.session.chat.acp.sessions.get(session_id) } else { None };
        let local = session.map(|session| model::chat_activity::LocalChat {
            project_id: session.rest.get("projectId").and_then(Value::as_str).unwrap_or_default(),
            closed: session.status == SessionStatus::Closed,
            last_error: session.last_error.as_ref().and_then(Option::as_deref),
            agent_status: self.session.chat.acp.agent_status.get(&session.agent_id).and_then(Value::as_str),
        });
        model::chat_activity::chat_needs_you(self.rail.live.activity.get(session_id), local.as_ref())
    }

    /// Every needs-you chat, with its project (`needsYouChats`): the host's records and this
    /// client's open chat tabs, parked projects' included.
    pub(crate) fn needs_you_chats(&self) -> BTreeMap<String, String> {
        // The tree on screen and every parked project's tree: a parked project keeps its chats
        // open (`retainedByProject`).
        let open: BTreeSet<String> = std::iter::once(self.session.workspace.root())
            .chain(self.session.workspace.store.parked_trees.values().map(|tree| &tree.root))
            .flat_map(model::workspace::leaves)
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
                _ => None,
            })
            .collect();
        let known: BTreeSet<&String> = open.iter().chain(self.rail.live.activity.sessions.keys()).collect();
        known
            .into_iter()
            .filter(|id| !self.session.chat.acp.is_ephemeral_session(id))
            .filter(|id| self.chat_needs_you(id, open.contains(*id)))
            .filter_map(|id| Some((id.clone(), self.chat_project(id)?)))
            .collect()
    }

    /// A project row's marks (`useProjectRail.status`): live work, needs you, crashed. The
    /// count covers every request; the row narrows it to those its list does not draw.
    pub(crate) fn project_status(&self, project_id: &str) -> ProjectStatus {
        let working = self.rail.live.activity.sessions.iter().any(|(id, r)| r.busy && self.chat_project(id).as_deref() == Some(project_id))
            || self.session.chat.acp.sessions.keys().any(|id| self.local_busy(id) && self.chat_project(id).as_deref() == Some(project_id));
        let terminals = || self.session.terms.sessions.of_project(project_id);
        let printing = terminals().any(|t| self.rail.live.output_at.contains_key(&t.id));
        let crashed = terminals().any(|t| t.status != model::terminal::Status::Live);
        let needs = self.needs_you_chats();
        let mine = needs.iter().filter(|(_, p)| p.as_str() == project_id);
        ProjectStatus {
            activity: working || printing,
            attention: mine.clone().count(),
            crashed,
            first: mine.map(|(id, _)| id.clone()).next(),
        }
    }

    /// `useProjectChats`: the project's chats, newest first, scoped by the worktree pick (a
    /// picked worktree keeps its own chats; the project folder keeps all of them).
    pub(crate) fn rail_project_chats<'a>(&'a self, project: &Project) -> Vec<Cow<'a, Chat>> {
        let pick = self.layout.record.worktree_pick_by_project.get(&project.id).map(String::as_str);
        let narrow = model::worktrees::active_worktree(project, pick).map(|w| model::workspace::normalize_path(&w.path));
        let project_id = project.id.clone();
        let scoped = self
            .session.chats
            .list
            .iter()
            .filter(|c| c.project_id.as_deref() == Some(project_id.as_str()))
            .filter(|c| {
                narrow.as_ref().is_none_or(|key| {
                    c.cwd.as_deref().and_then(|cwd| model::working_copies::working_copy_key(cwd, project)).as_ref() == Some(key)
                })
            })
            .collect();
        self.fold_switched(scoped)
    }

    /// `foldEntries`: a chat continued after an agent switch is one row. The edge is the
    /// host's, or the index's while the host's has not landed yet.
    pub(crate) fn fold_switched<'a>(&self, chats: Vec<&'a Chat>) -> Vec<Cow<'a, Chat>> {
        // One pass over the index instead of a scan per chat: each rail build folds every project.
        let mut continued: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for entry in self.session.chat.acp.session_index.iter().chain(&self.rail.listed) {
            if let Some(id) = entry.get("id").and_then(Value::as_str)
                && let std::collections::hash_map::Entry::Vacant(slot) = continued.entry(id)
            {
                slot.insert(entry.get("continuedFrom").and_then(Value::as_str).unwrap_or_default());
            }
        }
        model::chats::fold_chains(chats, |c| {
            c.continued_from.clone().filter(|from| !from.is_empty()).or_else(|| {
                let from = continued.get(c.session_id.as_str())?;
                (!from.is_empty()).then(|| (*from).to_owned())
            })
        })
    }

    /// The row a menu or sheet acts on: the row its list rendered (React's `entry`), so a
    /// folded list's row reads the chain and an unfolded list's row reads its own session;
    /// without one, the chat itself. A chat gone from the list has none, so its menu closes.
    pub(crate) fn listed_row<'a>(&'a self, session_id: &str, row: Option<&'a Chat>) -> Option<Cow<'a, Chat>> {
        let listed = self.session.chats.get(session_id)?;
        Some(Cow::Borrowed(row.filter(|r| r.session_id == session_id).unwrap_or(listed)))
    }

    /// A row menu, delete confirm or Recents sheet whose chat left the list closes, as React
    /// unmounts it with its entry, so Back never lands on an overlay nobody sees.
    pub(crate) fn close_gone_chat_overlays(&mut self) -> bool {
        let mut closed = false;
        for key in [crate::rail::CHAT_MENU, crate::rail::DELETE_CHAT] {
            if self.overlays.is_open(key) && self.menu_row().is_none() {
                self.close(key);
                closed = true;
            }
        }
        if self.overlays.is_open(crate::phone::RECENTS) && self.recents_row().is_none() {
            self.close(crate::phone::RECENTS);
            closed = true;
        }
        closed
    }

    /// The desktop chat menu's (and chat delete confirm's) row.
    pub(crate) fn menu_row(&self) -> Option<Cow<'_, Chat>> {
        self.listed_row(self.rail.chat.as_deref()?, self.rail.chat_row.as_ref())
    }

    /// A chat's index row; React's index holds the host's listed chats too, so a chat never
    /// opened here reads its listed row.
    fn index_entry(&self, session_id: &str) -> Option<&serde_json::Map<String, Value>> {
        let of = |e: &&serde_json::Map<String, Value>| e.get("id").and_then(Value::as_str) == Some(session_id);
        self.session.chat.acp.session_index.iter().find(of).or_else(|| self.rail.listed.iter().find(of))
    }

    /// The chat's agents in run order (the index's `agents`, consecutive repeats folded).
    pub(crate) fn chat_agents(&self, session_id: &str) -> Vec<String> {
        let agents: Vec<String> = self
            .index_entry(session_id)
            .and_then(|e| e.get("agents"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        model::chat_activity::stack_agent_ids(&agents)
    }

    /// A row's agents: a switched conversation's sequence across its sessions
    /// (`mergedAgentSequence`, a member without `agents` counting its `agentConfigId`) when
    /// that names two or more, else the newest session's.
    pub(crate) fn row_agents(&self, chat: &Chat) -> Vec<String> {
        if chat.absorbed.is_empty() {
            return self.chat_agents(&chat.session_id);
        }
        let mut merged: Vec<String> = Vec::new();
        for id in chat.absorbed.iter().chain([&chat.session_id]) {
            let entry = self.index_entry(id);
            let sequence: Vec<String> = match entry.and_then(|e| e.get("agents")).and_then(Value::as_array) {
                Some(agents) => agents.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                None => entry.and_then(|e| e.get("agentConfigId")).and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_owned).into_iter().collect(),
            };
            for agent in sequence {
                if merged.last() != Some(&agent) {
                    merged.push(agent);
                }
            }
        }
        if merged.len() > 1 { merged } else { self.chat_agents(&chat.session_id) }
    }

    /// "Started by <title>" for a chat another chat's agent started.
    pub(crate) fn chat_started_by(&self, session_id: &str) -> Option<String> {
        let parent = self.index_entry(session_id)?.get("startedBy")?.as_str()?;
        self.started_by_parent(parent)
    }

    /// "Started by <title>" for a known parent chat id: its index title, else its listed label.
    pub(crate) fn started_by_parent(&self, parent: &str) -> Option<String> {
        model::chat_activity::started_by_label(Some(parent), |id| {
            let title = self.index_entry(id).and_then(|e| e.get("title")).and_then(Value::as_str).map(str::to_owned);
            title.or_else(|| self.session.chats.get(id).map(|c| c.label().to_owned()))
        })
    }

    /// The needs-you count's press (`openOutsideNeedsYou`, `openNeedsYou`): opens the first
    /// request the rows do not show, switching to its project first; with none, the project.
    pub(crate) fn open_needs_you(&mut self, project_id: &str, session_id: Option<&str>) {
        self.leave_ssh_workspace_if_open();
        let Some(session_id) = session_id else {
            log::info!("[rail] needs-you pressed with no hidden request: opening the project");
            self.select_project(project_id);
            return;
        };
        log::info!("[rail] open a needs-you chat outside the visible rows");
        // The rail also shows over Snapshots: the chat opens on the workspace.
        self.route = crate::Route::Workspace;
        self.leave_quick_view("project-rail.needs-you");
        // The direct open needs the project both selected and loaded: while another project's
        // workspace is still loading, the deferred open waits for this one instead.
        let selected = self.active_project().is_some_and(|p| p.id == project_id);
        if selected && self.session.workspace.project() == Some(project_id) {
            self.session.workspace.step(model::workspace::Event::AddAgentChatTab(session_id.to_owned(), None));
        } else {
            self.session.chat.open_when_shown = Some((project_id.to_owned(), session_id.to_owned()));
            self.select_project(project_id);
        }
    }
}

#[cfg(test)]
#[path = "rail_live_tests.rs"]
mod tests;
