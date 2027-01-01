//! Typed `/ws` request payloads and reply payloads. Requests not listed here
//! carry a payload the contract leaves open. The host parses the request
//! payloads marked `deny_unknown_fields` with these types and refuses a
//! payload that carries any other field.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::frames::WsEvent;
use super::knows::PromptKnows;
use super::names::HistoryMode;
use crate::literal::present;
use crate::{False, True};

/// Open JSON object fields a type does not name.
pub type ExtraFields = BTreeMap<String, Value>;

/// `authenticate` request payload. `token` is absent only when the host has
/// no web auth token. Neither id is a credential.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcpAuthenticatePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub protocol_version: u32,
    /// Per install or browser profile.
    pub device_id: String,
    /// Per tab or window.
    pub client_instance_id: String,
    /// The host-local credential: the contents of `<state>/host-local.token`,
    /// which only a `troupe-server --desktop` host writes. Sent by the Rune
    /// desktop app; a host grants `host_local` only to a direct loopback
    /// connection that presents it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_local_token: Option<String>,
}

/// `authenticate` reply payload.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcpAuthenticateReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_mode: Option<HistoryMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_policy: Option<AcpRuntimePolicy>,
    /// The protocol version the host speaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<u32>,
    /// One freshly minted per-device credential for a legacy token client.
    /// Compat enrollments rotate this value on every reconnect because the
    /// host only stores its SHA-256 digest; a legacy-enrolled signed device
    /// receives one exactly once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

impl std::fmt::Debug for AcpAuthenticateReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcpAuthenticateReply")
            .field("history_mode", &self.history_mode)
            .field("runtime_policy", &self.runtime_policy)
            .field("protocol_version", &self.protocol_version)
            .field("credential", &self.credential.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// Turn and keepalive budgets the host hands out at `authenticate`, in ms.
/// `0` means no limit for the two turn budgets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcpRuntimePolicy {
    pub turn_timeout_ms: u64,
    pub prompt_inactivity_timeout_ms: u64,
    pub ping_interval_ms: u64,
    pub pong_timeout_ms: u64,
}

/// `delete_session` request payload. The reply is `true` when the record was
/// deleted and `false` when it was already absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeleteSessionPayload {
    pub session_id: String,
    /// Delete only a chat with no messages yet (the empty-chat discard after a
    /// first-send restart). A chat another client has sent to stays, and the
    /// reply is `{ "deleted": false, "kept": true }`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_if_empty: bool,
}

/// `record_agent_switch` request payload: the host appends one durable
/// `agent_switch` record built from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordAgentSwitchPayload {
    pub session_id: String,
    pub from_config_id: String,
    pub to_config_id: String,
    /// The session the conversation continues in.
    pub new_session_id: String,
    pub summary_text: String,
}

/// `mark_chat_read` request payload: a chat's shared last-read marker.
/// `logEpoch` is absent only from a peer that predates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChatReadMark {
    pub session_id: String,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_epoch: Option<String>,
}

/// `mark_chat_read` reply: the marker as it stands. Unlike the request it
/// accepts fields it does not name, so a client keeps reading the reply after
/// the host adds one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatReadMarkReply {
    pub session_id: String,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_epoch: Option<String>,
}

/// `subscribe` reply. The `pending*` lists hold the original request payloads
/// still waiting for an answer, in queue order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionSubscribeReply {
    pub session_id: String,
    pub replayed: u64,
    pub log_epoch: String,
    pub head_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permissions: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_elicitations: Option<Vec<Value>>,
    /// MCP install approvals still waiting. The hand-written type lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_mcp_installs: Option<Vec<Value>>,
    /// The host's own browser and Computer Use requests still waiting. A host
    /// that leaves this out doesn't list them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_consents: Option<Vec<Value>>,
    /// The session's Computer Use activity and Stop latch: `{ active, stopped, seq }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comu_state: Option<Value>,
}

