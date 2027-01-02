//! Between the server and the model: what the app asks the host for once connected, how
//! `/ws` outputs become model events, and how model effects become host requests.
//!
//! Stored values travel in the React client's envelope (`{ _version, data }`), so both clients
//! read what the other wrote. Shared keys (`shared/lww/...`) carry the revision this client
//! last saw as `baseRevision`; a shared key is never written before it was read.

use std::collections::{BTreeSet, HashMap, HashSet};

use client::CallId;
use client::link::Status;
use client::ws::{Command, Output};
use model::chats::Chat;
use model::crew_rooms;
use model::persistence;
use model::prefs::Record;
use model::projects::{Event as ProjectEvent, ProjectList};
use model::shell_layout::{Event as LayoutEvent, ReadOutcome};
use model::{Effect, Ids, Level, shell_layout};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::{Host, State};

const ACTIVE_PROJECT_KEY: &str = "active-project";
pub(crate) const PREFS_KEY: &str = "project-prefs";
/// The code the link fails an unledgered call with when its socket drops.
pub(crate) const CLOSED: &str = "closed";

/// A key every device shares, written last-writer-wins on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shared {
    /// `settings/app`: the colour theme and appearance, among fields other screens own.
    AppSettings,
    /// `settings/keyboard-shortcuts`.
    Shortcuts,
    /// `settings/pinned-commands`: the palette's pinned rows.
    PinnedCommands,
    /// `acp/agents`: the agent configs (the selector's setup saves one).
    AcpAgents,
    /// `acp/auth-methods`: the sign-in method remembered per agent config.
    AcpAuthMethods,
}

impl Shared {
    pub(crate) fn host_key(self) -> &'static str {
        match self {
            Shared::AppSettings => "shared/lww/settings/app",
            Shared::Shortcuts => "shared/lww/settings/keyboard-shortcuts",
            Shared::PinnedCommands => "shared/lww/settings/pinned-commands",
            Shared::AcpAgents => "shared/lww/acp/agents",
            Shared::AcpAuthMethods => "shared/lww/acp/auth-methods",
        }
    }
}

/// What a pending call's reply is for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pending {
    ReadLayout,
    /// The shared sidebar layout (`sidebar_sync`).
    ReadSidebarLayout,
    /// A sidebar layout write: the record written and what it is for.
    WriteSidebarLayout(Box<(model::sidebar_layout::Layout, crate::sidebar_sync::Write)>),
    /// The sidebar layout read again after a lost race, with the next attempt of the oldest op.
    RereadSidebarLayout(u32),
    ReadActiveProject,
    ReadPrefs,
    /// `project-prefs` read again on a new link after they were unreadable (`sidebar_sync`).
    RereadPrefs,
    ReadShared(Shared),
    /// A project's shared custom-icon key (`project_custom_icons`).
    CustomIcon(crate::project_custom_icons::Call),
    /// This device's recent palette commands.
    ReadRecentCommands,
    /// This device's diff layout (`git/diff-view-mode`).
    ReadDiffMode,
    /// This device's automation suggestion snoozes.
    ReadSnoozes,
    Crew(crate::crew::members::Call),
    /// Mention recents for one `(project, cwd)` partition; `legacy` reads the unscoped key.
    ReadMentionRecents { partition: String, legacy: bool },
    /// A composer's saved draft (`chat-draft/…`, `last-launch-draft/…`) and its read sequence.
    ReadDraft(crate::composer::Host, u64),
    /// A saved draft's write or delete.
    WriteDraft(crate::composer::Host),
    WriteShared(Shared),
    ListChats,
    /// An index reload the ACP store asked for (`RefreshSessionIndex`).
    IndexReload(Box<model::acp::Effect>),
    Write(String),
    /// A project's terminal layout (`terminals/<id>`): a failed write is tried again.
    WriteTerminalLayout(String),
    /// The terminal layout read again just before a write, to merge into what it holds now.
    RefreshTerminalLayout(String),
    /// The terminal layout read again after the first read failed.
    RereadTerminalLayout(String),
    /// `project-prefs` was written. `drops` are secrets to delete only after this write succeeds.
    WritePrefs {
        signature: String,
        drops: Vec<model::prefs::SecretName>,
        generation: u64,
    },
    /// A host command; a refusal shows as a toast with this text.
    Host(&'static str),
    /// A Stop in this chat that names this turn; a refusal shows as a toast.
    Stop(String, String),
    /// A quick chat's `rename_session`, by its request number, with the title it sent.
    RenameChat(String, u64, String),
    /// A delete, archive or folder change that can find the project busy; true for the
    /// busy dialog's cascade resend.
    ProjectCommand(Box<crate::project_busy::ProjectCommand>, Option<u64>),
    /// `update_project { isArchived: false }` for this project.
    RestoreProject(String),
    /// `set_default_project` for this project.
    SetDefault(String),
    /// `add_project`: select the new project once the host has it.
    AddProject(String),
    /// A project's workspace record, read when the project becomes visible.
    ReadWorkspace(String),
    /// Then its terminal layout (`loadPersistedTerminals`), with the record read before it.
    ReadTerminals {
        project_id: String,
        record: Option<Value>,
    },
    WriteWorkspace(String),
    /// A chat's thread-note record.
    ReadNotes(String),
    /// A mentioned chat's transcript tail a composer's Send waits on.
    MentionTranscript {
        host: crate::composer::Host,
        seq: u64,
        member: String,
    },
    WriteNotes(String),
    /// A `get_session_payload_before` the model's older-page read asked for.
    /// A missing page route falls back to [`Pending::Payload`] once.
    PagePayload(Box<model::acp::Effect>),
    /// A session payload the model's history read asked for (`get_session_payload`, or its tail).
    /// This reply is never retried as another full read.
    Payload(Box<model::acp::Effect>),
    /// The agent configs (`acp/agents`), with the history open that waits for them.
    ReadAgents(Option<u64>),
    /// Troupe's agent-logo/name/brand overlay (`get_acp_agent_overlay`).
    ReadAgentOverlay,
    /// The launcher's last agent (`agents/last-selected`).
    ReadLastAgent,
    /// A prompt the model dispatched; its reply settles the turn.
    Prompt {
        session_id: String,
        turn_id: String,
    },
    /// A queued prompt the model steered into the running turn; its reply
    /// settles that steer: `(session_id, steer_id)`.
    Steer(String, String),
    /// The fork of a chat (`chat_fork`).
    ForkChat,
    /// The user's answer to a permission request, question or elicitation.
    Answer(Box<model::acp::answer::Answer>),
    /// A set command a model pick sent; its reply goes back to the model.
    Control(Box<model::acp::Effect>),
    /// The saved composer picks a model pick reads first.
    ComposerOptions(Box<model::acp::Effect>),
    /// The saved composer picks of a config, read before the first write merges into them.
    SavedPicks(String),
    /// An agent's refused option values (`agents/rejected-option-values/<config>`).
    RejectedValues(String, crate::composer_selector_rejected::RejectedCall),
    /// A subagent's `stop_subagent`, by the record's id.
    StopSubagent(String),
    /// The empty-chat discard's `delete_session { onlyIfEmpty }`, by the old chat's id.
    DiscardEmptyChat(String),
    /// A `mark_chat_read` for a chat's turn end, on its `attempt`th resend.
    ChatRead {
        session_id: String,
        point: model::chat_activity::TurnEnd,
        attempt: usize,
    },
    /// A browser consent answer, with the ticket to restore if the host refuses it.
    BrowserConsent(Box<Value>),
    /// A Computer Use consent answer, with the ticket a refusal puts back.
    ComuConsent(Box<Value>),
    /// The chat strip's Stop of a session's agent browser.
    BrowserStop(String),
    /// An agent, session or switch command the model sent; its reply goes back to the model.
    Agent(Box<model::acp::Effect>),
    /// The launcher's `spawn_agent`, by the launch's number (`ComposerUi::launch_seq`).
    LaunchSpawn(u64),
    /// Then its `create_session`, on that agent, with the registry servers it starts.
    LaunchSession(String, u64, Vec<Value>),
    /// A project's saved commands, for the command history modal.
    ReadHistory(String),
    /// The acp model's MCP registry read.
    Mcp(Box<model::acp::Effect>),
    /// The answer to an agent's MCP install request (`answer_mcp_install`).
    McpInstallAnswer(Box<model::acp::Effect>),
    /// Its registry write, with what the Settings page does once it lands.
    McpSave(Box<model::acp::Effect>, Option<crate::settings_mcp::Action>),
    /// The Sub-agents page's read or change.
    Subagents(crate::settings_subagents::SubagentCall),
    /// A Settings → Agents registry check, opt-in or agent install.
    Agents(crate::settings_agents::AgentsCall),
    /// An Accounts page read or change.
    Accounts(crate::settings_accounts::AccountsCall),
    /// The Codex CLI auth poll's account list.
    CodexAuth,
    /// A loopback redirect pasted into an agent browser-auth prompt.
    AgentAuthRedirect(String),
    /// The empty list the history's Clear wrote for a project.
    ClearHistory(String),
    /// `store_migrate_legacy_device`: the copy of this browser's claimed-id device keys to the
    /// id the host gave the signed device.
    MigrateLegacyDevice,
    Snapshots(crate::snapshots::Call),
    Ssh(crate::ssh::Call),
    Canvas(crate::canvas_host::CanvasWsPending),
    Browser(crate::browser_host::BrowserWsPending),
    /// A favorites or saved model list read or write of the composer's selector.
    Selector(crate::composer_selector::SelectorCall),
    /// A session command of the model (`close_session`).
    SessionCommand(Box<model::acp::Effect>),
    /// An account chip's pick (`set_chat_*_account`, `set_project_*_account`).
    AccountChip(Box<crate::composer_accounts::ChipCall>),
    /// A limit dock's `set_*_resume`.
    LimitResume(Box<crate::limits::ResumeCall>),
    /// A project's GitHub chat links read or write.
    GithubLinks(crate::github_handoff::LinksCall),
    /// The folder a project's Files sheet showed last.
    PhoneFolder(String, u64),
    /// It was stored.
    PhoneFolderWritten(String),
    /// Web Push VAPID configuration read (`push.config`).
    PushConfig(u64),
    /// Web Push subscription registration (`push.subscribe`).
    PushSubscribe(u64),
    /// Web Push subscription removal (`push.unsubscribe`).
    PushUnsubscribe(u64),
    /// A device-trust administration call (`pairing.create`, `devices.*`).
    DeviceTrust(crate::device_trust::DeviceTrustCall),
    /// Remote access > Web address set to Off while an address runs (`listeners_set_tunnel`).
    StopTunnel,
    /// Remote access > Same Wi-Fi (`listeners_set_lan`).
    SetLan,
    /// Remote access > Devices > Rotate token (`listeners_rotate_token`).
    RotateToken,
}

/// A device read: not answered yet, or answered (`None` when the key is empty).
#[derive(Clone, Debug, Default, PartialEq)]
enum Read<T> {
    #[default]
    Unread,
    Read(T),
}

/// The answer to a command whose link was replaced.
fn link_replaced() -> WsError {
    WsError {
        code: CLOSED.into(),
        message: "The connection was replaced before the host answered".into(),
        details: None,
    }
}

