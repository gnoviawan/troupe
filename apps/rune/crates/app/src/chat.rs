//! Chats in the workspace: a rail row opens its chat's tab, a visible chat tab reopens through
//! the model's history open (`history_host.rs`) and follows its live log (`subscribe`), and
//! each session event the link delivers becomes a `model::acp` event. A chat the launcher
//! started is installed here from the launch.

use model::log_ids::{redact_in, redact_session_id};
use std::collections::{BTreeMap, BTreeSet};

use client::cursor::Cursor;
use client::ws::Command;
use model::acp::{self, Effect, Env, Event, HistoryPayload};
use model::acp::types::{ChatMessage, Object, Session, SessionStatus};
use model::workspace::{Event as WorkspaceEvent, Tab};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsEvent, WsEventType};

use model::acp::prompt::{DispatchOutcome, PromptSettled};

use crate::State;
use crate::sync::Uuid;

/// `AGENT_DEAD_MARKERS`: a refusal that means the agent process went away.
const AGENT_DEAD: [&str; 2] = ["agent thread is no longer running", "agent thread dropped the reply"];

/// The host's words for a prompt to an agent that does not have the chat any more.
const AGENT_GONE: &str = "session does not belong to the supplied live agent";

/// `isPromptTurnInProgressError`: the relay reports a busy turn as `rate_limited`, its message
/// keeping the `ACP_TURN_IN_PROGRESS` prefix or not.
fn is_turn_in_progress(e: &WsError) -> bool {
    e.code == "rate_limited" || e.message.contains("ACP_TURN_IN_PROGRESS")
}

/// `isOutcomeUncertainError`: the socket dropped, timed out, or halted before
/// the reply, or the host no longer knows the outcome. The turn stays open.
pub(crate) fn is_outcome_uncertain(e: &WsError) -> bool {
    matches!(
        e.code.as_str(),
        "closed" | "timeout" | "agent_crashed" | "unauthorized" | "outcome_unknown" | "command_in_progress"
    )
}

/// The table Download menu the app has open: the table payload plus the chat whose button
/// opened it, so a chat switch lets it go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TableDownloadMenu {
    pub table: ui::markdown::TableDownload,
    pub session: Option<String>,
}

/// The Mermaid Download menu the app has open: the diagram payload plus the chat whose button
/// opened it, so a chat switch lets it go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MermaidDownloadMenu {
    pub diagram: ui::markdown::MermaidDownload,
    pub session: Option<String>,
}

/// A history follow waiting for the owner lookup that decides its cursor.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeferredHistoryFollow {
    pub(crate) session_id: String,
    pub(crate) log_epoch: Option<String>,
    pub(crate) generation: u64,
    pub(crate) indexed: bool,
}

