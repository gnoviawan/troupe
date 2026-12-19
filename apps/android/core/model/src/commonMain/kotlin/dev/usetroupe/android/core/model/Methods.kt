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
     * `respond_permission`, `create_session`, `spawn_agent`, `load_session`, `resume_session`);
     * on `send_prompt` it must equal the payload's `turnId`.
     */
    fun request(id: String, payload: P, commandId: CommandId? = null): WsRequest =
        WsRequest(id, type, TroupeJson.encodeToJsonElement(payloadSerializer, payload), commandId)

    fun decodePayload(request: WsRequest): P = TroupeJson.decodeFromJsonElement(payloadSerializer, request.payload)

    fun decodeReply(reply: WsReply.Ok): R = TroupeJson.decodeFromJsonElement(replySerializer, reply.payload ?: JsonNull)

    override fun toString(): String = "WsMethod($type)"
}

/** The requests a v1 chat client sends: sign-in, watches, chat index, transcript, prompts, permissions, composer. */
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

    val CancelPrompt = WsMethod(WsRequestType.CancelPrompt, AgentSessionPayload.serializer(), Empty.serializer())

    val StopSubagent = WsMethod(WsRequestType.StopSubagent, StopSubagentPayload.serializer(), StopSubagentReply.serializer())

    val RespondPermission = WsMethod(
        WsRequestType.RespondPermission,
        RespondPermissionPayload.serializer(),
        Empty.serializer(),
    )

    val StoreRead = WsMethod(WsRequestType.StoreRead, StoreReadPayload.serializer(), StoreReadReply.serializer())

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
}