#[derive(Default)]
pub struct Sync {
    pub(crate) pending: HashMap<CallId, Pending>,
    /// The pending calls sent ledgered (mutating commands): a replaced link settles them.
    ledgered: std::collections::HashSet<CallId>,
    /// What waited for an answer when a switch through Troupe Connect dropped the link, until
    /// `connect` knows whether the next computer is the same one (`take_open_requests`).
    pub(crate) left: Vec<Pending>,
    /// Device-key requests sent since `begin` and before the socket authenticated, kept so
    /// they can go again under the id a signed authenticate gives (`adopt_host_device_id`).
    pre_auth_device: Option<Vec<(CallId, WsRequestType, Value, bool)>>,
    /// Device-key requests held while `store_migrate_legacy_device` runs (`Some` until its
    /// reply): a read sent first would see the empty partition the host gave a new device.
    pub(crate) legacy_migration: Option<Vec<(CallId, WsRequestType, Value, bool)>>,
    next_call: CallId,
    saved_active: Read<Option<String>>,
    prefs: Read<()>,
    /// A registry list that came before the device's selection and prefs.
    held: Option<ProjectList>,
    /// The revision of each shared key this client last read or wrote.
    pub(crate) revisions: HashMap<Shared, u64>,
    /// Shared keys with a write on the wire: one at a time per key, as the web client
    /// serializes them, so each write goes over the revision the one before it made. With the
    /// value it sends.
    pub(crate) writing: HashMap<Shared, Value>,
    /// The newest value written while its key had a write on the wire; it goes next.
    pub(crate) queued: HashMap<Shared, Value>,
    /// Keys whose write lost its reply: read before the next write (`sync_lost_write`).
    pub(crate) lost_writes: HashSet<Shared>,
    /// What each shared key held when this client and the host last agreed on it.
    pub(crate) agreed: HashMap<Shared, Value>,
    /// The agent list on its way to the host as it was sent, and the list it was made from.
    pub(crate) agents_sent: Option<(Value, Value)>,
    /// The agents whose version from another device stood over a save whose reply was lost.
    pub(crate) agents_superseded: BTreeSet<String>,
    /// The fields of `agreed` the host doesn't have: the loader filled them in.
    pub(crate) filled: HashMap<Shared, BTreeSet<String>>,
    /// The newest write to each shared key not read yet, held until a read lands
    /// (`sync_unread`).
    pub(crate) unread: HashMap<Shared, crate::sync_unread::Unread>,
    /// What each key's screen showed when the reads were reset, the view a first held write's
    /// changes count against (`sync_unread`).
    pub(crate) unread_screens: HashMap<Shared, Value>,
    /// Keys whose next held write is a Reset all (`sync_unread`).
    pub(crate) unread_resetting: HashSet<Shared>,
    /// `AcpAuthMethods` has a read on the wire.
    auth_methods_reading: bool,
    /// A read of `AcpAuthMethods` failed for a reason other than a dropped socket.
    /// The next remember asks once more. A poll does not.
    auth_methods_gave_up: bool,
    /// A remember arrived before the key had a revision. The book is written after the read.
    auth_methods_pending: bool,
    /// A project `add_project` or `/projects/ensure-repo` created, selected when its registry row lands.
    pub(crate) select_when_listed: Option<String>,
    /// The project a `set_default_project` is in flight for; one at a time.
    pub(crate) defaulting: Option<String>,
    /// Every command sent, for the tests (a test state has no host).
    #[cfg(test)]
    pub(crate) sent: Vec<Command>,
    /// The project whose workspace record is being read.
    pub(crate) reading: Option<String>,
    /// The last record written per project, so an unchanged one is not written again.
    written: HashMap<String, Value>,
    /// The workspace revision the last persist saw.
    persisted_revision: u64,
    /// The browser tabs' pages the last persist saw: a page changes no tree, but its record.
    persisted_pages: Vec<(String, String)>,
    /// Pages that changed alone, waiting out `PAGES_DEBOUNCE`: the pages and when to write.
    pages_due: Option<(Vec<(String, String)>, f64)>,
    /// Projects whose stored record failed to read or decode: this session never writes over it.
    unwritable: HashSet<String>,
    /// Projects whose Crew group tabs are back in the panes (`crew::group_tab`).
    pub(crate) group_tabs_back: HashSet<String>,
}

/// `schedulePersist`'s delay (`use-editor-persistence.ts`): a page change is written once no
/// other change follows for this many seconds.
const PAGES_DEBOUNCE: f64 = 0.5;

/// Fresh ids for groups and projects: UUID v4 text, as `randomUUID` gives.
pub struct Uuid;

impl Ids for Uuid {
    fn next_id(&mut self) -> String {
        crate::ids::uuid()
    }
}

impl Sync {
    /// The id the last call went out under.
    pub(crate) fn last_call(&self) -> CallId {
        self.next_call
    }
}

