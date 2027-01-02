package dev.usetroupe.android.bench

import dev.usetroupe.android.core.data.domain.ACP_AGENTS_STORE_KEY
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.HostCapability
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
import dev.usetroupe.android.core.model.SessionPayloadTailRequest
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/**
 * The benchmark host behind the domain's [HostLink] seam: the real repositories, transcript fold,
 * ViewModel mapping and Compose screens run on top of it, only the socket is gone. It answers the
 * reads a chat open needs from [BenchFixture] and refuses everything else, as a view-only host
 * would. Asked for its agents it knows none, so Home shows no banner, which every slide would draw. A real
 * computer sends its whole registry, and with nothing installed Home shows a banner to set one up.
 * Watches deliver their full state once and stay open.
 */
internal class BenchHostLink : HostLink {
    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = flow {
        when (name) {
            WsWatchName.Projects -> emit(WatchUpdate.Projects(BenchFixture.projects))
            WsWatchName.ChatHistory -> emit(WatchUpdate.ChatHistoryState(BenchFixture.index))
            else -> Unit
        }
        awaitCancellation()
    }

    @Suppress("UNCHECKED_CAST")
    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> {
        val reply: Any? = when (method.type) {
            WsMethods.GetSessionPayloadTail.type -> (payload as SessionPayloadTailRequest).let {
                BenchFixture.tail(it.sessionId, it.limit)
            }
            WsMethods.GetSessionPayloadBefore.type -> (payload as SessionPayloadBeforeRequest).let {
                BenchFixture.before(it.sessionId, it.beforeSeq, it.limit)
            }
            WsMethods.ListPersistedSessions.type -> BenchFixture.index
            WsMethods.ListAgents.type -> emptyList<Any>()
            WsMethods.ListAcpCatalog.type -> AcpCatalog(HostCapability("linux", "x86_64", JsonObject(emptyMap())), agents = emptyList())
            WsMethods.StoreRead.type -> StoreReadReply(JsonNull, revision = 0).takeIf { (payload as StoreReadPayload).key == ACP_AGENTS_STORE_KEY }
            else -> null
        }
        return if (reply != null) WsResult.Ok(reply as R) else refused(method)
    }

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> =
        refused(method)

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> =
        WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn))

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream =
        BenchStream(BenchFixture.chat(sessionId))

    private fun refused(method: WsMethod<*, *>): WsResult<Nothing> =
        WsResult.Err(WsError(WsErrorCode("unsupported"), "The benchmark host does not answer ${method.type.value}."))
}

/** One chat's stream: the live turn (if the chat has one) on every subscribe, then silence. */
private class BenchStream(private val chat: BenchChat?) : SessionStream {
    override val updates: Flow<SessionUpdate> = flow {
        chat?.live?.forEach { (seq, event) -> emit(SessionUpdate.Event(seq, event)) }
        awaitCancellation()
    }

    override val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>> =
        MutableStateFlow<List<SessionEvent.PermissionRequested>>(emptyList())

    override val cursor: StateFlow<SessionCursor> =
        MutableStateFlow(SessionCursor(logEpoch = BenchFixture.EPOCH, lastSeq = chat?.live?.lastOrNull()?.first ?: chat?.lastSeq ?: 0L))

    override fun close() = Unit
}