/// The chat side of the app state.
#[derive(Default)]
pub struct ChatUi {
    pub acp: acp::State,
    pub reader: ui::chat::Reader,
    /// Sessions whose payload was asked for (loaded or not).
    pub(crate) requested: BTreeSet<String>,
    /// The open chat tabs at the last `sync_chats` (`open_chat_tabs`), kept while they walk
    /// the same.
    open_tabs: Vec<String>,
    /// Sessions whose transcript is in and shows.
    pub loaded: BTreeSet<String>,
    pub(crate) deferred_history_follows: BTreeMap<u64, DeferredHistoryFollow>,
    /// Copy buttons showing their tick, by copy key, until this frame-clock second.
    pub copy_ticks: BTreeMap<String, f64>,
    /// A chat to open once its project's workspace is showing.
    pub(crate) open_when_shown: Option<(String, String)>,
    /// The Markdown of the table the full-window view shows.
    pub zoomed_table: Option<ui::markdown::ZoomedTable>,
    /// The table whose Download format menu is open.
    pub table_download: Option<TableDownloadMenu>,
    /// The Mermaid diagram whose Download format menu is open.
    pub mermaid_download: Option<MermaidDownloadMenu>,
    /// The image viewer, while it is open (`ImageGalleryLightbox`).
    pub lightbox: Option<model::chat_media::Lightbox>,
    /// The chat the zoomed table came from.
    pub zoomed_session: Option<String>,
    /// Mermaid views the reader moved, by diagram key.
    pub(crate) diagram_views: std::collections::HashMap<String, model::diagram_view::PanZoom>,
    /// What the reader did in replies' cards, by card key.
    pub(crate) card_views: std::collections::HashMap<String, ui::markdown::CardView>,
    pub(crate) card_pages: std::rc::Rc<crate::card_pages::CardPages>,
    pub(crate) card_calls: crate::card_calls::CardCalls,
    pub(crate) card_held: Option<crate::chat_cards::CardHeld>,
    /// The full-window diagram while it is open, and the chat it came from.
    pub(crate) zoomed_diagram: Option<ui::markdown::ZoomedDiagram>,
    pub(crate) diagram_session: Option<String>,
    /// Each project root's skill index (`loadSkillFileIndex`'s cache).
    pub(crate) skill_index: BTreeMap<String, crate::chat_chips::SkillIndex>,
    /// The chats drawn at the last skill index tick: one drawn anew is a mount, which may
    /// refresh its index.
    pub(crate) skill_index_shown: BTreeSet<String>,
    /// The link waiting for the user's "Open" (`ExternalLinkConfirm`); only one at a time.
    pub link_confirm: Option<String>,
    /// File links being checked on the host, by request: the link as written and its probe.
    pub(crate) file_links: std::collections::BTreeMap<u64, (String, model::file_links::Probe)>,
    pub(crate) next_file_link: u64,
    /// The chat whose agents sheet is open (the phone's agents tray).
    pub agents_sheet: Option<String>,
    /// The phone Stop asking before it stops a subagent (`SubagentRowStop`).
    pub subagent_stop_ask: Option<ui::chat::agents_tray::StopAsk>,
    /// What the drawn chats' running subagent timers showed at the last poll
    /// (`subagent_tick`).
    pub(crate) subagent_clock: Vec<u64>,
    /// The chat sessions the last view build drew a body for (`chat_view::tab_body` fills it,
    /// `view` clears it first), so the subagent tick follows what is on screen.
    pub(crate) drawn: std::cell::RefCell<Vec<String>>,
    /// Where each chat that showed its start screen stands in the first-send morph
    /// (`chat-start-morph.tsx`).
    pub(crate) start_morph: std::cell::RefCell<BTreeMap<String, crate::chat_start::Morph>>,
    /// The transcript's selection that "Add to context" would add.
    pub selection: crate::chat_selection::ChatSelection,
    /// Thread notes read and edited for visible chats.
    pub notes: crate::notes::NotesUi,
    /// Resumes, the reload confirm and the reconnect graces.
    pub lifecycle: crate::chat_lifecycle::Lifecycle,
    /// What the user typed into each agent MCP install card, by request.
    pub mcp_cards: std::collections::BTreeMap<String, crate::mcp_card::CardForm>,
    /// Turn ends the model asked for, run after the events already delivered.
    pub(crate) deferred: Vec<Event>,
    /// Busy-queue retries the model asked for: (due on the frame clock, session, generation).
    retries: Vec<(f64, String, u64)>,
    /// Prompt resends the model asked for: (due on the frame clock, session, generation).
    prompt_resends: Vec<(f64, String, u64)>,
    /// Factory key reads in flight (`ReadFactoryKeyStatus`). One HTTP reply answers every one.
    pub(crate) factory_key: Vec<model::acp::Effect>,
    /// One-shot timers the model started (`StartOneShotTimer`): (due on the frame clock, the
    /// effect `OneShotTimerDue` hands back).
    pub(crate) oneshot_timers: Vec<(f64, Effect)>,
    /// Temporary one-shot sessions followed while their prompt runs (`sendPrompt` subscribes
    /// before it sends); dropped once the model disposes them.
    pub(crate) oneshot_sessions: BTreeSet<String>,
    /// What the link follows and how far each chat got, for the link that replaces it.
    pub(crate) follows: crate::chat_follows::Follows,
    /// Live events of chats being reopened, until the open is through.
    pub(crate) held_events: crate::chat_reopen_events::HeldEvents,
    /// Waits for re-advertised options a model pick asked for: (due on the frame clock, run).
    pub(crate) readvertise: Vec<(f64, model::acp::RunId)>,
    /// Per agent config, the saved composer picks as last written, or the patches waiting
    /// for the first read (`persistComposerOptions`' per-key queue).
    pub(crate) saved_picks: std::collections::BTreeMap<String, crate::controls::SavedPicks>,
    /// Cancel-then-switches waiting for their cancelled turns to end: session to (config,
    /// when the wait gives up on the frame clock).
    pub(crate) pending_arm: std::collections::BTreeMap<String, (String, f64)>,
    /// Pictures for images in replies; set up with the app's waker.
    pub images: Option<std::rc::Rc<crate::chat_images::ChatImages>>,
    /// Inline video and audio. Shared so a view can read a clip without borrowing the state.
    pub clips: std::rc::Rc<crate::chat_clips::ChatClips>,
    /// Link-chip previews for this renderer session.
    pub previews: std::rc::Rc<std::cell::RefCell<model::link_previews::LinkPreviews>>,
    /// Bare links reported by rendered rows, scanned once per message version.
    pub(crate) link_scan: std::rc::Rc<std::cell::RefCell<crate::link_previews::LinkScan>>,
    /// Whether this poll's commit animates the chat updates the host brought.
    pub motion: crate::host_motion::HostMotion,
    /// How long opened chats took to show.
    pub(crate) opens: crate::client_reports::ChatOpens,
    /// Restored tabs' opens, their failures and the stopped chats' automatic resumes.
    pub restore: crate::chat_restore::ChatRestore,
    /// The fork the host is making.
    pub(crate) fork: Option<crate::chat_fork::Forking>,
}

/// `ACP_EVENTS` to store action, for the session events the model handles.
fn action(kind: WsEventType) -> Option<&'static str> {
    Some(match kind {
        WsEventType::UserPrompt => "_onUserPrompt",
        WsEventType::UserSteer => "_onUserSteer",
        WsEventType::MessageChunk => "_onMessageChunk",
        WsEventType::ToolCall => "_onToolCall",
        WsEventType::ToolCallUpdate => "_onToolCallUpdate",
        WsEventType::PlanUpdate => "_onPlanUpdate",
        WsEventType::CommandsUpdate => "_onCommandsUpdate",
        WsEventType::SessionInfoUpdate => "_onSessionInfoUpdate",
        WsEventType::UsageUpdate => "_onUsageUpdate",
        WsEventType::ModeUpdate => "_onModeUpdate",
        WsEventType::ModelsUpdate => "_onModelsUpdate",
        WsEventType::ConfigOptionsUpdate => "_onConfigOptionsUpdate",
        WsEventType::PermissionRequest => "_onPermissionRequest",
        WsEventType::PermissionResolved => "_onPermissionResolved",
        WsEventType::QuestionRequest => "_onQuestionRequest",
        WsEventType::QuestionCancelled => "_onQuestionCancelled",
        WsEventType::ElicitationRequest => "_onElicitationRequest",
        WsEventType::ElicitationCancelled => "_onElicitationCancelled",
        WsEventType::BrowserTicketClosed => "_onBrowserTicketClosed",
        WsEventType::PromptComplete => "_onPromptComplete",
        WsEventType::AgentWorking => "_onAgentWorking",
        WsEventType::BackgroundCommands => "_onBackgroundCommands",
        WsEventType::McpInstallRequest => "_onMcpInstallRequest",
        WsEventType::McpInstallResolved => "_onMcpInstallResolved",
        _ => return None,
    })
}