impl State {
    /// Request ids of permission and consent answers still waiting on the host, with their chat
    /// (`noteAnswering`). A resubscribe list must not bring those cards back.
    pub(crate) fn permission_answers_in_flight(&self) -> std::collections::BTreeMap<String, String> {
        let of = |ticket: &Value, field: &str| ticket.get(field).and_then(Value::as_str).map(str::to_owned);
        self.session.sync
            .pending
            .values()
            .filter_map(|pending| match pending {
                Pending::ComuConsent(ticket) | Pending::BrowserConsent(ticket) => of(ticket, "requestId").zip(of(ticket, "sessionId")),
                Pending::Answer(answer) => match answer.as_ref() {
                    model::acp::answer::Answer::Permission { pending, .. } => Some((pending.request_id.clone(), pending.session_id.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// Question ids whose answer is still on its way, with their chat (`noteAnswering`).
    pub(crate) fn question_answers_in_flight(&self) -> std::collections::BTreeMap<String, String> {
        self.answers_in_flight(|answer| matches!(answer, model::acp::answer::Answer::Question { .. }))
    }

    /// Elicitation request ids whose answer is still on its way, with their chat (`noteAnswering`).
    pub(crate) fn elicitation_answers_in_flight(&self) -> std::collections::BTreeMap<String, String> {
        self.answers_in_flight(|answer| matches!(answer, model::acp::answer::Answer::Elicitation { .. }))
    }

    fn answers_in_flight(&self, of: impl Fn(&model::acp::answer::Answer) -> bool) -> std::collections::BTreeMap<String, String> {
        let answers = self.session.sync.pending.values().filter_map(|pending| match pending {
            Pending::Answer(answer) if of(answer) => Some(answer.request()),
            _ => None,
        });
        answers.map(|(id, chat)| (id.to_owned(), chat.to_owned())).collect()
    }

    /// The host's list for `session_id` was read: an answer still out for a request it leaves out
    /// must not bring that back.
    pub(crate) fn note_unlisted_closed(
        &mut self,
        session_id: &str,
        answering: &std::collections::BTreeMap<String, String>,
        listed: &std::collections::BTreeSet<String>,
    ) {
        for (id, _) in answering.iter().filter(|(id, chat)| *chat == session_id && !listed.contains(*id)) {
            self.session.chat.acp.note_request_closed(id);
        }
    }

    /// Takes the link and asks for everything the shell shows.
    pub(crate) fn connect(&mut self, mut host: Host) {
        // Decided before `begin` sends anything on the new route.
        host.set_plaintext_http(self.relay_plaintext_http());
        host.set_relay_auth(self.relay_connect_auth());
        self.publish_relay_bearer();
        self.session.chat.previews.borrow_mut().requeue_inflight();
        // The old link's client holds its ledger: replacing it drops the commands still
        // waiting on it, and their replies never come. (Reads are asked again by `begin`,
        // except the ones a chat's open waits on and the ones in `store_calls_waited_on`.)
        let (orphaned, open_reads): (Vec<CallId>, Vec<CallId>) = if self.session.host.is_some() {
            self.new_project_link_replaced();
            self.skill_index_host_replaced();
            let mut orphaned: Vec<CallId> = std::mem::take(&mut self.session.sync.ledgered).into_iter().collect();
            orphaned.extend(self.store_calls_waited_on());
            (orphaned, self.history_open_reads())
        } else {
            Default::default()
        };
        let left = std::mem::take(&mut self.session.sync.left);
        let same_computer =
            self.session.host.as_ref().map(|old| self.session.chat.follows.link_replaced(old.config(), host.config()));
        let mut project_loading = false;
        let replaced = self.session.host.is_some();
        if replaced {
            let lost = |pending: &Pending| {
                matches!(pending, Pending::ReadShared(_) | Pending::ReadWorkspace(_) | Pending::ReadTerminals { .. })
            };
            self.session.sync.pending.retain(|_, pending| !lost(pending));
            project_loading = self.session.sync.reading.take().is_some();
        }
        self.session.host = Some(host);
        if let Some(same) = same_computer {
            self.crew_link_replaced(same);
        }
        if replaced {
            self.fetches_link_replaced();
        }
        self.acp_catalog_link_replaced();
        self.catalog_link_replaced();
        self.card_calls_link_replaced();
        self.reset_host_probe();
        self.whats_new_start();
        self.begin();
        self.follow_chats_again();
        self.settle_orphaned_calls(orphaned);
        self.reread_lost_writes();
        if replaced {
            self.file_calls_link_replaced();
        }
        if project_loading {
            // Its record was being read on the old link.
            self.show_active_project();
        }
        self.ask_history_reads_again(open_reads);
        if same_computer == Some(true) {
            self.take_up_open_requests(left);
        }
        self.accounts_link_replaced();
        self.link_previews_tick();
    }

    /// The plain store calls whose owner sends nothing more until their reply: a draft, a note
    /// record, a terminal layout, the phone's Files folder, or a settings, prefs or workspace record. Without a reply,
    /// what the user changes later is never saved.
    fn store_calls_waited_on(&self) -> Vec<CallId> {
        let waited_on = |pending: &Pending| {
            matches!(
                pending,
                Pending::ReadDraft(..)
                    | Pending::WriteDraft(_)
                    | Pending::ReadNotes(_)
                    | Pending::WriteNotes(_)
                    | Pending::WriteShared(_)
                    | Pending::WritePrefs { .. }
                    | Pending::WriteWorkspace(_)
                    | Pending::WriteTerminalLayout(_)
                    | Pending::RefreshTerminalLayout(_)
                    | Pending::RereadTerminalLayout(_)
                    | Pending::PhoneFolder(..)
                    | Pending::PhoneFolderWritten(_)
            )
        };
        self.session.sync.pending.iter().filter(|(_, pending)| waited_on(pending)).map(|(call, _)| *call).collect()
    }

    /// Settle the calls the replaced link took with it as `closed`, the code a lost reply
    /// carries: each owner runs its lost-reply path (a prompt or steer that may have landed is
    /// held as outcome-uncertain) instead of waiting forever. Runs after `begin`, so any retry
    /// goes to the new link.
    fn settle_orphaned_calls(&mut self, orphaned: Vec<CallId>) {
        let mut orphaned: Vec<CallId> =
            orphaned.into_iter().filter(|call| self.session.sync.pending.contains_key(call)).collect();
        // In the order they were made.
        orphaned.sort_unstable();
        if orphaned.is_empty() {
            return;
        }
        log::warn!("[app] the link was replaced with {} call(s) unanswered; settling them as closed", orphaned.len());
        for call in orphaned {
            self.reply(call, Err(link_replaced()));
        }
    }

    /// A switch through Troupe Connect drops the link before the next computer is known. Takes what
    /// would hang if that is this computer again: the reads of older pages, and the crew commands,
    /// whose pages wait for a yes or no. The opens of chats have ended by then
    /// (`end_opens_for_host_switch`), so nothing takes the answers to their reads. The rest starts
    /// over with the window.
    pub(crate) fn take_open_requests(&mut self) -> Vec<Pending> {
        let sync = &mut self.session.sync;
        let mut calls: Vec<CallId> = sync
            .pending
            .iter()
            .filter(|(call, pending)| {
                crate::history_host::reads_an_older_page(pending)
                    || matches!(pending, Pending::Crew(_)) && sync.ledgered.contains(*call)
            })
            .map(|(call, _)| *call)
            .collect();
        // In the order they were made.
        calls.sort_unstable();
        calls.into_iter().filter_map(|call| sync.pending.remove(&call)).collect()
    }

    /// The same computer came back: its reads are asked again, and its commands end as `closed`,
    /// as they do when the link alone is replaced (`settle_orphaned_calls`).
    fn take_up_open_requests(&mut self, left: Vec<Pending>) {
        for pending in left {
            match pending {
                Pending::Crew(call) => self.crew_reply(call, Err(link_replaced())),
                read => self.ask_history_read_again(read),
            }
        }
    }

    /// The requests a fresh link sends: the projects and chat watches, then the device and
    /// shared reads (calls 1 to 5) and the chat list (call 6).
    pub(crate) fn begin(&mut self) {
        self.session.status = Status::Connecting;
        // The host's Crew view and pending edits are read again on every link. This
        // device's place survives a reconnect to the same host, so the screen keeps it.
        let computer = self.crew_computer();
        if self.crew.host.as_ref().is_some_and(|host| *host != computer) {
            self.leave_crew();
        }
        let kept = self.crew.relink(&computer);
        if let Some(images) = &self.session.chat.images {
            images.ask_refused_again();
        }
        self.crew_faces.ask_for_pictures_again();
        // About and its unsaved ROLE.md drafts are screen state, not link state: replacing
        // the link to the same host must not throw away text the user typed before the blur
        // save can run again. Memory and the mutation flags do re-read or settle on the new
        // link. Another host's members may reuse ids, so none of this crosses hosts.
        let mut role = if kept {
            std::mem::take(&mut self.crew_ui.role)
        } else {
            crate::crew::about_state::RoleEdit::default()
        };
        // The old link took every in-flight upsert's reply. Requeue an unanswered role save
        // for the fresh Crew watch rather than letting its `sending` marker suppress retries.
        // A text of that member already waiting is newer, so it stays.
        if let Some((id, text)) = role.sending.take() {
            role.queued.entry(id).or_insert(text);
        }
        role.flush_queued_after_watch |= !role.queued.is_empty();
        let about = kept && self.crew_ui.about;
        let about_tab = if kept {
            self.crew_ui.about_tab
        } else {
            crate::crew::about_state::AboutTab::Job
        };
        let mut memory = if kept {
            std::mem::take(&mut self.crew_ui.memory)
        } else {
            crate::crew::about_state::MemoryUi::default()
        };
        // A read orphaned with the old link never settles; drop its handle so the fresh link
        // reads again. A write stays pending until `settle_orphaned_calls` answers it `closed`,
        // which keeps its command id available for the user's retry.
        if kept
            && memory
                .pending
                .as_ref()
                .is_some_and(|(_, pending, _)| *pending == crate::crew::about_state::MemoryPending::Read)
        {
            memory.pending = None;
            if matches!(&memory.status, crate::crew::about_state::MemoryStatus::Loading) {
                memory.status = crate::crew::about_state::MemoryStatus::Idle;
            }
        }
        memory.stale = kept;
        // The answers that the old link owes come as `closed` after this.
        let memory_undo = if kept { std::mem::take(&mut self.crew_ui.memory_undo) } else { Default::default() };
        // What is typed in its search stays, and so does what it offers to put back.
        let mut known = if kept { std::mem::take(&mut self.crew_ui.known) } else { Default::default() };
        known.relink();
        // So do the folders that are on their way, and those of a hire that wait for a link.
        let folders = if kept { std::mem::take(&mut self.crew_ui.folders) } else { Default::default() };
        // The key that is typed stays in its field.
        let mut phone = if kept { std::mem::take(&mut self.crew_ui.phone) } else { Default::default() };
        phone.relink();
        let mut routines = if kept {
            std::mem::take(&mut self.crew_ui.routines)
        } else {
            crate::crew::routines::RoutinesUi::default()
        };
        let looks_lost = routines.relink();
        let mut initiative = if kept { std::mem::take(&mut self.crew_ui.initiative) } else { Default::default() };
        initiative.relink();
        let offers = if kept { std::mem::take(&mut self.crew_ui.offers) } else { Default::default() };
        let mut done = if kept { std::mem::take(&mut self.crew_ui.done) } else { Default::default() };
        done.relink();
        let mut groups = if kept { std::mem::take(&mut self.crew_ui.groups) } else { Default::default() };
        groups.relink();
        let mut rooms = if kept { std::mem::take(&mut self.crew_ui.rooms) } else { Default::default() };
        rooms.relink();
        let mut hand_offs = if kept { std::mem::take(&mut self.crew_ui.hand_offs) } else { Default::default() };
        hand_offs.relink();
        let mut remembered = if kept { std::mem::take(&mut self.crew_ui.remembered) } else { Default::default() };
        remembered.relink();
        let mut made = if kept { std::mem::take(&mut self.crew_ui.made) } else { Default::default() };
        made.relink();
        let mut skills = if kept { std::mem::take(&mut self.crew_ui.skills) } else { Default::default() };
        skills.relink();
        let mut skill_work = if kept { std::mem::take(&mut self.crew_ui.skill_work) } else { Default::default() };
        skill_work.relink();
        let mut works = if kept { std::mem::take(&mut self.crew_ui.works) } else { Default::default() };
        works.relink();
        let mut other_ai = if kept { std::mem::take(&mut self.crew_ui.other_ai) } else { Default::default() };
        other_ai.relink();
        let mut viewer = if kept { std::mem::take(&mut self.crew_ui.viewer) } else { Default::default() };
        viewer.relink();
        let feeds = if kept { std::mem::take(&mut self.crew_ui.feeds) } else { Default::default() };
        let intro = std::mem::take(&mut self.crew_ui.intro);
        // Half-typed edits, switches and the last ledger stay while the link comes back.
        let (mut approvals, mut approval) = if kept {
            (std::mem::take(&mut self.crew_ui.approvals), std::mem::take(&mut self.crew_ui.approval))
        } else {
            Default::default()
        };
        approvals.relink();
        approval.relink();
        // A half-filled hire waits for the new link too, in Code and in Crew, and so does a form
        // that changes a teammate.
        let code_tabs = if kept { std::mem::take(&mut self.crew_ui.code_tabs) } else { Default::default() };
        let mut editor = self.crew_ui.editor.take().filter(|_| kept);
        if let Some(e) = &mut editor {
            e.link_lost();
        }
        let mut profiles = if kept { std::mem::take(&mut self.crew_ui.profiles) } else { Default::default() };
        profiles.relink();
        self.crew_ui = crate::crew::members::Ui {
            place_loaded: kept && self.crew_ui.place_loaded,
            words: if kept { self.crew_ui.words } else { Default::default() },
            about,
            about_tab,
            role,
            memory,
            memory_undo,
            known,
            folders,
            phone,
            remembered,
            made,
            skills,
            skill_work,
            works,
            other_ai,
            viewer,
            routines,
            initiative,
            offers,
            done,
            groups,
            rooms,
            hand_offs,
            feeds,
            intro,
            approvals,
            approval,
            editor,
            code_tabs,
            from_code: self.crew_ui.from_code.take().filter(|_| kept),
            phone_list: self.crew_ui.phone_list.filter(|_| kept),
            profiles,
            ..Default::default()
        };
        self.crew_hires_relinked();
        self.say_looks_lost(looks_lost);
        self.session.sync.pre_auth_device = Some(Vec::new());
        // The held requests belong to the link that dropped: their calls fail as it closes.
        self.session.sync.legacy_migration = None;
        self.session.composer.agents_asked = false;
        self.session.sync.auth_methods_reading = false;
        self.session.sync.auth_methods_gave_up = false;
        self.custom_icons_link_reset();
        self.selector_reconnected();
        self.codex_auth_reconnected();
        // Agent-level facts (spawn, disconnect, browser and sign-in prompts)
        // arrive on this watch rather than on a session log. Settings can start
        // an account sign-in before a workspace record exists, so it is part of
        // the connection's first subscriptions.
        for watch in [
            WsWatchName::Projects,
            WsWatchName::ChatHistory,
            WsWatchName::Agents,
            WsWatchName::ChatActivity,
            WsWatchName::Crew,
        ] {
            self.send(Command::Watch {
                watch,
                scope: String::new(),
            });
        }
        self.crew_requests_watch();
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": self.device_key(shell_layout::KEY) }),
            Pending::ReadLayout,
        );
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": self.device_key(ACTIVE_PROJECT_KEY) }),
            Pending::ReadActiveProject,
        );
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": self.device_key(PREFS_KEY) }),
            Pending::ReadPrefs,
        );
        for shared in [Shared::AppSettings, Shared::Shortcuts] {
            self.call(
                WsRequestType::StoreRead,
                json!({ "key": shared.host_key() }),
                Pending::ReadShared(shared),
            );
        }
        self.list_chats();
        // ProjectSidebar reads the detected shells once on mount; the rail's Default shell
        // submenu and the terminal menus share that list.
        self.fetch_shells();
        self.ssh_begin();
        // A new chat starts with the registry's servers, so it is read with the connection
        // (`useAcpMcp`), not only once Connectors or Settings opens. A read left pending by a
        // dropped link never answers: this connection asks again.
        self.session.chat.acp.mcp_read_pending = false;
        if !self.session.chat.acp.mcp_servers_loaded {
            log::info!("[app] reading the MCP registry");
            self.acp_step(model::acp::Event::LoadMcpServers(Vec::new()));
        }
        self.layout_step(LayoutEvent::StartHydrate);
        self.palette_link_reset();
        // Last, so the boot reads keep their call numbers.
        self.sidebar_begin();
    }

    /// A watched store key changed (`StoreWatchState`: `exists` and the stored `value`). While
    /// this client's own write to the key is out, its reply settles the value instead.
    fn store_watched(&mut self, scope: &str, state: &Value) {
        if scope == self.device_key(model::crew::KEY) {
            if !self.crew_ui.place_loaded {
                self.crew_ui.place_loaded = true;
                self.crew_place_read(Ok(Some(state.clone())));
                if let model::crew::CrewPage::Member { id } = self.crew.crew_page.clone() {
                    if self.crew.loaded && self.crew.mode == model::crew::WorkspaceMode::Crew { self.show_crew_member(&id); }
                }
                self.leave_gone_group();
                self.restore_group_tabs();
            }
            return;
        }
        if scope == self.device_key(model::crew::WORDS_KEY) {
            return self.crew_words_watched(state);
        }
        if scope == model::settings::mcp::KEY {
            return self.mcp_watched(state);
        }
        if scope == crate::sidebar_sync::KEY {
            return self.sidebar_watched(state);
        }
        if scope.starts_with(crate::project_custom_icons::PREFIX) {
            return self.custom_icon_watched(scope, state);
        }
        let shared = Shared::PinnedCommands;
        if scope != shared.host_key() || self.session.sync.writing.contains_key(&shared) {
            return;
        }
        if state.get("exists").and_then(Value::as_bool) != Some(true) {
            return;
        }
        if let Some(value) = state.get("value").cloned().map(persistence::unwrap_stored) {
            self.pinned_commands_changed(value);
        }
    }

    /// The palette's pinned and recent lists, read the first time it opens on this link.
    pub(crate) fn read_palette_lists(&mut self) {
        if self.palette.read {
            return;
        }
        self.palette.read = true;
        // `useSharedKeySync`: a pin another device saves shows without a reload.
        self.send(Command::Watch {
            watch: WsWatchName::Store,
            scope: Shared::PinnedCommands.host_key().to_owned(),
        });
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": Shared::PinnedCommands.host_key() }),
            Pending::ReadShared(Shared::PinnedCommands),
        );
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": self.device_key(model::settings::palette::RECENT_KEY) }),
            Pending::ReadRecentCommands,
        );
    }

    /// The composers' agent reads (`acp/agents`, `agents/last-selected`); asked
    /// again after a reconnect. Settings can need them before a workspace shows.
    pub(crate) fn read_agents(&mut self) {
        let down = crate::connection::link_is_down(&self.session.status);
        if self.session.host.is_none() || down {
            return;
        }
        if !self.session.composer.agents_asked {
            self.session.composer.agents_asked = true;
            self.call(
                WsRequestType::StoreRead,
                json!({ "key": Shared::AcpAgents.host_key() }),
                Pending::ReadAgents(None),
            );
            self.call(
                WsRequestType::GetAcpAgentOverlay,
                json!({}),
                Pending::ReadAgentOverlay,
            );
            let key = self.device_key("agents/last-selected");
            self.call(
                WsRequestType::StoreRead,
                json!({ "key": key }),
                Pending::ReadLastAgent,
            );
        }
        self.read_auth_methods();
    }

    /// `shared/lww/acp/auth-methods`. A failed read is asked again after a dropped socket,
    /// or once more when a remember is waiting. A refused read is not asked on every poll.
    fn read_auth_methods(&mut self) {
        let down = crate::connection::link_is_down(&self.session.status);
        if down || (self.session.host.is_none() && !cfg!(test)) {
            return;
        }
        if self.session.sync.revisions.contains_key(&Shared::AcpAuthMethods)
            || self.session.sync.auth_methods_reading
            || self.session.sync.auth_methods_gave_up
        {
            return;
        }
        self.session.sync.auth_methods_reading = true;
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": Shared::AcpAuthMethods.host_key() }),
            Pending::ReadShared(Shared::AcpAuthMethods),
        );
    }

    /// A read the dropped socket failed (`closed`) is asked again once the link is live.
    fn agents_read_lost(&mut self, e: &WsError) {
        if e.code == CLOSED {
            self.session.composer.agents_asked = false;
        }
    }

