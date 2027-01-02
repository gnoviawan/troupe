package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlin.jvm.JvmInline

// Open wire enums. The host and ACP add values without a protocol bump (every ACP enum is
// `#[non_exhaustive]`), so each one is a string value class that keeps an unknown value
// verbatim instead of failing the frame. The companion lists the values known today.

/** A request `type` (`crates/troupe-protocol/src/ws/names.rs` `WsRequestType`). Only the v1 set is named. */
@JvmInline
@Serializable
value class WsRequestType(val value: String) {
    override fun toString(): String = value

    companion object {
        val Authenticate = WsRequestType("authenticate")
        val GetAuthStatus = WsRequestType("get_auth_status")
        val Ping = WsRequestType("ping")
        val Watch = WsRequestType("watch")
        val Unwatch = WsRequestType("unwatch")
        val ListPersistedSessions = WsRequestType("list_persisted_sessions")
        val MarkChatRead = WsRequestType("mark_chat_read")
        val ListAgents = WsRequestType("list_agents")
        val Subscribe = WsRequestType("subscribe")
        val OpenPersistedSession = WsRequestType("open_persisted_session")
        val RecoverSessionSnapshot = WsRequestType("recover_session_snapshot")
        val GetSessionCursor = WsRequestType("get_session_cursor")
        val GetSessionPayload = WsRequestType("get_session_payload")
        val GetSessionPayloadTail = WsRequestType("get_session_payload_tail")
        val GetSessionPayloadBefore = WsRequestType("get_session_payload_before")
        val SendPrompt = WsRequestType("send_prompt")
        val SteerPrompt = WsRequestType("steer_prompt")
        val CancelPrompt = WsRequestType("cancel_prompt")
        val StopSubagent = WsRequestType("stop_subagent")
        val RespondPermission = WsRequestType("respond_permission")
        val AnswerQuestion = WsRequestType("answer_question")
        val RespondElicitation = WsRequestType("respond_elicitation")
        val StoreRead = WsRequestType("store_read")
        val StoreWrite = WsRequestType("store_write")
        val ListAcpCatalog = WsRequestType("list_acp_catalog")
        val GetAcpAgentOverlay = WsRequestType("get_acp_agent_overlay")
        val SpawnAgent = WsRequestType("spawn_agent")
        val KillAgent = WsRequestType("kill_agent")
        val CreateSession = WsRequestType("create_session")
        val LoadSession = WsRequestType("load_session")
        val ResumeSession = WsRequestType("resume_session")
        val SetModel = WsRequestType("set_model")
        val SetMode = WsRequestType("set_mode")
        val SetConfigOption = WsRequestType("set_config_option")
        val RenameSession = WsRequestType("rename_session")
        val DeleteSession = WsRequestType("delete_session")
        val CloseSession = WsRequestType("close_session")
        val DisposeEphemeralSession = WsRequestType("dispose_ephemeral_session")
        val RecordAgentSwitch = WsRequestType("record_agent_switch")
        val SetDefaultProject = WsRequestType("set_default_project")
        val UpdateProject = WsRequestType("update_project")
        val DevicesRequestChanges = WsRequestType("devices.request_changes")
        val HttpInvoke = WsRequestType("http.invoke")
        val GetChatMcpServers = WsRequestType("get_chat_mcp_servers")
        val SearchMcpCatalog = WsRequestType("search_mcp_catalog")
        val GetMcpCatalogStatus = WsRequestType("get_mcp_catalog_status")
        val SetMcpCatalogSync = WsRequestType("set_mcp_catalog_sync")
        val GetMcpCatalogIcon = WsRequestType("get_mcp_catalog_icon")
        val DescribeMcpInstall = WsRequestType("describe_mcp_install")
        val PlanMcpInstall = WsRequestType("plan_mcp_install")
        val CommitMcpInstall = WsRequestType("commit_mcp_install")
        val CancelMcpInstall = WsRequestType("cancel_mcp_install")
        val AnswerMcpInstall = WsRequestType("answer_mcp_install")
    }
}

/** How the host delivers an event type to a slow client (`names.rs` `ReliabilityTier`). */
enum class ReliabilityTier { Lossy, Reliable, Idempotent }