/// The model event for one delivered session event, with the event's seq where the action
/// takes one. `commands_update` takes a log point: a seq only compares within one `log_epoch`.
pub fn to_event(event: &WsEvent, log_epoch: Option<&str>) -> Option<Result<Event, serde_json::Error>> {
    let name = action(event.kind)?;
    let seq = event.seq as f64;
    let args = match event.kind {
        WsEventType::CommandsUpdate => json!([event.payload, { "logEpoch": log_epoch, "seq": event.seq }]),
        WsEventType::UserPrompt
        | WsEventType::UserSteer
        | WsEventType::MessageChunk
        | WsEventType::ToolCall
        | WsEventType::ToolCallUpdate
        | WsEventType::PermissionRequest
        | WsEventType::QuestionRequest
        | WsEventType::ElicitationRequest
        | WsEventType::PromptComplete => json!([event.payload, seq]),
        _ => json!([event.payload]),
    };
    let args = match args {
        Value::Array(mut items) if items.len() == 1 => items.remove(0),
        other => other,
    };
    Some(serde_json::from_value(json!({ name: args })))
}

impl State {
    /// A rail chat row: show the chat's project, then its tab. A stopped chat reopens from its
    /// history on the press (`useChatCardActions`), not on its first keystroke.
    pub fn open_chat(&mut self, session_id: &str) {
        self.chat_open_asked(session_id);
        self.show_chat(session_id);
    }

    /// [`State::open_chat`] for a chat that comes on screen without a press of the user on it: a
    /// route the page or the browser's history names, a chat that just started.
    pub(crate) fn show_chat(&mut self, session_id: &str) {
        self.open_stopped_chat(session_id);
        self.show_workspace();
        // A quick chat belongs to no project: its one home is the quick chat view. A crew's chat has
        // its place in the crew (`show_home_chat_in_code`).
        if self.is_quick_chat(session_id) {
            return self.show_quick_chat(session_id);
        }
        // The chat opens as a tab: the quick chat view covering the panes closes
        // (`useMobileTabActions.selectTab`).
        self.leave_quick_view("open-chat");
        // The host's chat list, else the live chat's own project (`sessionProjectId`): a chat
        // the list has not caught up with yet still opens in its project.
        let project = self
            .session.chats
            .get(session_id)
            .and_then(|c| c.project().map(str::to_owned))
            .or_else(|| self.session.chat.acp.session_project_id(session_id).map(str::to_owned));
        match project {
            Some(project) if self.session.workspace.project() != Some(project.as_str()) => {
                self.session.chat.open_when_shown = Some((project.clone(), session_id.to_owned()));
                self.select_project(&project);
            }
            _ => self.add_chat_tab(session_id),
        }
    }

    fn show_quick_chat(&mut self, session_id: &str) {
        log::info!("[chat] open a quick chat");
        // The newest pick wins over a chat, a terminal or a launcher that waits for its project.
        self.session.chat.open_when_shown = None;
        self.session.worktrees.switcher.terminal_when_shown = None;
        self.new_chat.when_shown = None;
        // And over a file link the host has not answered yet.
        self.session.chat.file_links.clear();
        self.leave_quick_view("open-quick-chat");
        self.hide_workspace_launcher();
        self.new_chat.quick = Some(crate::new_chat::QuickView::Chat(session_id.to_owned()));
    }

    /// Back from another page or the SSH workspace, so what opens next is seen
    /// (`returnToWorkspaceRoute`). A chat's own window has no other page.
    pub(crate) fn show_workspace(&mut self) {
        self.leave_ssh_workspace_if_open();
        if !matches!(self.route, crate::Route::ThreadWindow(_)) {
            self.route = crate::Route::Workspace;
        }
    }

    fn add_chat_tab(&mut self, session_id: &str) {
        log::info!("[chat] open {session_id}", session_id = redact_session_id(&session_id));
        self.session.workspace.step(WorkspaceEvent::AddAgentChatTab(session_id.to_owned(), None));
    }

    /// Opens a deferred chat once its project shows, and loads every chat tab not loaded yet.
    pub(crate) fn sync_chats(&mut self) {
        if let Some((project, _)) = &self.session.chat.open_when_shown
            && self.session.workspace.project() == Some(project.as_str())
            && self.session.workspace.ready
            && let Some((_, session)) = self.session.chat.open_when_shown.take()
        {
            self.add_chat_tab(&session);
        }
        self.open_deferred_terminal();
        if !self.open_chats_are(false, &self.session.chat.open_tabs) {
            self.session.chat.open_tabs = self.open_chat_tabs();
        }
        let tabs = &self.session.chat.open_tabs;
        // The model remaps a switched chat's tab only when it knows the tab is open.
        let book = &mut self.session.chat.acp.book.open_chat_tabs;
        if !(tabs.iter().all(|tab| book.contains(tab)) && book.iter().all(|open| tabs.contains(open))) {
            *book = tabs.iter().cloned().collect();
        }
        self.forget_closed_restores();
        // A closed chat's cancel-then-switch has no composer left to arm.
        let tabs = &self.session.chat.open_tabs;
        self.session.chat.pending_arm.retain(|session, _| tabs.contains(session));
        if self.session.host.is_some() {
            let tabs = std::mem::take(&mut self.session.chat.open_tabs);
            self.follow_switched_chats(&tabs);
            self.restore_shown_chats(&tabs);
            self.session.chat.open_tabs = tabs;
        }
    }