    /// A signed socket is scoped to the id the host gave the device, not the one this client
    /// claimed, and the host refuses a device key under any other id (`STORE_KEY_SCOPE`). An
    /// unsigned socket keeps the claimed id, so this changes nothing there.
    /// Device-key requests sent before the reply named the id carried the claimed one: the
    /// host refuses them, so they go again under the new id and their first replies are
    /// dropped.
    pub(crate) fn adopt_host_device_id(&mut self, reply: &client::ws::AuthenticatedReply) {
        let early = self.session.sync.pre_auth_device.take().unwrap_or_default();
        let Some(device) = reply.device.as_ref().filter(|d| !d.id.is_empty() && d.id != self.session.device_id) else {
            return;
        };
        log::info!("[app] device keys use the id the host gave this device");
        let old = format!("device/{}/", self.session.device_id);
        self.session.device_id = device.id.clone();
        let legacy_token = self.legacy_migration_token(device);
        if legacy_token.is_some() {
            self.session.sync.legacy_migration = Some(Vec::new());
        }
        for (call, kind, mut payload, ledgered) in early {
            let Some(pending) = self.session.sync.pending.remove(&call) else { continue };
            if let Some(rest) = payload["key"].as_str().and_then(|k| k.strip_prefix(&old)) {
                payload["key"] = Value::from(self.device_key(rest));
            }
            self.request(kind, payload, pending, ledgered);
        }
        if let Some(legacy_token) = legacy_token {
            log::info!("[app] copying this browser's earlier device keys to the host's id");
            self.call(
                WsRequestType::StoreMigrateLegacyDevice,
                json!({ "legacyToken": legacy_token }),
                Pending::MigrateLegacyDevice,
            );
        }
    }

    /// The boot read of `project-prefs` has answered (read or failed).
    pub(crate) fn prefs_answered(&self) -> bool {
        self.session.sync.prefs == Read::Read(())
    }

    pub(crate) fn device_key(&self, key: &str) -> String {
        format!("device/{}/{key}", self.session.device_id)
    }

    pub(crate) fn send(&mut self, command: Command) {
        #[cfg(test)]
        self.session.sync.sent.push(command.clone());
        self.session.chat.follows.sent(&command);
        if let Some(host) = &mut self.session.host {
            host.send(command);
        }
    }

    pub(crate) fn call(&mut self, kind: WsRequestType, payload: Value, pending: Pending) {
        self.request(kind, payload, pending, false);
    }

    /// Sends a raw `/ws` request type outside `WsRequestType` (e.g. `browser_tab_*`).
    pub(crate) fn raw_call(&mut self, kind: impl Into<String>, payload: Value, pending: Pending) {
        self.raw_call_with(kind, payload, |_| pending);
    }

    /// A `raw_call` whose pending entry names its own call id.
    pub(crate) fn raw_call_with(
        &mut self,
        kind: impl Into<String>,
        payload: Value,
        pending: impl FnOnce(CallId) -> Pending,
    ) -> CallId {
        self.raw_call_inner(kind, payload, None, pending)
    }

    /// A raw request the host ledgers: the frame carries this client-minted `commandId`,
    /// and a replaced app link settles it like a typed command.
    pub(crate) fn raw_call_with_command_id(
        &mut self,
        kind: impl Into<String>,
        payload: Value,
        command_id: String,
        pending: impl FnOnce(CallId) -> Pending,
    ) -> CallId {
        self.raw_call_inner(kind, payload, Some(command_id), pending)
    }

    fn raw_call_inner(
        &mut self,
        kind: impl Into<String>,
        payload: Value,
        command_id: Option<String>,
        pending: impl FnOnce(CallId) -> Pending,
    ) -> CallId {
        self.session.sync.next_call += 1;
        let call = self.session.sync.next_call;
        self.session.sync.pending.insert(call, pending(call));
        if command_id.is_some() {
            self.session.sync.ledgered.insert(call);
        }
        self.send(Command::RawCall {
            call,
            kind: kind.into(),
            payload,
            command_id,
        });
        call
    }

    /// A mutating request the host ledgers: it carries a command id and survives a reconnect.
    pub(crate) fn command(&mut self, kind: WsRequestType, payload: Value, pending: Pending) {
        self.request(kind, payload, pending, true);
    }

    pub(crate) fn next_ws_call_id(&mut self, pending: Pending) -> CallId {
        self.session.sync.next_call += 1;
        let call = self.session.sync.next_call;
        self.session.sync.pending.insert(call, pending);
        call
    }

    fn request(&mut self, kind: WsRequestType, payload: Value, pending: Pending, ledgered: bool) {
        let call = self.next_ws_call_id(pending);
        self.dispatch(call, kind, payload, ledgered);
    }

    fn dispatch(
        &mut self,
        call: CallId,
        kind: WsRequestType,
        payload: Value,
        ledgered: bool,
    ) {
        if ledgered {
            self.session.sync.ledgered.insert(call);
        }
        if let Some(early) = &mut self.session.sync.pre_auth_device
            && payload["key"].as_str().is_some_and(|k| k.starts_with("device/"))
        {
            early.push((call, kind, payload.clone(), ledgered));
        }
        if let Some(held) = &mut self.session.sync.legacy_migration
            && payload["key"].as_str().is_some_and(|k| k.starts_with("device/"))
        {
            held.push((call, kind, payload, ledgered));
            return;
        }
        self.send(Command::Call {
            call,
            kind,
            payload,
            ledgered,
        });
    }

    /// The chat list the host answered: the rail shows it.
    pub(crate) fn chats_listed(&mut self, result: Result<Option<Value>, WsError>) {
        // In step with the rail's list: a list replaces it, an empty answer clears it, and a
        // failed or unreadable one keeps it, as it keeps the rows.
        match &result {
            Ok(Some(Value::Array(rows))) => {
                let rows: Vec<_> = rows.iter().filter_map(model::acp::index_entry_from_summary).collect();
                // An unchanged list keeps its revision, so the rail's cache stamp holds.
                if *self.rail.listed != rows {
                    *self.rail.listed = rows;
                }
            }
            Ok(None) if !self.rail.listed.is_empty() => self.rail.listed.clear(),
            _ => {}
        }
        match result.map(|r| r.map(parse_chat_list)) {
            Ok(Some(Ok((list, namespaces)))) => {
                self.session.chats_list_error = false;
                for (session_id, namespace) in namespaces {
                    self.session.composer.namespaces.insert(session_id, namespace);
                }
                self.session.chats.replace(list);
                self.cache_listed_chats();
            }
            Ok(Some(Err(e))) => log::warn!("[app] unreadable chat list: {e}"),
            Ok(None) => {
                self.session.chats_list_error = false;
                self.session.chats.replace(Vec::new());
            }
            Err(e) => {
                log::warn!("[app] listing chats failed: {}: {}", e.code, e.message);
                if !self.session.chats.is_loaded {
                    self.session.chats_list_error = true;
                }
            }
        }
    }

    pub(crate) fn list_chats(&mut self) {
        self.call(
            WsRequestType::ListPersistedSessions,
            json!({}),
            Pending::ListChats,
        );
    }

    /// Runs the outputs the link queued; true when the state changed.
    pub(crate) fn pump(&mut self, now: f64) -> bool {
        let Some(host) = &mut self.session.host else {
            return false;
        };
        let outputs = host.drain(now);
        let fetched = host.fetched();
        let streamed = host.streamed();
        let changed = self.apply_all(outputs) || !fetched.is_empty() || !streamed.is_empty();
        // After the outputs: one of them may have moved the host to another address.
        if let Some(host) = &mut self.session.host {
            host.send_released();
        }
        for (tag, frame) in streamed {
            if let crate::host::Fetch::Worktree(tag) = tag {
                self.worktree_frame(&tag, &frame);
            }
        }
        for (tag, result) in fetched {
            match tag {
                crate::host::Fetch::Skills(root) => self.skills_listed(root, result),
                crate::host::Fetch::SkillIndex(root) => self.skill_index_read(root, result),
                crate::host::Fetch::FactoryKey => self.factory_key_fetched(result),
                crate::host::Fetch::ReleaseNotes => self.whats_new_fetched(result),
                crate::host::Fetch::LinkPreview(url) => self.link_preview_fetched(url, result),
                crate::host::Fetch::ProjectIcon { project, path } => {
                    self.project_icon_fetched(project, path, result)
                }
                crate::host::Fetch::McpIcons(fingerprint) => {
                    self.mcp_icons_fetched(fingerprint, result)
                }
                crate::host::Fetch::Listing { dir, root } => self.listing_read(dir, &root, result),
                crate::host::Fetch::MentionSearch { host, id, root } => {
                    self.mention_searched(&host, id, &root, result)
                }
                tag @ (crate::host::Fetch::ExplorerList(_)
                | crate::host::Fetch::ExplorerOp(_)
                | crate::host::Fetch::ExplorerSearch(_)) => self.explorer_fetched(tag, result),
                crate::host::Fetch::Git(task) => self.git_replied(task, result),
                crate::host::Fetch::Github(task) => self.github_replied(task, result),
                crate::host::Fetch::GithubHandoff(tag) => self.github_handoff_fetched(tag, result),
                crate::host::Fetch::History(tag) => self.history_replied(tag, result),
                crate::host::Fetch::Settings(tag) => self.idle_replied(tag, result),
                crate::host::Fetch::Policy(tag) => self.policy_fetched(tag, result),
                crate::host::Fetch::ComuPermissions(tag) => {
                    self.comu_permissions_fetched(tag, result)
                }
                crate::host::Fetch::Strip(tag) => self.strip_fetched(tag, result),
                crate::host::Fetch::TroupeConnect(tag) => self.troupe_connect_fetched(tag, result),
                crate::host::Fetch::TroupeMcp(tag) => self.troupe_mcp_fetched(tag, result),
                crate::host::Fetch::Privacy(tag) => self.privacy_fetched(tag, result),
                crate::host::Fetch::ClientReport(report) => self.client_reported(report, result),
                crate::host::Fetch::Shells => self.shells_listed(result),
                crate::host::Fetch::ProjectEnv {
                    request,
                    project,
                    root,
                } => self.env_read((request, project, root), result),
                crate::host::Fetch::ProjectSecret(call) => self.project_secret_replied(call, result),
                crate::host::Fetch::Gitignore { project, why } => {
                    self.gitignore_parsed(&project, why, result)
                }
                crate::host::Fetch::Mcp(effect) => self.mcp_fetched(*effect, result),
                crate::host::Fetch::McpPoll(url) => self.mcp_polled(&url, result),
                crate::host::Fetch::BugReport(step) => self.bug_report_fetched(step, result),
                crate::host::Fetch::FactoryKeySave { host, config_id } => {
                    self.factory_key_saved(host, config_id, result)
                }
                crate::host::Fetch::About(tag) => self.about_fetched(tag, result),
                crate::host::Fetch::AboutServerConfig(generation) => self.about_server_config_fetched(generation, result),
                crate::host::Fetch::Catalog(tag) => self.catalog_fetched(tag, result),
                crate::host::Fetch::Automation(tag) => self.automation_replied(tag, result),
                crate::host::Fetch::Canvas(tag) => self.canvas_fetched(tag, result),
                crate::host::Fetch::Worktree(tag) => self.worktree_replied(tag, result),
                crate::host::Fetch::Browse { session, path } => {
                    self.folder_picker_listed(session, &path, result)
                }
                crate::host::Fetch::FileLink(request) => self.file_link_answered(request, result),
                crate::host::Fetch::CrewFolder(path) => self.crew_folder_read(&path, result),
                crate::host::Fetch::CrewMade(id) => self.crew_made_listed(&id, result),
                crate::host::Fetch::CrewViewer(ticket, ask) => self.viewer_answered(ticket, ask, result),
                crate::host::Fetch::FolderEmpty(path) => self.folder_emptiness(path, result),
                crate::host::Fetch::NewProject(run) => self.new_project_answered(run, result),
                crate::host::Fetch::HtmlPreview(tag) => self.html_preview_replied(tag, result),
                crate::host::Fetch::CardCall { session, call } => self.card_call_replied(session, *call, result),
                crate::host::Fetch::HostHealth => self.host_health(result),
                tag => self.editor_fetched(tag, result),
            }
        }
        changed
    }

    /// One `/ws` output.
    pub fn apply(&mut self, output: Output) {
        self.apply_all([output]);
    }

