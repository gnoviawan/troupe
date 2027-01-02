package dev.usetroupe.android.core.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonNull

/** An empty JSON object: the payload of `ping` and the list requests, and the reply of most mutations (`{}`). */
@Serializable
data object Empty

/**
 * One typed request: its wire `type`, payload and reply shapes. Build the frame with
 * [request] and type the reply with [decodeReply].
 */
class WsMethod<P, R> internal constructor(
    val type: WsRequestType,
    val payloadSerializer: KSerializer<P>,
    val replySerializer: KSerializer<R>,
) {
    /**
     * The request frame. Pass [commandId] on ledgered mutating requests (`send_prompt`,
     * `respond_permission`, `answer_question`, `respond_elicitation`, `create_session`, `spawn_agent`, `load_session`, `resume_session`,
     * `close_session`);
     * on `send_prompt` it must equal the payload's `turnId`.
     */
    fun request(id: String, payload: P, commandId: CommandId? = null): WsRequest =
        WsRequest(id, type, TroupeJson.encodeToJsonElement(payloadSerializer, payload), commandId)

    fun decodePayload(request: WsRequest): P = TroupeJson.decodeFromJsonElement(payloadSerializer, request.payload)

    fun decodeReply(reply: WsReply.Ok): R = TroupeJson.decodeFromJsonElement(replySerializer, reply.payload ?: JsonNull)

    override fun toString(): String = "WsMethod($type)"
}

/**
 * The requests a v1 chat client sends: sign-in, watches, chat index, transcript, prompts,
 * permissions, composer, and the chat and project actions.
 */
object WsMethods {
    /** Legacy token sign-in; prefer [AuthenticateDevice]. */
    val Authenticate = WsMethod(
        WsRequestType.Authenticate,
        AcpAuthenticatePayload.serializer(),
        AcpAuthenticateReply.serializer(),
    )

    /** Signed v2 device sign-in. Same wire `type` as [Authenticate]. */
    val AuthenticateDevice = WsMethod(
        WsRequestType.Authenticate,
        DeviceAuthenticatePayload.serializer(),
        DeviceAuthenticateReply.serializer(),
    )

    /** A pending device polls its approval. */
    val GetAuthStatus = WsMethod(WsRequestType.GetAuthStatus, Empty.serializer(), DeviceAuthStatus.serializer())

    val Ping = WsMethod(WsRequestType.Ping, Empty.serializer(), Empty.serializer())

    val Watch = WsMethod(WsRequestType.Watch, WatchPayload.serializer(), WsWatchReply.serializer())

    val Unwatch = WsMethod(WsRequestType.Unwatch, WatchPayload.serializer(), UnwatchReply.serializer())

    val ListPersistedSessions = WsMethod(
        WsRequestType.ListPersistedSessions,
        Empty.serializer(),
        ListSerializer(PersistedSessionSummary.serializer()),
    )

    val MarkChatRead = WsMethod(WsRequestType.MarkChatRead, ChatReadMark.serializer(), ChatReadMark.serializer())

    val ListAgents = WsMethod(WsRequestType.ListAgents, Empty.serializer(), ListSerializer(WsAgentSummary.serializer()))

    val Subscribe = WsMethod(WsRequestType.Subscribe, SubscribePayload.serializer(), SessionSubscribeReply.serializer())

    /** Alias of [Subscribe], gated on server history mode. */
    val OpenPersistedSession = WsMethod(
        WsRequestType.OpenPersistedSession,
        SubscribePayload.serializer(),
        SessionSubscribeReply.serializer(),
    )

    val RecoverSessionSnapshot = WsMethod(
        WsRequestType.RecoverSessionSnapshot,
        SessionIdPayload.serializer(),
        SessionSnapshot.serializer(),
    )

    val GetSessionCursor = WsMethod(
        WsRequestType.GetSessionCursor,
        SessionIdPayload.serializer(),
        SessionCursorReply.serializer(),
    )

    /** The whole log; prefer [GetSessionPayloadTail] on mobile. */
    val GetSessionPayload = WsMethod(
        WsRequestType.GetSessionPayload,
        SessionIdPayload.serializer(),
        MaterializedSessionPayload.serializer(),
    )

    val GetSessionPayloadTail = WsMethod(
        WsRequestType.GetSessionPayloadTail,
        SessionPayloadTailRequest.serializer(),
        MaterializedSessionPayload.serializer(),
    )