    /// Goes on with each open chat another window switched to another agent. A chat's own window is registered
    /// under its session, so it stays on the chat it was opened for.
    fn follow_switched_chats(&mut self, tabs: &[String]) {
        if matches!(self.route, crate::Route::ThreadWindow(_)) {
            return;
        }
        for session in tabs {
            if self.session.chat.acp.switched_elsewhere(session) {
                self.acp_step(Event::FollowAgentSwitch(session.clone()));
            }
        }
    }

    /// The payload reply: install the transcript, then follow the log after it.
    pub(crate) fn chat_payload(&mut self, session_id: String, result: Result<Option<Value>, WsError>) {
        let payload = match result {
            Ok(Some(payload)) => payload,
            Ok(None) => {
                log::warn!("[chat] no history for {session_id}", session_id = redact_session_id(&session_id));
                return;
            }
            Err(e) => {
                log::warn!("[chat] reading the history of {session_id} failed: {}: {}", e.code, redact_in(&e.message, &session_id), session_id = redact_session_id(&session_id));
                self.session.chat.requested.remove(&session_id);
                return;
            }
        };
        let messages: Vec<ChatMessage> = payload
            .get("messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| serde_json::from_value(m.clone()).ok())
            .collect();
        let tools: Vec<Object> = payload
            .get("toolCalls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_object().cloned())
            .collect();
        let meta = payload.get("metadata").cloned().unwrap_or(Value::Null);
        let text = |k: &str| meta.get(k).and_then(Value::as_str).map(str::to_owned);
        if let Some(ns) = text("stableAgentNamespace") {
            self.session.composer.namespaces.insert(session_id.clone(), ns);
        }
        log::info!("[chat] history of {session_id}: {} messages, {} tool calls", messages.len(), tools.len(), session_id = redact_session_id(&session_id));
        // A transcript that arrives whole shows in its final state, not row by row.
        if !messages.is_empty() || !tools.is_empty() {
            self.session.chat.motion.loaded();
        }
        let mut session = Session {
            id: session_id.clone(),
            agent_id: text("agentId").unwrap_or_default(),
            status: SessionStatus::Active,
            title: text("title"),
            active_turn: meta.get("turnActive").and_then(Value::as_bool).unwrap_or(false),
            open_turn_id: None,
            agent_working: None,
            replaying: None,
            opencode_notice: None,
            last_error: None,
            last_error_code: None,
            last_error_data: None,
            background_commands: None,
            rest: ["cwd", "projectId", "kind", "worktreePath", "worktreeBranch"]
                .into_iter()
                .filter_map(|k| Some((k.to_owned(), meta.get(k).filter(|v| !v.is_null())?.clone())))
                .collect(),
        };
        model::acp::opencode_errors::restore(&mut session, meta.get("lastTurnError"));
        self.index_chat(&session_id, &meta);
        let acp = &mut self.session.chat.acp;
        acp.sessions.insert(session_id.clone(), session);
        acp.messages.insert(session_id.clone(), messages);
        acp.tool_calls.insert(session_id.clone(), tools);
        let watermark = match serde_json::from_value::<HistoryPayload>(payload) {
            Ok(history) => {
                self.acp_step(Event::NoteHistoryWatermark(session_id.clone(), history));
                self.session.chat.acp.book.history_watermarks.get(&session_id).copied().unwrap_or(0.0)
            }
            Err(e) => {
                log::warn!("[chat] history of {session_id} has no readable watermark: {e}", session_id = redact_session_id(&session_id));
                0.0
            }
        };
        self.note_plan(&session_id);
        self.session.chat.loaded.insert(session_id.clone());
        let cursor = Cursor { last_seq: watermark as u64, head_seq: watermark as u64, ..Cursor::default() };
        self.send(Command::Subscribe { session_id, cursor });
    }

    /// A session the model created holds its transcript already: follow its log from the
    /// start instead of reading its history.
    pub(crate) fn follow_session(&mut self, session_id: &str) {
        self.session.chat.requested.insert(session_id.to_owned());
        if self.session.chat.loaded.insert(session_id.to_owned()) {
            log::info!("[chat] following {session_id}", session_id = redact_session_id(&session_id));
            self.send(Command::Subscribe { session_id: session_id.to_owned(), cursor: Cursor::default() });
        }
    }

    /// The index row the model reads a chat's agent config from (`useCurrentAgentConfigId`'s
    /// index fallback), for a chat the app installed itself.
    fn index_chat(&mut self, session_id: &str, meta: &Value) {
        let index = &mut self.session.chat.acp.session_index;
        let at = index.iter().position(|e| e.get("id").and_then(Value::as_str) == Some(session_id));
        // A row the index already has (an index reload's) keeps its fields and gains the
        // ones it lacks, so the chat's agent config is never lost to an earlier row.
        let mut entry = match at {
            Some(at) => index.remove(at),
            None => {
                let mut entry = serde_json::Map::new();
                entry.insert("id".into(), json!(session_id));
                entry
            }
        };
        let config = meta.get("agentConfigId").cloned().or_else(|| {
            let ns = meta.get("stableAgentNamespace").and_then(Value::as_str)?;
            ns.strip_prefix("config:").map(|id| json!(id))
        });
        for (key, value) in [("agentConfigId", config), ("projectId", meta.get("projectId").cloned()), ("cwd", meta.get("cwd").cloned()), ("kind", meta.get("kind").cloned())] {
            if let Some(value) = value.filter(|v| !v.is_null()) {
                entry.entry(key).or_insert(value);
            }
        }
        match at {
            Some(at) => index.insert(at, entry),
            None => index.push(entry),
        }
    }

    /// A chat the launcher just created: an empty transcript on `agent_id`, followed live.
    #[cfg(test)]
    pub(crate) fn install_new_chat(&mut self, session_id: &str, agent_id: &str) {
        self.install_chat(session_id, json!({ "agentId": agent_id, "turnActive": false }));
    }

    /// A launched chat: its folder, project and agent config come from the launch.
    pub(crate) fn install_launched_chat(&mut self, session_id: &str, agent_id: &str, launch: &crate::launch::Launch) {
        // A quick chat has no project; its folder is the host's.
        let meta = if launch.quick() {
            json!({ "agentId": agent_id, "turnActive": false, "kind": "quick", "agentConfigId": launch.config_id })
        } else {
            json!({
                "agentId": agent_id,
                "turnActive": false,
                "cwd": launch.cwd,
                "projectId": launch.project_id,
                "agentConfigId": launch.config_id,
                "worktreePath": launch.worktree.as_ref().map(|w| &w.path),
                "worktreeBranch": launch.worktree.as_ref().map(|w| &w.branch),
            })
        };
        self.install_chat(session_id, meta);
    }

    /// The launcher's warm session, claimed as the new chat: the model holds its options
    /// already, so the chat list learns its config and the app follows its log.
    pub(crate) fn install_claimed_chat(&mut self, session_id: &str, launch: &crate::launch::Launch) {
        let meta = json!({ "cwd": launch.cwd, "projectId": launch.project_id, "agentConfigId": launch.config_id });
        self.index_chat(session_id, &meta);
        self.follow_session(session_id);
    }

    pub(crate) fn install_chat(&mut self, session_id: &str, meta: Value) {
        self.session.chat.requested.insert(session_id.to_owned());
        let payload = json!({ "messages": [], "toolCalls": [], "metadata": meta });
        self.chat_payload(session_id.to_owned(), Ok(Some(payload)));
    }

    /// One session event from the link.
    pub(crate) fn chat_event(&mut self, event: WsEvent) {
        if let Some(provider) = crate::limits::action_provider(event.kind) {
            self.limit_action_event(provider, &event);
            return;
        }
        let Some(session) = event.sid.as_deref() else { return };
        if !self.session.chat.loaded.contains(session) && !self.session.chat.oneshot_sessions.contains(session) {
            return;
        }
        // The composer's predicted next prompt, not a transcript event.
        if event.kind == WsEventType::PromptSuggestions {
            self.prompt_suggestions_event(&event);
            return;
        }
        if event.kind == WsEventType::UserPrompt
            && let Some(turn) = event.payload.get("turnId").and_then(Value::as_str)
        {
            self.first_send_accepted(turn);
        }
        self.follow_host_turn(&event);
        if let Some(event) = self.hold_for_reopen(event) {
            self.apply_chat_event(event);
        }
    }

    pub(crate) fn apply_chat_event(&mut self, event: WsEvent) {
        let Some(session) = event.sid.as_deref() else { return };
        if event.kind == WsEventType::AgentError {
            return self.codex_failure_event(&event);
        }
        match to_event(&event, self.session.chat.follows.log_epoch(session)) {
            Some(Ok(e)) => {
                self.session.chat.motion.note();
                // Only these carry a plan (ACP `plan`, plan tools); a streamed chunk can't.
                let plan = matches!(event.kind, WsEventType::PlanUpdate | WsEventType::ToolCall | WsEventType::ToolCallUpdate);
                let before = if plan { self.plan_fold(session) } else { None };
                self.acp_step(e);
                if event.kind == WsEventType::CommandsUpdate {
                    self.keep_opencode_commands(session);
                }
                if plan {
                    self.note_plan(session);
                    // The plan finished (it folds) or a new one opened it: the card's height
                    // moves on the accordion tween (`CollapseExpandMotion`).
                    if let (Some(was), Some(now)) = (before, self.plan_fold(session))
                        && was != now
                    {
                        self.session.chat.motion.fold(!now);
                    }
                }
            }
            Some(Err(e)) => log::warn!("[chat] unreadable {:?} event for {session}: {e}", event.kind, session = redact_session_id(&session)),
            None => {}
        }
    }

    /// Applies one model event and runs its effects.
    pub fn acp_step(&mut self, event: Event) {
        self.before_acp_step();
        let v2 = self.settings.get(model::settings::acp_v2::SETTING);
        if self.session.chat.acp.book.acp_v2_agents != *v2 {
            self.session.chat.acp.book.acp_v2_agents = v2.clone();
        }
        let mut ids = Uuid;
        let mut env = Env { now: crate::ids::now_ms(), ids: &mut ids, server_history: true };
        for effect in acp::step(&mut self.session.chat.acp, event, &mut env) {
            match effect {
                Effect::Log { level, source, message } => match level {
                    model::Level::Warn | model::Level::Error => log::warn!("[{source}] {message}"),
                    _ => log::info!("[{source}] {message}"),
                },
                Effect::EndTurn(end) => self.session.chat.deferred.push(Event::TurnEnd(end)),
                Effect::PersistSession { session_id } => {
                    self.persist_offline_cached_chat(&session_id);
                }
                Effect::DispatchPrompt { agent_id, session_id, turn_id, blocks, display_blocks } => {
                    self.follow_oneshot_session(&session_id);
                    self.opencode_turn_sent(&session_id);
                    if let Some(notice) = self.session.composer.limits.notice_send.as_mut() {
                        notice.turn = Some(turn_id.clone());
                    }
                    self.dispatch_prompt(agent_id, session_id, turn_id, blocks, display_blocks)
                }
                Effect::SteerPrompt { agent_id, session_id, blocks, steer_id } => {
                    self.steer_prompt(agent_id, session_id, blocks, steer_id);
                }
                Effect::CancelPrompt { agent_id, session_id, turn_id } => self.stop_turn(&agent_id, &session_id, turn_id),
                // The Import chats dialog's listings and runs answer the dialog.
                effect @ (Effect::ActionResolved { request, .. } | Effect::ActionRejected { request: Some(request), .. })
                    if crate::import_chats::is_import_request(request) =>
                {
                    self.run_import_effect(effect);
                }
                effect @ (Effect::ActionResolved { request, .. } | Effect::ActionRejected { request: Some(request), .. })
                    if crate::chat_restore::is_request(request) =>
                {
                    self.run_restore_effect(effect);
                }
                Effect::ActionResolved { request, value } if self.is_bug_draft(request) => self.bug_draft_resolved(&value),
                Effect::ActionRejected { request: Some(request), .. } if self.is_bug_draft(request) => {
                    self.bug_draft_failed();
                }
                Effect::ActionResolved { request, value } if self.is_generation(request) => self.git_generation_resolved(&value),
                Effect::ActionRejected { message, request: Some(request) } if self.is_generation(request) => {
                    self.git_generation_rejected(&message);
                }
                Effect::StartOneShotTimer { delay_ms, oneshot, cleanup } => {
                    let timer = Effect::StartOneShotTimer { delay_ms, oneshot, cleanup };
                    self.session.chat.oneshot_timers.push((self.now + delay_ms / 1000.0, timer));
                }
                // A terminal assist's answer goes to its card, never to the composer.
                Effect::ActionResolved { request, value } if crate::term_menu::is_assist_request(request) => {
                    self.terminal_assist_settled(request, Ok(value));
                }
                Effect::ActionRejected { message, request: Some(request) } if crate::term_menu::is_assist_request(request) => {
                    self.terminal_assist_settled(request, Err(message));
                }
                // A limit switch's notice warns on its own ("The chat moved to the new account").
                Effect::ActionRejected { .. } if self.session.composer.limits.notice_send.is_some() => {
                    if let Some(notice) = self.session.composer.limits.notice_send.as_mut() {
                        notice.rejected = true;
                    }
                }
                Effect::ActionRejected { request: Some(0), .. } if self.handoff_covers_refusal() => {}
                Effect::ActionRejected { message, request }
                    if self.accounts_ui.auth_rejection || self.agent_auth.response_rejection || self.mcp_rejected(&message) || self.resume_rejected(request) => {}
                Effect::ActionRejected { message, .. } => {
                    self.session.composer.rejected = true;
                    self.toast_error("Could not send your message", &message);
                }
                Effect::RetryQueueAfter { session_id, delay_ms, generation } => {
                    self.session.chat.retries.push((self.now + delay_ms / 1000.0, session_id, generation));
                }
                Effect::PromptResendAfter { session_id, delay_ms, generation } => {
                    self.session.chat.prompt_resends.push((self.now + delay_ms / 1000.0, session_id, generation));
                }
                Effect::Answer(answer) => self.send_answer(answer),
                Effect::PersistComposerOptions { config_id, patch } => self.save_picks(config_id, patch),
                Effect::PublishBrowserPolicyChange { payload } => {
                    self.policy_changed(crate::settings_policy::Kind::Browser, Some(&payload));
                }
                Effect::RequestBrowserPolicyResync => self.policy_changed(crate::settings_policy::Kind::Browser, None),
                Effect::PublishComuPolicyChange { payload } => {
                    self.policy_changed(crate::settings_policy::Kind::Comu, Some(&payload));
                }
                Effect::RequestComuPolicyResync => self.policy_changed(crate::settings_policy::Kind::Comu, None),
                Effect::PublishAutomationChange { payload } => match serde_json::from_value(payload) {
                    Ok(change) => self.automation_changed(Some(change)),
                    Err(e) => log::warn!("[automations] ignored an automation_changed event with an unexpected shape: {e}"),
                },
                Effect::RequestAutomationResync => self.automation_changed(None),
                Effect::PersistModelCatalog { config_id, catalog } => self.persist_model_catalog(config_id, catalog),
                Effect::ActionResolved { request, .. } if self.is_launch_hold(request) => self.launch_hold_released(request),
                Effect::ActionResolved { request, value } if crate::launch::is_launch_claim(request) => {
                    self.session.composer.launch_claim = Some(value.as_str().map(str::to_owned));
                }
                Effect::ActionResolved { request, .. } if self.is_resume(request) => self.resume_settled(request),
                other => {
                    if let Some(other) = self
                        .run_session_effect(other)
                        .and_then(|other| self.run_control(other))
                        .and_then(|other| self.run_agent_command(other))
                        .and_then(|other| self.run_history_effect(other))
                        .and_then(|other| self.run_mcp_effect(other))
                        .and_then(|other| self.run_import_effect(other))
                    {
                        log::info!("[chat] effect not wired in the Rune client yet: {other:?}");
                    }
                }
            }
        }
        self.after_acp_step();
        self.settle_manual_catalog_refreshes();
        self.agent_auth_prune();
        self.arm_when_turn_cleared();
        self.settle_switch_sends();
        self.mcp_cards_sync();
    }

    /// The prompt command's reply: the receipt, a busy host, or a refusal.
    pub(crate) fn prompt_settled(&mut self, session_id: String, turn_id: String, result: Result<Option<Value>, WsError>) {
        let mut reopens = None;
        let outcome = match result {
            Ok(reply) => DispatchOutcome::Answered(reply.unwrap_or(Value::Null)),
            Err(e) if is_turn_in_progress(&e) => DispatchOutcome::Busy,
            // The host closed the chat's agent, for one because the teammate lost an app: the
            // message waits for the chat to open again.
            Err(e) if e.message.contains(AGENT_GONE) && self.resumable_stop(&session_id) => {
                log::info!("[chat] the agent of {session_id} was closed before the prompt; opening it again", session_id = redact_session_id(&session_id));
                reopens = Some(session_id.clone());
                DispatchOutcome::Busy
            }
            Err(e) if is_outcome_uncertain(&e) => {
                log::info!("[chat] the prompt for {session_id} lost its reply: {}", e.code, session_id = redact_session_id(&session_id));
                DispatchOutcome::Uncertain { message: e.message, outcome_unknown: e.code == "outcome_unknown" }
            }
            Err(e) => {
                log::warn!("[chat] the prompt for {session_id} was refused: {}: {}", e.code, redact_in(&e.message, &session_id), session_id = redact_session_id(&session_id));
                let agent_dead = AGENT_DEAD.iter().any(|m| e.message.contains(m));
                DispatchOutcome::Failed { message: e.message, agent_dead, code: Some(e.code) }
            }
        };
        let failed = matches!(outcome, DispatchOutcome::Failed { .. });
        let busy = matches!(outcome, DispatchOutcome::Busy);
        self.limit_notice_settled(&session_id, &turn_id, failed, busy);
        // An uncertain send may still be answered under the same turn id, so its record stays.
        let settled = !matches!(outcome, DispatchOutcome::Uncertain { .. });
        let first = if settled { self.crew_ui.intro.sent.remove(&turn_id) } else { None };
        self.acp_step(Event::PromptSettled(PromptSettled { session_id, turn_id: turn_id.clone(), outcome }));
        if let Some(first) = first.filter(|_| failed) {
            self.first_send_failed(&turn_id, first);
        }
        if let Some(chat) = reopens {
            self.start_auto_resume(&chat);
        }
    }

    /// Fires the busy-queue retries and one-shot timers that came due; returns when the next
    /// one is due.
    pub(crate) fn fire_retries(&mut self, now: f64) -> (bool, Option<f64>) {
        let (due, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.session.chat.retries).into_iter().partition(|r| r.0 <= now);
        self.session.chat.retries = waiting;
        let (resends, waiting_resends): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.session.chat.prompt_resends).into_iter().partition(|r| r.0 <= now);
        self.session.chat.prompt_resends = waiting_resends;
        let (timers, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.session.chat.oneshot_timers).into_iter().partition(|t| t.0 <= now);
        self.session.chat.oneshot_timers = later;
        let fired = !due.is_empty() || !resends.is_empty() || !timers.is_empty();
        for (_, session_id, generation) in due {
            self.acp_step(Event::QueueRetryDue(session_id, generation));
        }
        for (_, session_id, generation) in resends {
            self.acp_step(Event::PromptResendDue(session_id, generation));
        }
        for (_, timer) in timers {
            self.acp_step(Event::OneShotTimerDue(timer));
        }
        self.sweep_oneshot_sessions();
        let (restore_fired, next_restore) = self.restore_tick(now);
        let (held_fired, next_held) = self.held_events_tick(now);
        let next_retry = self.session.chat.retries.iter().map(|r| r.0);
        let next_resend = self.session.chat.prompt_resends.iter().map(|r| r.0);
        let next = next_retry
            .chain(next_resend)
            .chain(self.session.chat.oneshot_timers.iter().map(|t| t.0))
            .chain(next_restore)
            .chain(next_held)
            .reduce(f64::min);
        (fired || restore_fired || held_fired, next)
    }

    /// A temporary one-shot session about to get its prompt: follow its events, as the web
    /// transport's `sendPrompt` subscribes first.
    fn follow_oneshot_session(&mut self, session_id: &str) {
        if self.session.chat.loaded.contains(session_id) || !self.session.chat.acp.is_ephemeral_session(session_id) {
            return;
        }
        if self.session.chat.oneshot_sessions.insert(session_id.to_owned()) {
            self.send(Command::Subscribe { session_id: session_id.to_owned(), cursor: Cursor::default() });
        }
    }

    /// A one-shot session the model disposed (or gave up disposing): stop following it.
    pub(crate) fn forget_oneshot_session(&mut self, session_id: &str) {
        if self.session.chat.oneshot_sessions.remove(session_id) {
            self.send(Command::Unsubscribe { session_id: session_id.to_owned() });
        }
    }

    /// Stops following every one-shot session the model let go of without a dispose reply
    /// (the cleanup timer ran out), so a lost `DisposeEphemeralSession` answer never leaves
    /// a subscription behind.
    fn sweep_oneshot_sessions(&mut self) {
        let gone: Vec<String> =
            self.session.chat.oneshot_sessions.iter().filter(|id| !self.session.chat.acp.is_ephemeral_session(id)).cloned().collect();
        for session_id in gone {
            self.forget_oneshot_session(&session_id);
        }
    }

    /// Lets the reader see `session`'s plan as it stands, so a new plan opens (`PlanPanel`).
    fn note_plan(&mut self, session: &str) {
        let plan = self.session.chat.acp.plans.get(session).map(Vec::as_slice);
        self.session.chat.reader.note_plan(session, plan);
    }

    /// Whether `session`'s plan card shows folded, as the view draws it; `None` with no plan.
    fn plan_fold(&self, session: &str) -> Option<bool> {
        let entries = self.session.chat.acp.plans.get(session).filter(|e| !e.is_empty())?;
        Some(self.session.chat.reader.plan_collapsed(session, ui::chat::plan::is_settled(entries), self.session.chat.motion.phone()))
    }

    /// Runs the turn ends the events of this pump asked for. A reopen's replay ends here too, so
    /// the events that waited for the reopen come after it.
    pub(crate) fn flush_chat(&mut self) -> bool {
        let changed = self.run_deferred();
        if !self.release_held_events() {
            return changed;
        }
        self.run_deferred();
        true
    }

    fn run_deferred(&mut self) -> bool {
        let deferred = std::mem::take(&mut self.session.chat.deferred);
        let changed = !deferred.is_empty();
        for event in deferred {
            self.acp_step(event);
        }
        changed
    }

    /// `poll`'s chat step: the deferred turn ends, then this poll's commit animates if the host
    /// brought live chat updates (`host_motion`).
    pub(crate) fn chat_tick(&mut self, tx: &mut rune::Tx) -> bool {
        let changed = self.flush_chat();
        let t = self.tokens();
        self.session.chat.motion.commit(tx, |opening| ui::chat::plan::disclosure_curve(t, opening));
        changed
    }
}

impl State {
    /// Closes the full-window table and lets its Markdown go.
    pub(crate) fn close_table_zoom(&mut self) {
        // The state-level close, so anything opened above the table gets its own cleanup.
        self.close(ui::markdown::TABLE_ZOOM);
        self.table_zoom_closed();
    }