    /// A batch of `/ws` outputs, such as one pump's; true when one may change
    /// what the view shows. Screencast frames a newer frame of the same tab
    /// replaced within the batch are never decoded.
    pub fn apply_all(&mut self, outputs: impl IntoIterator<Item = Output>) -> bool {
        let mut changed = false;
        for output in outputs {
            changed |= !self.browser_reply_is_quiet(&output);
            self.apply_one(output);
        }
        self.browser_decode_pending_frames();
        changed
    }

    fn apply_one(&mut self, output: Output) {
        self.session.chat.follows.received(&output);
        match output {
            Output::Status(status) => {
                if let Status::Halted { code, message } = &status {
                    log::warn!("[app] the server refused this client: {code}: {message}");
                    self.device_trust_status_halted(code);
                }
                let previous = self.session.status.clone();
                let became_live = status == Status::Live && previous != Status::Live;
                self.session.connection.note_control(&status, self.now);
                self.session.status = status;
                self.host_switcher_status_changed(&self.session.status.clone());
                self.note_link_status(&previous);
                if became_live {
                    // A new link or an automatic reconnect: retry an unknown read failure.
                    self.selector_reconnected();
                    self.codex_auth_reconnected();
                    self.agents_link_live();
                    self.canvas_reconnected();
                    self.browser_reconnected();
                    self.explorer_retry_root();
                    self.unread_reconnected();
                    self.reread_lost_writes();
                    self.sidebar_reconnected();
                    self.prefs_save_owed();
                    self.crew_link_back();
                    // Authentication has established the device partition. A legacy copy
                    // finishes before its first snapshot is read.
                    if self.session.sync.legacy_migration.is_none() {
                        self.read_crew_place();
                    }
                }
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state } if crew_rooms::scope_group(&scope).is_some() => {
                self.crew_room_watched(&scope, &state, false);
            }
            Output::WatchDelta { watch: WsWatchName::Crew, scope, delta } if crew_rooms::scope_group(&scope).is_some() => {
                self.crew_room_watched(&scope, &delta, true);
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state } if scope == model::crew_remembered::SCOPE => {
                self.crew_remembered_watched(&state, false);
            }
            Output::WatchDelta { watch: WsWatchName::Crew, scope, delta } if scope == model::crew_remembered::SCOPE => {
                self.crew_remembered_watched(&delta, true);
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state } if scope == model::crew_made::SCOPE => {
                self.crew_made_watched(&state, false);
            }
            Output::WatchDelta { watch: WsWatchName::Crew, scope, delta } if scope == model::crew_made::SCOPE => {
                self.crew_made_watched(&delta, true);
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state } if scope == model::crew_works::SCOPE => {
                self.crew_works_watched(&state, false);
            }
            Output::WatchDelta { watch: WsWatchName::Crew, scope, delta } if scope == model::crew_works::SCOPE => {
                self.crew_works_watched(&delta, true);
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state } if scope == model::crew_messenger::SCOPE => {
                self.crew_phone_watched(&state, false);
            }
            Output::WatchDelta { watch: WsWatchName::Crew, scope, delta } if scope == model::crew_messenger::SCOPE => {
                self.crew_phone_watched(&delta, true);
            }
            Output::WatchState { watch: WsWatchName::Crew, scope, state }
            | Output::WatchDelta { watch: WsWatchName::Crew, scope, delta: state } => match scope.as_str() {
                model::crew_routines::SCOPE => self.crew_routines_watched(&state),
                model::crew_initiative::SCOPE => self.crew_initiative_watched(&state),
                model::crew_skills::SCOPE => self.crew_skills_watched(&state),
                crate::crew::approvals::SCOPE => self.crew_requests_watched(&state),
                crew_rooms::GROUPS_SCOPE => self.crew_rooms_activity(&state),
                _ => {
                    self.crew_hires_view_read();
                    self.crew_watched(state);
                }
            },
            Output::WatchState {
                watch: WsWatchName::Projects,
                state,
                ..
            }
            | Output::WatchDelta {
                watch: WsWatchName::Projects,
                delta: state,
                ..
            } => match serde_json::from_value::<ProjectList>(state) {
                Ok(list) => self.registry_list(list),
                Err(e) => log::warn!("[app] unreadable projects frame: {e}"),
            },
            Output::WatchState {
                watch: WsWatchName::Store,
                scope,
                state,
            }
            | Output::WatchDelta {
                watch: WsWatchName::Store,
                scope,
                delta: state,
            } => self.store_watched(&scope, &state),
            Output::WatchState {
                watch: WsWatchName::Agents,
                state,
                ..
            } => self.acp_step(model::acp::Event::AgentsWatchState(state)),
            Output::WatchDelta {
                watch: WsWatchName::Agents,
                delta,
                ..
            } if crate::settings_accounts::live::is_usage_push(&delta) => self.usage_pushed(delta),
            Output::WatchDelta {
                watch: WsWatchName::Agents,
                delta,
                ..
            } => self.acp_step(model::acp::Event::AgentsWatchDelta(delta)),
            Output::WatchDelta {
                watch: WsWatchName::ChatHistory,
                delta,
                ..
            } => {
                if delta["event"] == "worktree_branch_renamed" {
                    self.worktree_branch_renamed(&delta["payload"]);
                }
                self.list_chats();
            }
            Output::WatchState {
                watch: WsWatchName::BrowserScreencast,
                scope,
                state,
            }
            | Output::WatchDelta {
                watch: WsWatchName::BrowserScreencast,
                scope,
                delta: state,
            } => self.browser_screencast_frame(&scope, state),
            Output::WatchState {
                watch: WsWatchName::ChatActivity,
                state,
                ..
            } => self.chat_activity_watched(Some(state), None),
            Output::WatchDelta {
                watch: WsWatchName::ChatActivity,
                delta,
                ..
            } => self.chat_activity_watched(None, Some(delta)),
            Output::WatchState {
                watch: WsWatchName::Ssh,
                state,
                ..
            } => self.ssh_watched(Some(state), None),
            Output::WatchDelta {
                watch: WsWatchName::Ssh,
                delta,
                ..
            } => self.ssh_watched(None, Some(delta)),
            Output::WatchState {
                watch: WsWatchName::Fs,
                scope,
                state,
            } => self.fs_state(&scope, &state),
            Output::WatchDelta {
                watch: WsWatchName::Fs,
                scope,
                delta,
            } => self.fs_delta(&scope, &delta),
            Output::WatchRefused {
                watch,
                scope,
                error,
            } => {
                log::warn!(
                    "[app] watch {watch:?} refused: {}: {}",
                    error.code,
                    error.message
                );
                if watch == WsWatchName::Fs {
                    self.fs_ended(&scope);
                }
                if watch == WsWatchName::ChatActivity {
                    self.chat_activity_refused(&error);
                }
                if watch == WsWatchName::Crew {
                    match scope.as_str() {
                        model::crew_routines::SCOPE => self.crew_routines_refused(&error),
                        model::crew_initiative::SCOPE => self.crew_initiative_refused(&error),
                        model::crew_skills::SCOPE => self.crew_skills_refused(&error),
                        crate::crew::approvals::SCOPE => self.crew_requests_refused(&error),
                        // An older host has none of this, and nothing is shown.
                        model::crew_remembered::SCOPE => self.crew_ui.remembered.heard = true,
                        model::crew_made::SCOPE => {}
                        model::crew_works::SCOPE => self.crew_works_refused(&error),
                        model::crew_messenger::SCOPE => self.crew_phone_refused(&error),
                        // Only the crew's own watch says that there is no crew.
                        scope if scope == crew_rooms::GROUPS_SCOPE || crew_rooms::scope_group(scope).is_some() => {
                            self.crew_room_refused(scope, &error);
                        }
                        _ => {
                            self.crew_hires_view_read();
                            self.crew_watch_failed(&error);
                        }
                    }
                }
            }
            Output::Route { host_id, base_url } => self.route_adopted(&host_id, &base_url),
            Output::Authenticated(reply) => {
                self.adopt_host_device_id(&reply);
                self.device_trust_authenticated(&reply);
                self.remote_authenticated(&reply);
                self.push_authenticated(&reply);
            }
            Output::DeviceWaiting { approval_code } => {
                self.device_trust_waiting(approval_code);
                self.push_device_waiting();
            }
            Output::Reply { call, result } => self.reply(call, result),
            Output::Event(event) => {
                self.remote_routes_changed(&event);
                self.device_trust_event(&event);
                self.chat_event(event);
            }
            Output::Subscribed(reply) => {
                self.comu_recovered(&reply.session_id, reply.comu_state.as_ref());
                self.replay_mcp_installs(&reply.session_id, reply.pending_mcp_installs);
                self.replay_pending_permissions(&reply.session_id, reply.pending_permissions);
                self.replay_pending_consents(&reply.session_id, reply.pending_consents);
                self.replay_pending_questions(&reply.session_id, reply.pending_questions);
                if reply.pending_elicitations.is_some() {
                    self.session.chat.acp.note_listed_requests(&reply.session_id, reply.head_seq);
                }
                self.replay_pending_elicitations(&reply.session_id, reply.pending_elicitations);
            }
            Output::Snapshot(snapshot) => self.install_snapshot(snapshot),
            Output::Degraded { session_id } => self.session_degraded(&session_id),
            Output::SessionLost { session_id, error } => self.session_lost(&session_id, &error),
            Output::RawEvent {
                sid,
                seq,
                kind,
                payload,
            } => {
                if !self.comu_raw_event(&kind, &payload) {
                    self.browser_raw_event(sid, seq, &kind, payload);
                }
            }
            Output::Unhandled(frame) => self.canvas_ws_frame(*frame),
            _ => {}
        }
    }