    val GetSessionPayloadBefore = WsMethod(
        WsRequestType.GetSessionPayloadBefore,
        SessionPayloadBeforeRequest.serializer(),
        MaterializedSessionPayload.serializer(),
    )

    val SendPrompt = WsMethod(WsRequestType.SendPrompt, SendPromptPayload.serializer(), SendPromptReplySerializer)

    /** Ledgered with a payload replay (`src-tauri/src/web/command_ledger/class.rs`), so it carries a command id of its own. */
    val SteerPrompt = WsMethod(WsRequestType.SteerPrompt, SteerPromptPayload.serializer(), SteerPromptReply.serializer())

    val CancelPrompt = WsMethod(WsRequestType.CancelPrompt, AgentSessionPayload.serializer(), Empty.serializer())

    val StopSubagent = WsMethod(WsRequestType.StopSubagent, StopSubagentPayload.serializer(), StopSubagentReply.serializer())

    /** A workspace HTTP request (files, git, search) carried inside `/ws` (`ws/http_bridge.rs`). */
    val HttpInvoke = WsMethod(WsRequestType.HttpInvoke, HttpInvokeRequest.serializer(), HttpInvokeReply.serializer())

    val RespondPermission = WsMethod(
        WsRequestType.RespondPermission,
        RespondPermissionPayload.serializer(),
        Empty.serializer(),
    )

    val AnswerQuestion = WsMethod(
        WsRequestType.AnswerQuestion,
        AnswerQuestionPayload.serializer(),
        Empty.serializer(),
    )

    val RespondElicitation = WsMethod(
        WsRequestType.RespondElicitation,
        RespondElicitationPayload.serializer(),
        Empty.serializer(),
    )

    val StoreRead = WsMethod(WsRequestType.StoreRead, StoreReadPayload.serializer(), StoreReadReply.serializer())

    val StoreWrite = WsMethod(WsRequestType.StoreWrite, StoreWritePayload.serializer(), StoreWriteReply.serializer())

    val ListAcpCatalog = WsMethod(
        WsRequestType.ListAcpCatalog,
        ListAcpCatalogPayload.serializer(),
        AcpCatalog.serializer(),
    )

    val GetAcpAgentOverlay = WsMethod(
        WsRequestType.GetAcpAgentOverlay,
        Empty.serializer(),
        AgentOverlayPresentation.serializer(),
    )

    val SpawnAgent = WsMethod(WsRequestType.SpawnAgent, SpawnAgentPayload.serializer(), SpawnOutcome.serializer())

    val CreateSession = WsMethod(
        WsRequestType.CreateSession,
        CreateSessionPayload.serializer(),
        NewSessionOutcome.serializer(),
    )

    val LoadSession = WsMethod(
        WsRequestType.LoadSession,
        SessionReopenPayload.serializer(),
        SessionReopenOutcome.serializer(),
    )

    val ResumeSession = WsMethod(
        WsRequestType.ResumeSession,
        SessionReopenPayload.serializer(),
        SessionReopenOutcome.serializer(),
    )

    val SetModel = WsMethod(WsRequestType.SetModel, SetModelPayload.serializer(), Empty.serializer())

    val SetMode = WsMethod(WsRequestType.SetMode, SetModePayload.serializer(), Empty.serializer())

    val SetConfigOption = WsMethod(
        WsRequestType.SetConfigOption,
        SetConfigOptionPayload.serializer(),
        ListSerializer(SessionConfigOption.serializer()),
    )

    /** A chat's own title (`src-tauri/src/web/ws/sessions.rs` `handle_rename_session`). */
    val RenameSession = WsMethod(
        WsRequestType.RenameSession,
        RenameSessionPayload.serializer(),
        RenameSessionReply.serializer(),
    )

    /** Removes a chat from the host's history (`sessions.rs` `handle_delete_session`). */
    val DeleteSession = WsMethod(
        WsRequestType.DeleteSession,
        DeleteSessionPayload.serializer(),
        DeleteSessionReplySerializer,
    )

    /**
     * The durable agent-switch marker on the OLD session (`src-tauri/src/web/ws/sessions.rs`
     * `handle_record_agent_switch`). Reply `{}`. Ledgered as `command(Replay::Payload)`
     * (`src-tauri/src/web/command_ledger/class.rs`), so it carries a command id.
     */
    val RecordAgentSwitch = WsMethod(WsRequestType.RecordAgentSwitch, RecordAgentSwitchPayload.serializer(), Empty.serializer())