/// Atomic stale-recovery payload: the next cursor is `(logEpoch, watermark)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshotEvent {
    pub session_id: String,
    pub watermark: u64,
    pub head_seq: u64,
    pub log_epoch: String,
    pub events: Vec<WsEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permissions: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_elicitations: Option<Vec<Value>>,
    /// MCP install approvals still waiting. The hand-written type lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_mcp_installs: Option<Vec<Value>>,
    /// The host's own browser and Computer Use requests still waiting. A host
    /// that leaves this out doesn't list them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_consents: Option<Vec<Value>>,
    /// The session's Computer Use activity and Stop latch: `{ active, stopped, seq }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comu_state: Option<Value>,
}

/// `get_session_cursor` reply. An unknown session has no epoch and no head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionCursorReply {
    pub session_id: String,
    pub watermark: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_seq: Option<u64>,
}

wire_enum! {
    /// Lifecycle state of a persisted session.
    pub enum PersistedSessionStatus {
        Active = "active",
        Closed = "closed",
        Error = "error",
    }
}

wire_enum! {
    /// Who named a chat; a local alias wins over every other source.
    pub enum TitleSource {
        BackgroundGenerated = "background_generated",
        AgentSupplied = "agent_supplied",
        DerivedFirstMessage = "derived_first_message",
        LocalAlias = "local_alias",
    }
}

wire_enum! {
    /// What a listed chat with no project is: a quick chat, or a crew member's
    /// home chat, which belongs to Crew and to no list of quick chats.
    pub enum ListedChatKind {
        Quick = "quick",
        Crew = "crew",
    }
}

/// One entry of `list_persisted_sessions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSessionSummary {
    pub storage_key: String,
    pub session_id: String,
    pub stable_agent_namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub cwd: String,
    pub title: Option<String>,
    /// Who named the chat. The hand-written type lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<TitleSource>,
    pub created_at: u64,
    pub last_activity_at: u64,
    pub status: PersistedSessionStatus,
    pub message_count: u64,
    pub tool_count: u64,
    pub last_seq: u64,
    /// True while a prompt turn is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovered: Option<bool>,
    pub resume_eligible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    /// The session log's epoch. The hand-written type lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_epoch: Option<String>,
    /// The session this one continues after an in-chat agent switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<String>,
    /// Host-minted folder id of a quick chat. The hand-written type lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick_chat_id: Option<String>,
    /// The chat whose agent started this one with `start_chat`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ListedChatKind>,
}

wire_enum! {
    /// Why the host sent a turn to a crew member's chat.
    pub enum PromptOriginKind {
        Routine = "routine",
        Idea = "idea",
        Group = "group",
        Handoff = "handoff",
    }
}

/// What a turn the host sent to a crew member's chat is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptOrigin {
    pub kind: PromptOriginKind,
    /// The id of the routine, the idea or the group; of a hand-off, that of
    /// its turn.
    pub id: String,
}

/// The payload of a `user_prompt` event: the user input the host recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserPromptEvent {
    pub agent_id: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub content: Vec<Value>,
    /// Only on a turn the host sent for a routine, an idea, a group or a
    /// hand-off; never on one a person sent from the chat. Records of older
    /// hosts have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PromptOrigin>,
    /// Only on what a person wrote in a messenger on their phone, by its id:
    /// "telegram". A client shows one that it does not know as any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// Only on a turn in a crew member's own chat that told the member of its
    /// work in its other chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knows: Option<PromptKnows>,
}

/// The payload of a `user_steer` event: user input the agent took into its
/// running turn. It belongs to the turn `turnId` and does not open a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserSteerEvent {
    pub agent_id: String,
    pub session_id: String,
    /// The running turn the input joined (`None` for a turnless prompt).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Client id of this steer, echoed so the sender can match its draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steer_id: Option<String>,
    pub content: Vec<Value>,
    /// The messenger a person wrote it in, `telegram`: what they typed there
    /// into a question of the running turn. Absent for what came from Troupe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// `cancel_prompt` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CancelPromptPayload {
    pub agent_id: String,
    pub session_id: String,
    /// The turn to stop. When it is over, nothing is stopped. Without it, the
    /// host stops whatever the agent does in the chat by then: only an older
    /// client, or one that cannot tell which turn runs, leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