    fn reply(&mut self, call: CallId, result: Result<Option<Value>, WsError>) {
        self.session.sync.ledgered.remove(&call);
        let Some(pending) = self.session.sync.pending.remove(&call) else {
            return;
        };
        match pending {
            Pending::Crew(call) => self.crew_reply(call, result),
            Pending::ReadSidebarLayout => self.sidebar_read(result),
            Pending::WriteSidebarLayout(write) => {
                let (next, write) = *write;
                self.sidebar_written(next, write, result);
            }
            Pending::RereadSidebarLayout(attempt) => self.sidebar_reread(attempt, result),
            Pending::ReadLayout => {
                let outcome = match result {
                    Ok(reply) => stored_value(reply).map(|data| ReadOutcome::Found { data }),
                    Err(e) => Some(ReadOutcome::Failed { code: e.code }),
                };
                self.layout_step(LayoutEvent::Hydrate(outcome));
            }
            Pending::ReadActiveProject => {
                let saved = match result {
                    Ok(reply) => stored_value(reply)
                        .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)),
                    Err(e) => {
                        log::warn!("[app] reading the active project failed: {}", e.code);
                        None
                    }
                };
                self.session.sync.saved_active = Read::Read(saved);
                self.release_held();
            }
            Pending::ReadPrefs => {
                let mut unread = false;
                let record = match result {
                    Ok(reply) => stored_value(reply).and_then(|v| {
                        match serde_json::from_value::<Record>(v) {
                            Ok(record) => Some(record),
                            Err(e) => {
                                log::warn!("[app] unreadable project prefs: {e}");
                                unread = true;
                                None
                            }
                        }
                    }),
                    Err(e) => {
                        log::warn!("[app] reading the project prefs failed: {}", e.code);
                        unread = true;
                        None
                    }
                };
                // Saved groups unknown: the shared sidebar layout is not imported from this device.
                let recovered = self.session.sidebar.prefs_unread && !unread;
                self.session.sidebar.prefs_unread = unread;
                if recovered && self.session.projects.store.is_loaded {
                    self.prefs_fill_projects(record.as_ref());
                    // A new link read the prefs an earlier one could not: their groups and order
                    // join the store before anything imports it.
                    self.sidebar_merge_recovered(record.as_ref());
                }
                self.projects_step(ProjectEvent::LoadProjectPrefs(record));
                self.session.sync.prefs = Read::Read(());
                self.release_held();
                self.hydrate_project_secrets();
                self.prefs_save_owed();
            }
            Pending::RereadPrefs => self.sidebar_prefs_reread(result),
            Pending::ReadRecentCommands => match result {
                Ok(reply) => self.recent_commands_loaded(stored_value(reply)),
                Err(e) => self.recent_commands_unread(&e.code),
            },
            Pending::ReadDiffMode => match result {
                Ok(reply) => self.diff_mode_loaded(stored_value(reply)),
                Err(e) => self.diff_mode_unread(&e.code),
            },
            Pending::ReadSnoozes => match result {
                Ok(reply) => self.snoozes_loaded(stored_value(reply)),
                Err(e) => self.snoozes_unread(&e.code),
            },
            Pending::ReadMentionRecents { partition, legacy } => {
                self.mention_recents_read(partition, legacy, result)
            }
            Pending::ReadDraft(host, seq) => self.saved_draft_read_seq(host, Some(seq), result),
            Pending::WriteDraft(host) => self.saved_draft_written(host, result),
            Pending::ReadShared(shared) => match result {
                Ok(reply) => {
                    let revision = reply
                        .as_ref()
                        .and_then(|r| r.get("revision"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if shared == Shared::AcpAuthMethods {
                        self.session.sync.auth_methods_reading = false;
                        self.session.sync.auth_methods_gave_up = false;
                    }
                    let value = stored_value(reply);
                    if let Some(own) = self.own_change_over_read(shared, revision, value.as_ref()) {
                        match shared {
                            // A load only adds the methods this client doesn't know.
                            Shared::AcpAuthMethods => self.shared_changed(shared, own),
                            _ => self.shared_loaded(shared, Some(own)),
                        }
                        return;
                    }
                    self.session.sync.revisions.insert(shared, revision);
                    self.shared_read_settled(shared, value);
                }
                Err(e) => {
                    log::warn!("[app] reading {} failed: {}", shared.host_key(), e.code);
                    if self.lost_write_unread(shared, &e.code) {
                        self.session.sync.auth_methods_reading &= shared != Shared::AcpAuthMethods;
                        return;
                    }
                    if shared == Shared::AppSettings && self.shared_read(shared) {
                        // Read before (the link was replaced since): what the screen shows
                        // stands. The defaults would go out with the next change.
                        return;
                    }
                    self.shared_read_failed(shared, &e.code);
                    match shared {
                        Shared::AppSettings => self.settings_loaded(Err(e.code.clone())),
                        Shared::PinnedCommands => self.pinned_commands_unread(&e.code),
                        Shared::AcpAuthMethods => {
                            self.session.sync.auth_methods_reading = false;
                            if e.code != CLOSED {
                                self.session.sync.auth_methods_gave_up = true;
                            }
                        }
                        Shared::Shortcuts | Shared::AcpAgents => {}
                    }
                    self.unread_rebase(shared);
                }
            },
            Pending::WriteShared(shared) => match result {
                Ok(reply) => {
                    if let Some(revision) = reply
                        .as_ref()
                        .and_then(|r| r.get("revision"))
                        .and_then(Value::as_u64)
                    {
                        self.session.sync.revisions.insert(shared, revision);
                    }
                    let held = (shared == Shared::AcpAgents).then(|| stored_value(reply.clone())).flatten();
                    if let Some(next) = self.waiting_after_write(shared, merged_value(reply.as_ref()), held.clone()) {
                        self.write_shared(shared, next);
                    } else {
                        if shared == Shared::AcpAgents {
                            self.agents_all_saved();
                        }
                        if let Some(merged) = held.or_else(|| merged_value(reply.as_ref())) {
                            // The host kept fields another device wrote since our read: show
                            // what it holds now, as the web client's `notifyShared` does.
                            self.shared_changed(shared, merged);
                        }
                    }
                }
                Err(e) => {
                    let held = self.hold_lost_write(shared, &e.code);
                    if !held {
                        self.session.sync.writing.remove(&shared);
                    }
                    let has_queued = if held {
                        // The newest value goes out once the read answers.
                        true
                    } else if let Some(next) = self.session.sync.queued.remove(&shared) {
                        self.write_shared(shared, next);
                        true
                    } else {
                        false
                    };
                    log::warn!(
                        "[app] writing {} failed: {}: {}",
                        shared.host_key(),
                        e.code,
                        e.message
                    );
                    if shared == Shared::AcpAgents {
                        if !has_queued {
                            // The selector's setup screen shows the failure itself.
                            self.selector_agents_saved(Err(e.message.clone()));
                        }
                        self.agents_saved(Err(e.message.clone()));
                    } else if shared != Shared::AcpAuthMethods && !held {
                        self.toast_error("Failed to save the setting", &e.message);
                    }
                }
            },
            Pending::ReadAgents(open) => {
                match result {
                Ok(reply) => {
                    let revision = reply
                        .as_ref()
                        .and_then(|r| r.get("revision"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let value = stored_value(reply);
                    let own = self.own_change_over_read(Shared::AcpAgents, revision, value.as_ref());
                    if own.is_none() {
                        self.session.sync.revisions.insert(Shared::AcpAgents, revision);
                        self.session.sync.agreed.insert(Shared::AcpAgents, value.clone().unwrap_or_else(|| json!([])));
                    }
                    self.agents_loaded(own.or(value));
                }
                Err(e) => {
                    log::warn!("[app] reading the agent configs failed: {}", e.code);
                    self.agents_read_lost(&e);
                }
            }
                if let Some(open) = open {
                    self.acp_step(model::acp::Event::AgentConfigsRead(open));
                    self.settle_deferred_history_follows();
                }
            }
            Pending::ReadLastAgent => match result {
                Ok(reply) => {
                    self.last_agent_loaded(stored_value(reply));
                    self.troupe_connect_check_waiting_launch();
                }
                Err(e) => {
                    log::warn!("[app] reading the last agent failed: {}", e.code);
                    self.agents_read_lost(&e);
                    if e.code != CLOSED {
                        self.last_agent_loaded(None);
                        self.troupe_connect_check_waiting_launch();
                    }
                }
            },
            Pending::ReadAgentOverlay => match result {
                Ok(Some(reply)) => self.agent_icons.apply_overlay(&reply),
                Ok(None) => {}
                Err(e) => log::warn!("[app] reading the agent overlay failed: {}", e.code),
            },
            Pending::Prompt {
                session_id,
                turn_id,
            } => self.prompt_settled(session_id, turn_id, result),
            Pending::Steer(session_id, steer_id) => self.steer_settled(session_id, steer_id, result),
            Pending::ForkChat => self.fork_settled(result),
            Pending::Answer(answer) => self.answer_settled(*answer, result),
            Pending::StopSubagent(id) => self.subagent_stop_settled(id, result),
            Pending::DiscardEmptyChat(id) => self.empty_chat_discard_settled(&id, result),
            Pending::ChatRead {
                session_id,
                point,
                attempt,
            } => self.chat_read_replied(session_id, point, attempt, result),
            Pending::BrowserConsent(ticket) => self.browser_consent_settled(*ticket, result),
            Pending::ComuConsent(ticket) => self.comu_consent_settled(*ticket, result),
            Pending::BrowserStop(session_id) => self.browser_stop_settled(session_id, result),
            Pending::Control(effect) => self.control_settled(call, *effect, result),
            Pending::ComposerOptions(effect) => self.composer_options_read(*effect, result),
            Pending::SavedPicks(config_id) => self.saved_picks_read(config_id, result),
            Pending::RejectedValues(config_id, kind) => self.rejected_values_replied(config_id, kind, result),
            Pending::Agent(effect) => self.agent_command_settled(*effect, result),
            Pending::LaunchSpawn(seq) if seq == self.session.composer.launch_seq => {
                self.launch_spawned(result)
            }
            Pending::LaunchSession(agent_id, seq, servers) if seq == self.session.composer.launch_seq => {
                self.launch_created(agent_id, servers, result)
            }
            Pending::LaunchSpawn(_) => self.cancelled_launch_replied(None, result),
            Pending::LaunchSession(agent_id, ..) => {
                self.cancelled_launch_replied(Some(agent_id), result)
            }
            Pending::MigrateLegacyDevice => self.legacy_device_migrated(result),
            Pending::ReadHistory(project) => self.history_read(project, result),
            Pending::ClearHistory(project) => self.history_cleared(project, result),
            Pending::Snapshots(call) => self.snapshots_replied(call, result),
            Pending::Ssh(call) => self.ssh_replied(call, result),
            Pending::Canvas(call) => self.canvas_ws_reply(call, result),
            Pending::Browser(call) => self.browser_ws_reply(call, result),
            Pending::Mcp(effect) => self.mcp_loaded(*effect, result),
            Pending::McpInstallAnswer(effect) => self.mcp_install_answered(*effect, result),
            Pending::McpSave(effect, action) => self.mcp_saved(*effect, action, result),
            Pending::Subagents(call) => self.subagents_answered(call, result),
            Pending::CustomIcon(call) => self.custom_icon_answered(call, result),
            Pending::Agents(call) => self.agents_answered(call, result),
            Pending::Accounts(call) => self.accounts_answered(call, result),
            Pending::CodexAuth => self.codex_auth_listed(result),
            Pending::Selector(call) => self.selector_replied(call, result),
            Pending::SessionCommand(effect) => self.session_command_settled(*effect, result),
            Pending::AccountChip(call) => self.account_chip_answered(*call, result),
            Pending::LimitResume(call) => self.limit_resume_answered(*call, result),
            Pending::GithubLinks(call) => self.github_links_replied(call, result),
            Pending::PhoneFolder(project, read) => self.phone_folder_read(&project, read, result),
            Pending::PhoneFolderWritten(project) => self.phone_folder_written(&project, result),
            Pending::PushConfig(generation) => self.push_config_replied(generation, result),
            Pending::PushSubscribe(generation) => self.push_subscribe_replied(generation, result),
            Pending::PushUnsubscribe(generation) => {
                self.push_unsubscribe_replied(generation, result)
            }
            Pending::DeviceTrust(call) => self.device_trust_replied(call, result),
            Pending::StopTunnel => self.tunnel_stopped(result),
            Pending::SetLan => self.lan_set_replied(result),
            Pending::RotateToken => self.server_token_rotated(result),
            Pending::AgentAuthRedirect(agent_id) => {
                self.agent_auth_redirect_settled(agent_id, result)
            }
            Pending::ListChats => self.chats_listed(result),
            Pending::IndexReload(effect) => self.index_reloaded(*effect, result),
            Pending::ReadWorkspace(project_id) => match result {
                Ok(reply) => {
                    let key = self.device_key(&format!("terminals/{project_id}"));
                    let record = stored_value(reply);
                    self.call(
                        WsRequestType::StoreRead,
                        json!({ "key": key }),
                        Pending::ReadTerminals { project_id, record },
                    );
                }
                Err(e) if self.session.sync.reading.as_deref() == Some(project_id.as_str()) && self.project_switch_failed(&project_id) => {
                    log::warn!("[app] reading the workspace of {project_id} failed: {}; the switch went back", e.code);
                }
                Err(e) => {
                    log::warn!(
                        "[app] reading the workspace of {project_id} failed: {}; its stored record is left unwritten",
                        e.code
                    );
                    self.session.sync.unwritable.insert(project_id.clone());
                    self.workspace_read(&project_id, None, None);
                }
            },
            Pending::ReadTerminals { project_id, record } => {
                let terminals = match result {
                    Ok(reply) => {
                        let list =
                            stored_value(reply).and_then(|layout| layout.get("terminals").cloned());
                        self.terminal_layout_read(&project_id, list.as_ref());
                        list.and_then(|list| serde_json::from_value(list).ok())
                    }
                    Err(e) => {
                        log::warn!("[app] reading a terminal layout failed: {}", e.code);
                        // Read again later: no layout save runs until it is read.
                        self.terminal_layout_unread(&project_id);
                        None
                    }
                };
                self.workspace_read(&project_id, record, terminals);
            }
            Pending::WriteTerminalLayout(project_id) => {
                self.terminal_layout_written(&project_id, result.map(|_| ()))
            }
            Pending::RefreshTerminalLayout(project_id) => {
                self.terminal_layout_refreshed(&project_id, result.map(stored_value))
            }
            Pending::RereadTerminalLayout(project_id) => match result.map(stored_value) {
                Ok(layout) => {
                    let list = layout.and_then(|layout| layout.get("terminals").cloned());
                    self.terminal_layout_read(&project_id, list.as_ref());
                }
                Err(e) => {
                    log::warn!("[app] reading a terminal layout again failed: {}", e.code);
                    self.terminal_layout_unread(&project_id);
                }
            },
            Pending::Write(key) => {
                if let Err(e) = &result {
                    log::warn!("[app] writing {key} failed: {}: {}", e.code, e.message);
                }
            }
            Pending::WritePrefs { signature, drops, generation } => {
                if let Err(e) = &result {
                    log::warn!(
                        "[app] writing the project prefs failed: {}: {}",
                        e.code,
                        e.message
                    );
                    self.projects_step(ProjectEvent::PrefsWriteFailed(signature));
                }
                self.prefs_saved(result.is_ok());
                self.prefs_write_settled(drops, result.is_ok(), generation);
            }
            Pending::ProjectCommand(command, resent) => {
                self.project_command_replied(*command, resent, result)
            }
            Pending::RestoreProject(project) => self.project_restored(&project, result),
            Pending::SetDefault(project) => self.default_project_set(&project, result),
            Pending::RenameChat(session_id, seq, title) => {
                self.chat_renamed(
                    &session_id,
                    seq,
                    &title,
                    result
                        .as_ref()
                        .map(|reply| reply.as_ref().and_then(|r| r.get("title")).and_then(Value::as_str).map(str::to_owned))
                        .map_err(|e| format!("{}: {}", e.code, e.message)),
                );
            }
            Pending::Stop(session_id, turn_id) => self.stop_answered(session_id, turn_id, result),
            Pending::Host(what) => {
                if let Err(e) = result {
                    log::warn!("[app] {what} failed: {}: {}", e.code, e.message);
                    self.toast_error(what, &e.message);
                }
            }
            Pending::AddProject(id) => {
                // A new project's creation run reports its own failure.
                let ran = self.new_project_registered(
                    &id,
                    result.as_ref().map(|_| ()).map_err(|e| e.message.clone()),
                );
                let imported = self.group_import_registered(&id, result.is_ok());
                match result {
                    Ok(_) => {
                        self.session.sync.select_when_listed = Some(id.clone());
                        if self.session.projects.store.projects.iter().any(|p| p.id == id) {
                            self.select_project(&id);
                        }
                    }
                    Err(e) => {
                        log::warn!("[app] add_project failed: {}: {}", e.code, e.message);
                        if imported {
                            self.toast_error(
                                "Error",
                                &format!("Failed to create project from folder: {}", e.message),
                            );
                        } else if !ran {
                            self.toast_error("Failed to create the project", &e.message);
                        }
                    }
                }
            }
            Pending::PagePayload(effect) => self.history_payload_read(*effect, true, result),
            Pending::Payload(effect) => self.history_payload_read(*effect, false, result),
            Pending::ReadNotes(chat) => self.notes_loaded(chat, result),
            Pending::MentionTranscript { host, seq, member } => {
                self.mention_transcript_read(host, seq, member, result)
            }
            Pending::WriteNotes(chat) => self.notes_written(chat, result),
            Pending::WriteWorkspace(project_id) => {
                if let Err(e) = result {
                    log::warn!(
                        "[app] writing the workspace of {project_id} failed: {}: {}",
                        e.code,
                        e.message
                    );
                    // The next change writes again, even back to the value that failed.
                    self.session.sync.written.remove(&project_id);
                }
            }
        }
    }

    fn release_held(&mut self) {
        if let Some(list) = self.session.sync.held.take() {
            self.registry_list(list);
        }
    }

    fn registry_list(&mut self, list: ProjectList) {
        let ready =
            matches!(self.session.sync.saved_active, Read::Read(_)) && self.session.sync.prefs == Read::Read(());
        if !ready && !self.session.projects.store.is_loaded {
            self.session.sync.held = Some(list);
            return;
        }
        let saved = match &self.session.sync.saved_active {
            Read::Read(saved) => saved.clone(),
            Read::Unread => None,
        };
        self.projects_step(ProjectEvent::ApplyRegistryList(list, saved));
        if let Some(id) = self.session.sync.select_when_listed.take() {
            if self.session.projects.store.projects.iter().any(|p| p.id == id) {
                self.select_project(&id);
            } else {
                self.session.sync.select_when_listed = Some(id);
            }
        }
        self.group_imports_listed();
    }

    pub fn projects_step(&mut self, event: ProjectEvent) {
        let active = self.session.projects.store.active_project_id.clone();
        // What the step changed, not how the store differs from the record, makes an edit.
        let arrangement = crate::sidebar_sync::store_arrangement(&self.session.projects.store).1;
        let ids = |s: &Self| s.session.projects.store.projects.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let before = if self.session.sidebar.prefs_unread && self.session.projects.store.is_loaded { ids(self) } else { Vec::new() };
        let out = projects::step(&mut self.session.projects, event, &mut Uuid);
        // A move into a group, or a project that came or went, keeps the others' order.
        let mut kept = ids(self).into_iter().filter(|id| before.contains(id)).peekable();
        if kept.peek().is_some() && !before.iter().filter(|id| self.session.projects.store.projects.iter().any(|p| p.id == **id)).cloned().eq(kept) {
            self.session.sidebar.reordered_unread = true;
        }
        self.run(out.effects);
        if self.session.projects.store.active_project_id != active {
            // `useAcpAgents` runs again on a project switch.
            self.sync_selected_agent();
        }
        self.show_active_project();
        self.project_settings_check_target();
        self.sidebar_store_changed(Some(&arrangement));
    }

    /// Activate a project workspace. A bulk close's writes may still be on the wire when its
    /// project is left; forget that operation here so its completion cannot resolve a dialog
    /// opened in the project being entered.
    pub(crate) fn activate_workspace(
        &mut self,
        project_id: &str,
        hydrated: Option<persistence::Hydrated>,
    ) {
        if self.session.workspace.project() != Some(project_id) && !self.session.editor_host.closing.is_empty() {
            log::info!("[editor] project left during a save: the tabs that were to close stay open");
            self.session.editor_host.closing.clear();
        }
        if self.session.workspace.project() != Some(project_id) && self.session.editor_host.bulk.take().is_some() {
            log::warn!(
                "[editor] abandoned bulk close saves: the project switched while they were in flight"
            );
        }
        // The pages the restored browser tabs were saved at.
        if let Some(hydrated) = &hydrated {
            let saved = hydrated.browser_urls.iter().filter(|(_, page)| !page.is_empty());
            self.browser.restored.extend(saved.map(|(id, page)| (id.clone(), page.clone())));
            if !hydrated.browser_urls.is_empty() {
                log::info!("[browser] {} restored browser tabs carry a saved page", self.browser.restored.len());
            }
        }
        if hydrated.is_some() {
            self.session.sync.group_tabs_back.remove(project_id);
        }
        self.session.workspace.activate(project_id, hydrated);
        self.restore_group_tabs();
        self.troupe_connect_check_waiting_launch();
    }

    /// Bring the selected project's tree on screen: its parked tree at once, else after its
    /// record is read. The project being left is saved first.
    fn show_active_project(&mut self) {
        let Some(project_id) = self.active_project().map(|p| p.id.clone()) else {
            return;
        };
        if self.session.workspace.project() == Some(project_id.as_str())
            || self.session.sync.reading.as_deref() == Some(project_id.as_str())
        {
            return;
        }
        // The leaving project's drafts reach its record before it is saved and parked; the
        // debounce would let the buffers close first. Pending auto saves write now too.
        self.flush_auto_saves();
        self.flush_drafts();
        self.note_open_folders();
        self.flush_pages();
        self.flush_terminal_layout();
        if self.session.workspace.has_tree(&project_id) {
            self.activate_workspace(&project_id, None);
            return;
        }
        self.session.sync.reading = Some(project_id.clone());
        let key = self.device_key(&persistence::key(&project_id));
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": key }),
            Pending::ReadWorkspace(project_id),
        );
    }

    fn workspace_read(
        &mut self,
        project_id: &str,
        raw: Option<Value>,
        terminals: Option<Vec<persistence::TerminalInfo>>,
    ) {
        if self.session.sync.reading.as_deref() != Some(project_id) {
            return;
        }
        self.session.sync.reading = None;
        let root = self
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.path.clone());
        let mut effects = Vec::new();
        // No terminal is live in the Rune shell yet, so the layout keeps the saved terminal tabs.
        let hydrated = persistence::hydrate(
            raw,
            root.as_deref(),
            &[],
            terminals.as_deref(),
            self.session.workspace.ids(),
            &mut effects,
        );
        self.run(effects);
        if hydrated.unreadable {
            self.session.sync.unwritable.insert(project_id.to_owned());
        }
        self.flush_drafts();
        self.persist_workspace();
        self.activate_workspace(project_id, Some(hydrated));
        if self.active_project().map(|p| p.id.as_str()) != Some(project_id) {
            self.show_active_project();
        }
    }