/** An event `type` (`names.rs` `WsEventType`). Note the camelCase `authChallenge`. */
@JvmInline
@Serializable
value class WsEventType(val value: String) {
    override fun toString(): String = value

    /** Lossy streams are dropped for a slow client and followed by a `gap` frame (`names.rs` `tier`). */
    val tier: ReliabilityTier
        get() = when (this) {
            Companion.MessageChunk,
            Companion.ToolCallUpdate,
            Companion.CommandsUpdate,
            Companion.PlanUpdate,
            -> ReliabilityTier.Lossy
            Companion.PromptComplete -> ReliabilityTier.Idempotent
            else -> ReliabilityTier.Reliable
        }

    companion object {
        val AuthRequired = WsEventType("auth_required")
        val AuthChallenge = WsEventType("authChallenge")
        val SessionCreated = WsEventType("session_created")
        val UserPrompt = WsEventType("user_prompt")
        val UserSteer = WsEventType("user_steer")
        val MessageChunk = WsEventType("message_chunk")
        val ToolCall = WsEventType("tool_call")
        val ToolCallUpdate = WsEventType("tool_call_update")
        val PlanUpdate = WsEventType("plan_update")
        val PromptComplete = WsEventType("prompt_complete")
        val SessionInfoUpdate = WsEventType("session_info_update")
        val LocalTitleGenerated = WsEventType("local_title_generated")
        val AgentWorking = WsEventType("agent_working")
        val BackgroundCommands = WsEventType("background_commands")
        val AgentError = WsEventType("agent_error")
        val PermissionRequest = WsEventType("permission_request")
        val PermissionResolved = WsEventType("permission_resolved")
        val QuestionRequest = WsEventType("question_request")
        val QuestionCancelled = WsEventType("question_cancelled")
        val ElicitationRequest = WsEventType("elicitation_request")
        val ModelsUpdate = WsEventType("models_update")
        val ModeUpdate = WsEventType("mode_update")
        val ConfigOptionsUpdate = WsEventType("config_options_update")
        val CommandsUpdate = WsEventType("commands_update")
        val AgentSwitch = WsEventType("agent_switch")
        val UsageUpdate = WsEventType("usage_update")
        val McpInstallRequest = WsEventType("mcp_install_request")
        val McpInstallResolved = WsEventType("mcp_install_resolved")
        val McpRegistryChanged = WsEventType("mcp_registry_changed")
    }
}

/** A watch name (`names.rs` `WsWatchName`). */
@JvmInline
@Serializable
value class WsWatchName(val value: String) {
    override fun toString(): String = value

    companion object {
        val Projects = WsWatchName("projects")
        val ChatHistory = WsWatchName("chat_history")
        val ChatActivity = WsWatchName("chat_activity")

        /** What each chat asks and does ([ChatDetailsState]). An older host refuses it. */
        val ChatDetails = WsWatchName("chat_details")
        val Agents = WsWatchName("agents")
        val Store = WsWatchName("store")

        /** A project's terminals; scope = the project id (`watch.rs` `TerminalsWatchState`). */
        val Terminals = WsWatchName("terminals")
    }
}

/**
 * An `err.code`: a snake_case `WsErrorCode` (`names.rs`) or a SCREAMING_SNAKE domain code
 * (`AUTH_*`, `DEVICE_*`, `STORE_*`, `REMOTE_POLICY_OFF`, ...). Only codes a v1 client branches on are named.
 */
@JvmInline
@Serializable
value class WsErrorCode(val value: String) {
    override fun toString(): String = value

    companion object {
        val NotFound = WsErrorCode("not_found")
        val Unauthorized = WsErrorCode("unauthorized")
        val RateLimited = WsErrorCode("rate_limited")
        val AgentCrashed = WsErrorCode("agent_crashed")
        val Stale = WsErrorCode("stale")
        val Unsupported = WsErrorCode("unsupported")
        val AgentAuthRequired = WsErrorCode("agent_auth_required")
        val ProtocolVersionMismatch = WsErrorCode("protocol_version_mismatch")
        val OutcomeUnknown = WsErrorCode("outcome_unknown")
        val ProviderQuotaExceeded = WsErrorCode("provider_quota_exceeded")
        val ProviderSessionLimit = WsErrorCode("provider_session_limit")
        val ProviderRequestRejected = WsErrorCode("provider_request_rejected")
        val Forbidden = WsErrorCode("forbidden")
        val AlreadyResolved = WsErrorCode("already_resolved")
        val InvalidAgentConfig = WsErrorCode("invalid_agent_config")
        val InvalidCommandId = WsErrorCode("invalid_command_id")
        /** The answer to a request this computer does not know, so it is older than the app (`web/ws/dispatch.rs`). */
        val NotImplemented = WsErrorCode("not_implemented")
    }
}

/** Whether the host keeps session history (`names.rs` `HistoryMode`). */
@JvmInline
@Serializable
value class HistoryMode(val value: String) {
    override fun toString(): String = value

    companion object {
        val Server = HistoryMode("server")
        val LiveOnly = HistoryMode("live_only")
    }
}