    /**
     * Ends an agent process (`src-tauri/src/web/ws/agents.rs` `handle_kill_agent`). Ledgered as
     * `idempotent` (`src-tauri/src/web/command_ledger/class.rs`): a repeat answers like the first.
     */
    val KillAgent = WsMethod(WsRequestType.KillAgent, KillAgentPayload.serializer(), Empty.serializer())

    /** Ends a chat's session on its live agent (`lifecycle.rs` `handle_close_session`). Ledgered. */
    val CloseSession = WsMethod(WsRequestType.CloseSession, AgentSessionPayload.serializer(), Empty.serializer())

    /** Drops a session made with `ephemeral`, which the host kept out of history (`lifecycle.rs`). Ledgered. */
    val DisposeEphemeralSession = WsMethod(WsRequestType.DisposeEphemeralSession, AgentSessionPayload.serializer(), Empty.serializer())

    /** The project new devices start in (`projects.rs` `handle_set_default_project`). */
    val SetDefaultProject = WsMethod(
        WsRequestType.SetDefaultProject,
        SetDefaultProjectPayload.serializer(),
        Empty.serializer(),
    )

    /** Renames a project for every device (`projects.rs` `handle_update_project`). */
    val UpdateProject = WsMethod(WsRequestType.UpdateProject, UpdateProjectPayload.serializer(), Empty.serializer())

    /**
     * A view-only Troupe Connect device asks the owner to let it make changes
     * (`src-tauri/src/web/ws/devices.rs` `handle_devices_request_changes`). The payload is
     * `{}` (`payloads.rs` `DevicesRequestChangesPayload`). Not ledgered (`command_ledger/class.rs`
     * `Replay::Never`), so it carries no command id.
     */
    val DevicesRequestChanges = WsMethod(
        WsRequestType.DevicesRequestChanges,
        Empty.serializer(),
        DevicesRequestChangesReply.serializer(),
    )

    /** Which connectors a chat was last opened with (`src-tauri/src/web/ws/chat_mcp.rs`). */
    val GetChatMcpServers = WsMethod(
        WsRequestType.GetChatMcpServers,
        SessionIdPayload.serializer(),
        ChatConnectorsReply.serializer(),
    )

    val SearchMcpCatalog = WsMethod(
        WsRequestType.SearchMcpCatalog,
        CatalogSearchPayload.serializer(),
        CatalogPage.serializer(),
    )

    val GetMcpCatalogStatus = WsMethod(WsRequestType.GetMcpCatalogStatus, Empty.serializer(), CatalogStatus.serializer())

    val SetMcpCatalogSync = WsMethod(
        WsRequestType.SetMcpCatalogSync,
        CatalogSyncPayload.serializer(),
        CatalogStatus.serializer(),
    )

    val GetMcpCatalogIcon = WsMethod(
        WsRequestType.GetMcpCatalogIcon,
        CatalogIconPayload.serializer(),
        CatalogIcon.serializer(),
    )

    val DescribeMcpInstall = WsMethod(
        WsRequestType.DescribeMcpInstall,
        InstallDescribePayload.serializer(),
        InstallDescribeReply.serializer(),
    )

    val PlanMcpInstall = WsMethod(
        WsRequestType.PlanMcpInstall,
        InstallPlanPayload.serializer(),
        InstallPlanReply.serializer(),
    )

    /**
     * Approves a plan, once: a repeat is `MCP_PLAN_CONSUMED`. Not ledgered (`Replay::Never`), and
     * its frames carry secrets, so it goes out as a plain request and never into the journal.
     */
    val CommitMcpInstall = WsMethod(
        WsRequestType.CommitMcpInstall,
        InstallCommitPayload.serializer(),
        InstallCommitReply.serializer(),
    )

    val CancelMcpInstall = WsMethod(WsRequestType.CancelMcpInstall, InstallCancelPayload.serializer(), Empty.serializer())

    /** Answers an agent's install request. Not ledgered and can carry secrets, as [CommitMcpInstall]. */
    val AnswerMcpInstall = WsMethod(WsRequestType.AnswerMcpInstall, AnswerInstallPayload.serializer(), Empty.serializer())
}