    /// Write the visible project's record when it changed (`persistState`), and carry out what
    /// the workspace asked for.
    /// Carries out what the workspace asked for (the `+` menu's New chat, a terminal). True
    /// when it asked anything, so the frame redraws: a request changes what is on screen (the
    /// launcher overlay) after the press that made it.
    pub(crate) fn run_workspace_requests(&mut self) -> bool {
        let requests = std::mem::take(&mut self.session.workspace.requests);
        let asked = !requests.is_empty();
        for request in requests {
            // A tab for a pane opens only in the selected project's tree (`committedPaneProject`):
            // a request made before a project switch settled is dropped.
            let pane = match &request {
                ui::workspace::Request::NewChat { pane }
                | ui::workspace::Request::NewTerminal { pane }
                | ui::workspace::Request::NewBrowser { pane }
                | ui::workspace::Request::NewTerminalWith { pane, .. } => Some(pane.as_str()),
                _ => None,
            };
            if pane.is_some_and(|pane| !self.pane_committed(pane)) {
                log::info!(
                    "[workspace] new tab request dropped: the project switch has not settled"
                );
                continue;
            }
            match request {
                ui::workspace::Request::NewChat { pane } => {
                    self.open_new_chat(None, Some(pane), "new-tab-menu")
                }
                ui::workspace::Request::NewTerminal { pane } => self.new_terminal(Some(pane)),
                ui::workspace::Request::NewBrowser { pane } => {
                    self.open_browser_tab(Some(pane), None)
                }
                ui::workspace::Request::NewTerminalWith { pane, shell } => {
                    log::info!("[term] new tab menu opens a terminal with a detected shell");
                    self.open_terminal(Some(pane), Some(shell));
                }
                ui::workspace::Request::DetectShells => self.detect_shells(),
                ui::workspace::Request::SaveAndClose { path, .. } => self.save_and_close(path),
                ui::workspace::Request::RenameTerminal { terminal_id, name } => {
                    self.rename_terminal(&terminal_id, &name)
                }
                ui::workspace::Request::KillTerminal { terminal_id } => {
                    self.ask_kill_terminal(terminal_id)
                }
                ui::workspace::Request::ReloadChat { session_id } => self.reload_chat(&session_id),
                ui::workspace::Request::ForkChat { session_id } => self.fork_chat(&session_id, None),
                ui::workspace::Request::PopOutChat { session_id } => self.pop_out_chat(&session_id),
                ui::workspace::Request::StopBrowserAgent { session_id } => {
                    self.stop_browser_agent(session_id)
                }
                ui::workspace::Request::SaveAndCloseBulk { token, tabs } => {
                    self.save_and_close_bulk(token, tabs)
                }
                ui::workspace::Request::AskToClose { tab } => self.ask_to_close_tab(&tab),
            }
        }
        asked
    }

    /// When a page change waiting out its debounce is due, for the poll's wake.
    pub(crate) fn pages_wake(&self) -> Option<f64> {
        self.session.sync.pages_due.as_ref().map(|(_, at)| *at)
    }

    /// Writes a waiting page change now (the project is being left, as `persistState(leaving)`).
    fn flush_pages(&mut self) {
        if let Some((_, at)) = self.session.sync.pages_due.as_mut() {
            *at = 0.0;
        }
        self.persist_workspace();
    }

    /// Writes the workspace record now, also when only a browser page moved (the app is quitting).
    pub(crate) fn flush_workspace_record(&mut self) {
        self.persist_workspace();
        if let Some((_, at)) = &mut self.session.sync.pages_due {
            *at = f64::NEG_INFINITY;
            self.persist_workspace();
        }
    }