/// `steer_prompt` request payload: `text` or `content`, like `send_prompt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SteerPromptPayload {
    pub agent_id: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steer_id: Option<String>,
}

/// What the agent did with a steer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SteerOutcome {
    /// The input joined the running turn.
    Injected,
    /// No turn was running: the client sends the input as a prompt instead.
    PromptRequired,
}

/// `steer_prompt` reply payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteerPromptReply {
    pub outcome: SteerOutcome,
    /// The agent's reason for `promptRequired` (e.g. `noRunningTurn`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `store_read` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StoreReadPayload {
    pub key: String,
}

/// `store_read` reply. Revision `0` means the key is absent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoreReadReply {
    pub value: Value,
    pub revision: u64,
    pub client_instance_id: Option<String>,
}

/// `store_write` request payload. `expected: null` (key must be absent)
/// differs from no `expected`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreWritePayload {
    pub key: String,
    pub value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub expected: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

/// `store_write` reply for a device key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StoreDeviceWriteReply {
    pub revision: u64,
}

/// `store_write` reply for a shared key: the stored, possibly merged value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StoreSharedWriteReply {
    pub value: Value,
    pub revision: u64,
    pub merged: bool,
}

/// `store_delete` request payload; shared keys follow the write preconditions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreDeletePayload {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub expected: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

/// `store_delete` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StoreDeleteReply {
    pub existed: bool,
}

/// `store_migrate_legacy_device` request payload.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreMigrateLegacyDevicePayload {
    pub legacy_token: String,
}

impl std::fmt::Debug for StoreMigrateLegacyDevicePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreMigrateLegacyDevicePayload")
            .field("legacy_token", &"[REDACTED]")
            .finish()
    }
}

/// `store_migrate_legacy_device` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoreMigrateLegacyDeviceReply {
    pub done: bool,
    pub already_done: bool,
    pub copied: u64,
    pub skipped: u64,
}

/// `add_project` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddProjectPayload {
    pub id: String,
    pub name: String,
    pub path: String,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_archived: Option<bool>,
}

/// `update_project` request payload. `cascade: true` stops the project's live
/// sessions and terminals instead of refusing `project_busy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateProjectPayload {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_archived: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cascade: Option<bool>,
}

/// `remove_project` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoveProjectPayload {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cascade: Option<bool>,
}

/// `err.details` of a `project_busy` refusal: the live sessions and terminals
/// bound to the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectBusyDetails {
    pub sessions: Vec<String>,
    pub terminals: Vec<String>,
}

/// `canvas_mount` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WsCanvasMountReply {
    Attached(WsCanvasAttached),
    Refused(WsCanvasRefused),
}

/// The connection now runs the mount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WsCanvasAttached {
    pub attached: True,
}

/// The host has no such mount for this renderer. `heldElsewhere`: another
/// window holds the project's lease.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WsCanvasRefused {
    pub attached: False,
    pub held_elsewhere: bool,
}

/// `canvas_reply` request payload: the result's JSON text, or a typed error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WsCanvasReplyPayload {
    Ok(WsCanvasResult),
    Err(WsCanvasFailure),
}

/// A result, or one slice of it when `partial` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WsCanvasResult {
    pub call_id: u64,
    pub mount_seq: u64,
    pub ok: True,
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<True>,
}

/// A failed canvas call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WsCanvasFailure {
    pub call_id: u64,
    pub mount_seq: u64,
    pub ok: False,
    pub error: WsCanvasError,
}

/// The error of a failed canvas call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WsCanvasError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthChallenge {
    pub version: u32,
    pub host_id: String,
    pub public_spki: String,
    pub nonce: String,
    pub expires_at: u64,
    pub carrier: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthenticatePayload {
    pub protocol_version: u32,
    pub version: u32,
    pub client_instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_spki: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_grant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthHost {
    pub id: String,
    pub display_name: String,
    pub public_spki: String,
    pub generation: u64,
}

wire_enum! {
    /// Access a trusted device holds on the host.
    pub enum DeviceAccess {
        ViewOnly = "view-only",
        FullControl = "full-control",
    }
}

wire_enum! {
    /// Approval state of a device in the host registry.
    pub enum DeviceApproval {
        Pending = "pending",
        Approved = "approved",
        Rejected = "rejected",
    }
}

/// How a device entered the host trust registry. `paired` is the default
/// and is omitted on the wire so older clients can read new projections.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord,
    Serialize, Deserialize, JsonSchema,
)]
pub enum DeviceOrigin {
    #[default]
    #[serde(rename = "paired")]
    Paired,
    #[serde(rename = "legacy-enrolled")]
    LegacyEnrolled,
    #[serde(rename = "connect")]
    Connect,
    #[serde(rename = "compat")]
    Compat,
}