    /// The full-window table's overlay is gone (closed, popped by Back or the stack): drop the
    /// table and the chat it came from.
    pub(crate) fn table_zoom_closed(&mut self) {
        self.session.chat.zoomed_table = None;
        self.session.chat.zoomed_session = None;
        if self.session.chat.table_download.as_ref().is_some_and(|menu| menu.table.key == "table-zoom-download") {
            self.session.chat.table_download = None;
        }
    }

    /// Each frame: drop Copy ticks whose 1.5 seconds are up, so the wake that reaches their
    /// deadline commits the frame that turns them back to Copy (`useMessageCopy`).
    pub(crate) fn copy_ticks_tick(&mut self, now: f64) -> bool {
        let before = self.session.chat.copy_ticks.len();
        self.session.chat.copy_ticks.retain(|_, until| *until > now);
        self.session.chat.copy_ticks.len() != before
    }

    /// The chat the main view shows: a thread window's own chat, else an open quick chat, else
    /// the active pane's. Snapshots and an unknown route show none.
    pub(crate) fn shown_chat_session(&self) -> Option<String> {
        match &self.route {
            crate::Route::ThreadWindow(id) => Some(id.clone()),
            crate::Route::Snapshots | crate::Route::NotFound(_) => None,
            crate::Route::Workspace => match &self.new_chat.quick {
                Some(_) => match self.quick_chat_tab() {
                    Some(Tab::AgentChat { session_id, .. }) => Some(session_id),
                    _ => None,
                },
                None => crate::view::active_chat_session(self),
            },
        }
    }