    pub(crate) fn persist_workspace(&mut self) {
        let logs = std::mem::take(&mut self.session.workspace.logs);
        self.run(logs);
        // A request a handler made after this frame's poll began.
        self.run_workspace_requests();
        for project_id in std::mem::take(&mut self.session.workspace.parked_changed) {
            if let Some(record) = self.session.workspace.parked_record(&project_id) {
                self.write_workspace_record(project_id, record);
            }
        }
        let pages = self.browser_pages();
        let tree_changed = self.session.workspace.revision != self.session.sync.persisted_revision;
        if !tree_changed && pages == self.session.sync.persisted_pages {
            self.session.sync.pages_due = None;
            return;
        }
        if !tree_changed {
            // Only a page moved. A redirect chain or an in-page navigation passes many pages:
            // the record is written once they settle for `PAGES_DEBOUNCE`, as React's
            // `schedulePersist` does on a browser session change.
            match &self.session.sync.pages_due {
                Some((seen, at)) if *seen == pages && self.now >= *at => {}
                Some((seen, _)) if *seen == pages => return,
                _ => {
                    self.session.sync.pages_due = Some((pages, self.now + PAGES_DEBOUNCE));
                    return;
                }
            }
        }
        self.session.sync.pages_due = None;
        self.session.sync.persisted_revision = self.session.workspace.revision;
        self.session.sync.persisted_pages = pages;
        if tree_changed {
            self.keep_group_tabs();
        }
        let (Some(project_id), Some(record)) = (
            self.session.workspace.project().map(str::to_owned),
            self.session.workspace.record(),
        ) else {
            return;
        };
        self.write_workspace_record(project_id, record);
    }

    /// The pages of the visible project's browser tabs, which `persistState` stores with them.
    fn browser_pages(&self) -> Vec<(String, String)> {
        let mut pages: Vec<(String, String)> = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                model::workspace::Tab::Browser { browser_tab_id, .. } => {
                    let page = self.browser.session.tabs.get(browser_tab_id)?;
                    Some((browser_tab_id.clone(), page.url.clone()))
                }
                _ => None,
            })
            .collect();
        pages.sort();
        pages
    }

    fn write_workspace_record(&mut self, project_id: String, mut record: persistence::Record) {
        // The layout belongs to the main window; a thread window would race its writes.
        if matches!(self.route, crate::Route::ThreadWindow(_)) {
            return;
        }
        if self.session.sync.unwritable.contains(&project_id) {
            return;
        }
        // The browser session's page of each browser tab (`serializePaneTree`).
        if let Some(layout) = record.pane_layout.as_mut() {
            // A tab whose session has not started yet keeps the page it was restored at.
            let session = &self.browser.session.tabs;
            let restored = &self.browser.restored;
            persistence::pane_tree::with_browser_urls(layout, &|id| {
                session.get(id).map(|tab| tab.url.clone()).or_else(|| restored.get(id).cloned())
            });
        }
        let value = persistence::js_numbers(serde_json::to_value(record).unwrap_or(Value::Null));
        if self.session.sync.written.get(&project_id) == Some(&value) {
            return;
        }
        self.session.sync.written.insert(project_id.clone(), value.clone());
        let key = self.device_key(&persistence::key(&project_id));
        self.call(
            WsRequestType::StoreWrite,
            json!({ "key": key, "value": persistence::stored(value) }),
            Pending::WriteWorkspace(project_id),
        );
    }

    /// The projects whose workspace record has a write in flight.
    #[cfg(test)]
    pub(crate) fn workspace_writes(&self) -> Vec<&str> {
        self.session.sync
            .pending
            .values()
            .filter_map(|pending| match pending {
                Pending::WriteWorkspace(project_id) => Some(project_id.as_str()),
                _ => None,
            })
            .collect()
    }

    /// A group change: apply it, then save the sidebar layout.
    pub fn group_step(&mut self, event: ProjectEvent) {
        self.projects_step(event);
        self.projects_step(ProjectEvent::PersistProjectPrefs);
    }

    pub fn layout_step(&mut self, event: LayoutEvent) {
        let effects = shell_layout::step(&mut self.layout, event);
        self.run(effects);
    }

    pub(crate) fn write(&mut self, key: &str, value: Value, pending: Pending) {
        let key = self.device_key(key);
        self.call(
            WsRequestType::StoreWrite,
            json!({ "key": key, "value": persistence::stored(value) }),
            pending,
        );
    }

    /// Whether this client has read (or written) a shared key, so it may write it.
    /// A write of the shared key is on the wire.
    pub(crate) fn shared_writing(&self, shared: Shared) -> bool {
        self.session.sync.writing.contains_key(&shared)
    }

    pub(crate) fn shared_read(&self, shared: Shared) -> bool {
        self.session.sync.revisions.contains_key(&shared)
    }

    /// The key has a write on the wire.
    pub(crate) fn shared_write_in_flight(&self, shared: Shared) -> bool {
        self.session.sync.writing.contains_key(&shared)
    }

    /// A test state past its boot reads: `shared` counts as read at `revision`, the way the
    /// answer of the boot read leaves it.
    #[cfg(test)]
    pub(crate) fn mark_shared_read(&mut self, shared: Shared, revision: u64) {
        self.session.sync.revisions.insert(shared, revision);
    }

    /// A remember is waiting, or a newer write is queued behind one on the wire.
    pub(crate) fn auth_methods_held(&self) -> bool {
        self.session.sync.auth_methods_pending || self.session.sync.queued.contains_key(&Shared::AcpAuthMethods)
    }

    /// The key now has a revision, so a remember that waited can be written.
    pub(crate) fn release_held_auth_methods(&mut self) -> bool {
        if !self.session.sync.auth_methods_pending
            || !self.session.sync.revisions.contains_key(&Shared::AcpAuthMethods)
        {
            return false;
        }
        self.session.sync.auth_methods_pending = false;
        true
    }

    /// Records that `shared` was read at `revision`, so a later write is allowed.
    #[cfg(test)]
    pub(crate) fn test_shared_read(&mut self, shared: Shared, revision: u64) {
        self.session.sync.revisions.insert(shared, revision);
    }

    /// Writes a shared key over the revision this client read; a key never read is not
    /// written, so defaults cannot overwrite what another device saved. The settings and
    /// shortcuts are held until the read lands instead (`write_unread_shared`).
    /// While the key has a write on the wire the value waits, and a newer one replaces it.
    pub(crate) fn write_shared(&mut self, shared: Shared, data: Value) {
        let Some(&base) = self.session.sync.revisions.get(&shared) else {
            if shared == Shared::AcpAuthMethods {
                log::info!("[app] holding auth methods until the key is read");
                self.session.sync.auth_methods_pending = true;
                self.session.sync.auth_methods_gave_up = false;
                self.read_auth_methods();
            } else {
                self.write_unread_shared(shared, data);
            }
            return;
        };
        if self.session.sync.writing.contains_key(&shared) {
            self.session.sync.queued.insert(shared, data);
            // Waiting for a read that failed: this change asks again.
            self.reread_lost_writes();
            return;
        }
        self.session.sync.writing.insert(shared, data.clone());
        if shared == Shared::AcpAgents {
            let from = self.session.sync.agreed.get(&shared).cloned();
            self.session.sync.agents_sent = from.map(|from| (from, data.clone()));
        }
        self.call(
            WsRequestType::StoreWrite,
            json!({ "key": shared.host_key(), "value": persistence::stored(data), "baseRevision": base }),
            Pending::WriteShared(shared),
        );
    }

    /// Sends a project registry command; a refusal raises a toast titled `what`.
    pub(crate) fn host_command(&mut self, kind: WsRequestType, payload: Value, what: &'static str) {
        self.call(kind, payload, Pending::Host(what));
    }

    /// `add_project` under the id the caller minted, then a switch to it once the registry
    /// lists it.
    pub(crate) fn register_project(&mut self, id: &str, name: &str, path: &str, color: &str) {
        let id = id.to_owned();
        self.call(
            WsRequestType::AddProject,
            json!({ "id": id, "name": name, "path": path, "color": color }),
            Pending::AddProject(id),
        );
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Log {
                    level,
                    source,
                    message,
                } => match level {
                    Level::Info => log::info!("[{source}] {message}"),
                    Level::Warn | Level::Error => log::warn!("[{source}] {message}"),
                },
                Effect::WriteShellLayout { record, .. } => {
                    let value = serde_json::to_value(record).unwrap_or(Value::Null);
                    let key = self.device_key(shell_layout::KEY);
                    self.write(shell_layout::KEY, value, Pending::Write(key));
                }
                Effect::SaveActiveProject { project_id } => {
                    let key = self.device_key(ACTIVE_PROJECT_KEY);
                    self.write(
                        ACTIVE_PROJECT_KEY,
                        Value::from(project_id),
                        Pending::Write(key),
                    );
                }
                Effect::WritePrefs { record, signature, drop_secrets } => {
                    self.prefs_save(record, signature, drop_secrets);
                }
                Effect::UpdateProjectOnHost { project_id, patch } => {
                    let moves = patch.path.is_some();
                    let mut payload = serde_json::to_value(patch).unwrap_or_else(|_| json!({}));
                    payload["projectId"] = Value::from(project_id.clone());
                    if moves {
                        // Moving the root of a busy project asks first (`requestBusyConfirmation('move')`).
                        self.project_command(crate::project_busy::ProjectCommand {
                            kind: model::working_copies::BusyKind::Move,
                            project_id,
                            request: WsRequestType::UpdateProject,
                            payload,
                            what: "Failed to update the project",
                        });
                    } else {
                        self.host_command(
                            WsRequestType::UpdateProject,
                            payload,
                            "Failed to update the project",
                        );
                    }
                }
                Effect::DeleteProject { project_id } => self.delete_project(&project_id),
                Effect::NavigateToChat {
                    session_id,
                    replace_if_on,
                } => self.chat_route_navigate(&session_id, replace_if_on.as_deref()),
                Effect::ClearChatRoute => self.chat_route_clear(),
                other => log::info!("[app] effect not wired in the shell yet: {other:?}"),
            }
        }
    }
}

use model::projects;

/// A `store_read` reply's value without the web client's envelope, or `None` when the key
/// is absent (revision 0).
/// The stored value of a shared write's reply when the host merged it with a newer one
/// (`merged`, sent by current hosts), else None.
fn merged_value(reply: Option<&Value>) -> Option<Value> {
    let reply = reply?;
    if reply.get("merged").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    reply
        .get("value")
        .cloned()
        .map(persistence::unwrap_stored)
        .filter(|v| !v.is_null())
}

pub(crate) fn stored_value(reply: Option<Value>) -> Option<Value> {
    let reply = reply?;
    if reply.get("revision").and_then(Value::as_u64).unwrap_or(0) == 0 {
        return None;
    }
    reply
        .get("value")
        .cloned()
        .map(persistence::unwrap_stored)
        .filter(|v| !v.is_null())
}

/// One chat-list row: the summary `Chat` owns, plus the durable agent namespace
/// the row carries beside it (`stableAgentNamespace`). The summary type predates
/// the namespace; keeping the newer field here avoids widening every persisted-row
/// consumer for one lookup.
#[derive(serde::Deserialize)]
struct ListedChat {
    #[serde(flatten)]
    chat: Chat,
    #[serde(default, rename = "stableAgentNamespace")]
    stable_agent_namespace: Option<String>,
}

fn parse_chat_list(value: Value) -> Result<(Vec<Chat>, Vec<(String, String)>), &'static str> {
    let rows = value.as_array().ok_or("expected chat list array")?;
    let mut chats = Vec::new();
    let mut namespaces = Vec::new();
    for row in rows {
        match serde_json::from_value::<ListedChat>(row.clone()) {
            Ok(listed) => {
                if let Some(namespace) = listed.stable_agent_namespace.filter(|ns| !ns.is_empty()) {
                    namespaces.push((listed.chat.session_id.clone(), namespace));
                }
                chats.push(listed.chat);
            }
            Err(_) => {
                let id = row
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                log::warn!("[app] skipping unreadable chat id={id}");
            }
        }
    }
    Ok((chats, namespaces))
}

#[cfg(test)]
#[path = "sync_chat_tests.rs"]
mod sync_chat_tests;

#[cfg(test)]
#[path = "sync_ledger_tests.rs"]
mod sync_ledger_tests;