impl DeviceOrigin {
    /// Every value, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Paired,
        Self::LegacyEnrolled,
        Self::Connect,
        Self::Compat,
    ];

    /// The wire string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Paired => "paired",
            Self::LegacyEnrolled => "legacy-enrolled",
            Self::Connect => "connect",
            Self::Compat => "compat",
        }
    }
}

fn device_origin_is_paired(origin: &DeviceOrigin) -> bool {
    matches!(origin, DeviceOrigin::Paired)
}

fn bool_is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthDevice {
    pub id: String,
    pub approval: DeviceApproval,
    pub access: DeviceAccess,
}

/// The write and host-local capabilities resolved for one authenticated socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthCapabilities {
    pub write: bool,
    pub host_local: bool,
}

/// A device's own registry state, the only data a pending device may read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthStatus {
    pub device_id: String,
    pub approval: DeviceApproval,
    pub access: DeviceAccess,
}

/// `pairing.create` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PairingCreatePayload {
    pub access: DeviceAccess,
}

/// `pairing.create` reply payload. `url` carries the one-time plaintext code
/// in its fragment and is never logged or replayed by the host.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PairingCreateReply {
    pub url: String,
    pub expires_at: u64,
}

impl std::fmt::Debug for PairingCreateReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingCreateReply")
            .field("url", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The public projection of one paired device: no public key and no credential hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicePublic {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub first_seen: u64,
    pub last_seen: u64,
    pub access: DeviceAccess,
    pub approval: DeviceApproval,
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "device_origin_is_paired")]
    pub origin: DeviceOrigin,
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub compat: bool,
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub requires_token_rotation: bool,
    /// Whether the device may answer permission requests now. The projection
    /// is the effective capability: owner-enabled, approved, non-revoked and
    /// full-control. A view-only device is always false here even when its
    /// stored owner preference is on for a later upgrade.
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub can_approve: bool,
    /// An approved view-only device that signed in through Troupe Connect and
    /// asks to make changes. The owner approves it with `devices.approve` and
    /// the six-digit code shown on the device, or declines it with
    /// `devices.reject`, which keeps the device view-only.
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub changes_requested: bool,
}

/// `device.paired` event payload. The six-digit approval code is for human
/// comparison only; it is not an authentication secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicePairedEvent {
    pub device: DevicePublic,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_code: Option<String>,
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub legacy: bool,
}

/// `devices.list` request payload: no fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesListPayload {}

/// `devices.list` reply payload: public device records only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct DevicesListReply(pub Vec<DevicePublic>);

/// `devices.revoke` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesRevokePayload {
    pub device_id: String,
}

/// `devices.revoke` reply payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesRevokeReply {
    pub device_id: String,
    pub revoked: True,
}

/// `devices.approve` request payload. `approval_code` is the six-digit
/// human-comparison code issued at pairing, not an authentication secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesApprovePayload {
    pub device_id: String,
    pub approval_code: String,
    pub access: DeviceAccess,
}

impl std::fmt::Debug for DevicesApprovePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevicesApprovePayload")
            .field("device_id", &self.device_id)
            .field("approval_code", &"<redacted>")
            .field("access", &self.access)
            .finish()
    }
}

/// `devices.set_access` request payload: change an approved device's access.
/// The reply is the updated [`DevicePublic`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesSetAccessPayload {
    pub device_id: String,
    pub access: DeviceAccess,
}