/** Approval state of a device (`payloads.rs` `DeviceApproval`). */
@JvmInline
@Serializable
value class DeviceApproval(val value: String) {
    override fun toString(): String = value

    companion object {
        val Pending = DeviceApproval("pending")
        val Approved = DeviceApproval("approved")
        val Rejected = DeviceApproval("rejected")
    }
}

/** Access a trusted device holds (`payloads.rs` `DeviceAccess`). */
@JvmInline
@Serializable
value class DeviceAccess(val value: String) {
    override fun toString(): String = value

    companion object {
        val ViewOnly = DeviceAccess("view-only")
        val FullControl = DeviceAccess("full-control")
    }
}

/** Transport of an advertised host route (`payloads.rs` `RouteKind`). */
@JvmInline
@Serializable
value class RouteKind(val value: String) {
    override fun toString(): String = value

    companion object {
        val Lan = RouteKind("lan")
        val Tailnet = RouteKind("tailnet")
        val Tunnel = RouteKind("tunnel")
        val Relay = RouteKind("relay")
        val Custom = RouteKind("custom")
    }
}

/** Lifecycle state of a persisted chat (`payloads.rs` `PersistedSessionStatus`). */
@JvmInline
@Serializable
value class PersistedSessionStatus(val value: String) {
    override fun toString(): String = value

    companion object {
        val Active = PersistedSessionStatus("active")
        val Closed = PersistedSessionStatus("closed")
        val Error = PersistedSessionStatus("error")
    }
}

/** Who named a chat (`payloads.rs` `TitleSource`). */
@JvmInline
@Serializable
value class TitleSource(val value: String) {
    override fun toString(): String = value

    companion object {
        val BackgroundGenerated = TitleSource("background_generated")
        val AgentSupplied = TitleSource("agent_supplied")
        val DerivedFirstMessage = TitleSource("derived_first_message")
        val LocalAlias = TitleSource("local_alias")
    }
}

/** Which side a streamed chunk or a history row belongs to (`src-tauri/src/acp/events.rs` `ChunkRole`). */
@JvmInline
@Serializable
value class ChunkRole(val value: String) {
    override fun toString(): String = value

    companion object {
        val User = ChunkRole("user")
        val Agent = ChunkRole("agent")
        val Thought = ChunkRole("thought")
    }
}

/** ACP `ToolKind`. Absent on a tool call means [Other]. */
@JvmInline
@Serializable
value class ToolKind(val value: String) {
    override fun toString(): String = value

    companion object {
        val Read = ToolKind("read")
        val Edit = ToolKind("edit")
        val Delete = ToolKind("delete")
        val Move = ToolKind("move")
        val Search = ToolKind("search")
        val Execute = ToolKind("execute")
        val Think = ToolKind("think")
        val Fetch = ToolKind("fetch")
        val SwitchMode = ToolKind("switch_mode")
        val Other = ToolKind("other")
    }
}

/** ACP `ToolCallStatus`. Absent on a tool call means [Pending]. */
@JvmInline
@Serializable
value class ToolCallStatus(val value: String) {
    override fun toString(): String = value

    companion object {
        val Pending = ToolCallStatus("pending")
        val InProgress = ToolCallStatus("in_progress")
        val Completed = ToolCallStatus("completed")
        val Failed = ToolCallStatus("failed")
    }
}

/**
 * A turn's stop reason: an ACP `StopReason` or a host terminator
 * (`src-tauri/src/acp/events.rs` `PromptStopReason`, untagged).
 */
@JvmInline
@Serializable
value class StopReason(val value: String) {
    override fun toString(): String = value

    /** The host ended the turn without an ACP stop reason. */
    val isHostTerminator: Boolean
        get() = this == Companion.Error || this == Companion.Timeout || this == Companion.Crashed

    companion object {
        val EndTurn = StopReason("end_turn")
        val MaxTokens = StopReason("max_tokens")
        val MaxTurnRequests = StopReason("max_turn_requests")
        val Refusal = StopReason("refusal")
        val Cancelled = StopReason("cancelled")
        val Error = StopReason("error")
        val Timeout = StopReason("timeout")
        val Crashed = StopReason("crashed")
    }
}

/** ACP `PermissionOptionKind`. */
@JvmInline
@Serializable
value class PermissionOptionKind(val value: String) {
    override fun toString(): String = value

    companion object {
        val AllowOnce = PermissionOptionKind("allow_once")
        val AllowAlways = PermissionOptionKind("allow_always")
        val RejectOnce = PermissionOptionKind("reject_once")
        val RejectAlways = PermissionOptionKind("reject_always")
    }
}