    /// Each frame: the full-window table belongs to its chat's message, as React's does, so it
    /// closes when that chat is no longer the one shown, and a table whose overlay went some
    /// other way is let go. True when a Download menu or the full-window table closed, so the
    /// poll repaints. A clear that does not mark the poll leaves the menu up until the next
    /// dirty frame (#2479).
    pub(crate) fn table_zoom_tick(&mut self) -> bool {
        let zoom_open = self.overlays.is_open(ui::markdown::TABLE_ZOOM);
        if !zoom_open && self.session.chat.zoomed_table.is_none() && self.session.chat.zoomed_session.is_none() && self.session.chat.table_download.is_none() && self.session.chat.mermaid_download.is_none() {
            return false;
        }
        let shown = self.shown_chat_session();
        let mut changed = false;
        if self.session.chat.table_download.as_ref().is_some_and(|menu| menu.session.as_ref() != shown.as_ref()) {
            log::info!("[chat] table download menu closed: its chat is no longer shown");
            self.session.chat.table_download = None;
            changed = true;
        }
        if self.session.chat.mermaid_download.as_ref().is_some_and(|menu| menu.session.as_ref() != shown.as_ref()) {
            log::info!("[chat] diagram download menu closed: its chat is no longer shown");
            self.session.chat.mermaid_download = None;
            changed = true;
        }
        if !zoom_open {
            if self.session.chat.zoomed_table.is_some() || self.session.chat.zoomed_session.is_some() {
                self.table_zoom_closed();
                changed = true;
            }
            return changed;
        }
        if self.session.chat.zoomed_session.as_ref().is_some_and(|z| Some(z) != shown.as_ref()) {
            log::info!("[chat] full-window table closed: its chat is no longer shown");
            self.close_table_zoom();
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
#[path = "chat_copy_tests.rs"]
mod chat_copy_tests;

#[cfg(test)]
#[path = "table_zoom_tests.rs"]
mod table_zoom_tests;