/// `device_set_can_approve` request payload: change whether an approved
/// device may answer permission requests. The reply is the updated
/// [`DevicePublic`]. The request is ledgered and therefore needs a
/// `command_id` on the outer frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceSetCanApprovePayload {
    pub device_id: String,
    pub can_approve: bool,
}

/// `devices.request_changes` request payload: no fields. An approved view-only
/// device that signed in through Troupe Connect asks the owner to let it make
/// changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesRequestChangesPayload {}

/// `devices.request_changes` reply payload. `approval_code` is the six-digit
/// human comparison code the device shows. Asking again while the request is
/// open returns the same code (for up to ten minutes); it is not an
/// authentication secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesRequestChangesReply {
    pub device_id: String,
    pub approval_code: String,
}

impl std::fmt::Debug for DevicesRequestChangesReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevicesRequestChangesReply")
            .field("device_id", &self.device_id)
            .field("approval_code", &"<redacted>")
            .finish()
    }
}

/// `devices.reject` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesRejectPayload {
    pub device_id: String,
}

/// `devices.reject` reply payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesRejectReply {
    pub device_id: String,
    pub rejected: True,
}

/// `devices.restore` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesRestorePayload {
    pub device_id: String,
}

/// `devices.forget` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesForgetPayload {
    pub device_id: String,
}

/// `devices.forget` reply payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesForgetReply {
    pub device_id: String,
    pub forgotten: True,
}

/// `device.approved` event payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceApprovedEvent {
    pub device_id: String,
    pub access: DeviceAccess,
}

/// `device.revoked` event payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevokedEvent {
    pub device_id: String,
}

/// `device.enrolled` event payload: a device signed in through Troupe Connect
/// and got a new registry row. Managers see a notice with a Revoke action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceEnrolledEvent {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub access: DeviceAccess,
    pub approval: DeviceApproval,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthenticateReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes: Option<Vec<Route>>,
    pub version: u32,
    pub host: AuthHost,
    pub device: AuthDevice,
    pub capabilities: DeviceAuthCapabilities,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_mode: Option<HistoryMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_policy: Option<AcpRuntimePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<u32>,
    /// The device credential, present only in the enrollment reply after a
    /// pairing-code redemption (including its same-key lost-reply recovery).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    /// The six-digit human comparison code when enrollment is pending approval,
    /// or, with `changes_requested`, when an approved view-only device waits for
    /// the owner to let it make changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_code: Option<String>,
    /// This device is approved view-only and its request to make changes is
    /// waiting for the owner. The reply that created or renewed the request
    /// carries its code in `approval_code`; a later sign-in without a code
    /// gets the open request's code from `devices.request_changes`.
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub changes_requested: bool,
    /// This device is approved view-only, signed in through Troupe Connect and
    /// has no open request: it may ask to make changes with
    /// `devices.request_changes` (clients offer "Make changes").
    #[serde(default, skip_serializing_if = "bool_is_false")]
    pub can_request_changes: bool,
}

impl std::fmt::Debug for DeviceAuthenticateReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceAuthenticateReply")
            .field("version", &self.version)
            .field("host", &self.host)
            .field("device", &self.device)
            .field("capabilities", &self.capabilities)
            .field("history_mode", &self.history_mode)
            .field("runtime_policy", &self.runtime_policy)
            .field("protocol_version", &self.protocol_version)
            .field("credential", &self.credential.as_ref().map(|_| "<redacted>"))
            .field("approval_code", &self.approval_code.as_ref().map(|_| "<redacted>"))
            .field("changes_requested", &self.changes_requested)
            .field("can_request_changes", &self.can_request_changes)
            .finish()
    }
}

wire_enum! {
    /// Address transport advertised by the host.
    pub enum RouteKind { Lan = "lan", Tailnet = "tailnet", Tunnel = "tunnel", Relay = "relay", Custom = "custom", }
}
wire_enum! {
    /// Origin of a host route.
    pub enum RouteSource { Advertised = "advertised", }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Route {
    pub url: String,
    pub kind: RouteKind,
    pub source: RouteSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RoutesChanged {
    pub routes: Vec<Route>,
}