/** ACP `PlanEntryPriority`. */
@JvmInline
@Serializable
value class PlanEntryPriority(val value: String) {
    override fun toString(): String = value

    companion object {
        val High = PlanEntryPriority("high")
        val Medium = PlanEntryPriority("medium")
        val Low = PlanEntryPriority("low")
    }
}

/** ACP `PlanEntryStatus`. */
@JvmInline
@Serializable
value class PlanEntryStatus(val value: String) {
    override fun toString(): String = value

    companion object {
        val Pending = PlanEntryStatus("pending")
        val InProgress = PlanEntryStatus("in_progress")
        val Completed = PlanEntryStatus("completed")
    }
}

/** ACP `SessionConfigOptionCategory`; any other string is allowed. */
@JvmInline
@Serializable
value class ConfigOptionCategory(val value: String) {
    override fun toString(): String = value

    companion object {
        val Mode = ConfigOptionCategory("mode")
        val Model = ConfigOptionCategory("model")
        val ModelConfig = ConfigOptionCategory("model_config")
        val ThoughtLevel = ConfigOptionCategory("thought_level")
    }
}

/** The host fact an `agents` watch delta reports (`crates/troupe-protocol/src/ws/watch.rs` `AgentsWatchEvent`). */
@JvmInline
@Serializable
value class AgentsWatchEvent(val value: String) {
    override fun toString(): String = value

    companion object {
        val AgentSpawned = AgentsWatchEvent("agent_spawned")
        val AgentCrashed = AgentsWatchEvent("agent_crashed")
        val AgentError = AgentsWatchEvent("agent_error")
        val AgentDisconnected = AgentsWatchEvent("agent_disconnected")
    }
}

/** A `send_prompt` receipt for a resend of a known turn (`src-tauri/src/web/prompt_turn.rs`). */
@JvmInline
@Serializable
value class PromptReceipt(val value: String) {
    override fun toString(): String = value

    companion object {
        val InProgress = PromptReceipt("in_progress")
        val Accepted = PromptReceipt("accepted")
    }
}

/** Where a catalog entry came from (`src-tauri/src/acp/catalog.rs` `CatalogSource`). */
@JvmInline
@Serializable
value class CatalogSource(val value: String) {
    override fun toString(): String = value

    companion object {
        val Bundled = CatalogSource("bundled")
        val Registry = CatalogSource("registry")
        val Troupe = CatalogSource("troupe")
    }
}

/** A catalog agent's computed status on this host (`catalog.rs` `SupportedAcpAgentStatus`). */
@JvmInline
@Serializable
value class CatalogAgentStatus(val value: String) {
    override fun toString(): String = value

    companion object {
        val Ready = CatalogAgentStatus("ready")
        val InstallRequired = CatalogAgentStatus("install-required")
    }
}

/** Where the agent display overlay came from (`src-tauri/src/acp/troupe_overlay.rs` `OverlaySource`). */
@JvmInline
@Serializable
value class OverlaySource(val value: String) {
    override fun toString(): String = value

    companion object {
        val Bundled = OverlaySource("bundled")
        val Cache = OverlaySource("cache")
        val Network = OverlaySource("network")
    }
}

/** Whether a background command still runs (`crates/troupe-protocol/src/ws/agents.rs` `BackgroundCommandState`). */
@JvmInline
@Serializable
value class BackgroundCommandState(val value: String) {
    override fun toString(): String = value

    companion object {
        val Running = BackgroundCommandState("running")
        val Ended = BackgroundCommandState("ended")
    }
}

/** How an `elicitation_request` asks (`src-tauri/src/acp/events.rs` `ElicitationRequestEvent.mode`). */
@JvmInline
@Serializable
value class ElicitationMode(val value: String) {
    override fun toString(): String = value

    companion object {
        /** Fill in [SessionEvent.ElicitationRequested.fields]. */
        val Form = ElicitationMode("form")

        /** Open [SessionEvent.ElicitationRequested.url], which the host checked is safe to open remotely. */
        val Url = ElicitationMode("url")
    }
}

/** The input one elicitation form field takes (`src-tauri/src/acp/events.rs` `ElicitationField.kind`). */
@JvmInline
@Serializable
value class ElicitationFieldKind(val value: String) {
    override fun toString(): String = value

    companion object {
        val Text = ElicitationFieldKind("string")
        val Number = ElicitationFieldKind("number")
        val Integer = ElicitationFieldKind("integer")
        val Bool = ElicitationFieldKind("boolean")
        val Choice = ElicitationFieldKind("enum")

        /** A multi-select whose answer goes back as a string array. */
        val MultiChoice = ElicitationFieldKind("multi-enum")
    }
}
