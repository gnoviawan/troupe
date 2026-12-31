package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.data.domain.keepsChats
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionSubscription
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow

/**
 * The domain's [HostLink] for one host, over the app's single [HostSessionManager].
 *
 * - Reads, watches and subscriptions go to the host's stable [HostConnection] (a route change
 *   swaps its socket, not the object). A subscription keeps the cursor the transcript asked
 *   for: `TranscriptRepository` computes it from the tail page and persists its own.
 * - Mutations go through the manager: `send_prompt`, `respond_permission`, `create_session`
 *   and the rest are journaled on disk and re-sent with the same command id after a reconnect
 *   or a process restart (W1 `HostSessionManager.command`).
 */
class ManagerHostLink(
    private val manager: HostSessionManager,
    private val hostId: String,
) : HostLink {
    private fun connection(): HostConnection? = manager.connection(hostId)

    override val isOpen: Boolean get() = connection() != null

    override val keepsChats: Boolean get() = connection()?.keepsChats == true

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> =
        connection()?.watch(name, scope) ?: emptyFlow()

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> =
        connection()?.request(method, payload) ?: WsResult.Failed(RequestFailure.NotConnected)

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> =
        manager.command(hostId, method, payload, commandId)

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> =
        manager.sendPrompt(hostId, payload)

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream {
        val connection = checkNotNull(connection()) { "host $hostId is not started" }
        return SubscriptionStream(connection.subscribe(sessionId, cursor))
    }

    override suspend fun subscribeIfFree(sessionId: SessionId): SessionStream? =
        connection()?.subscribeIfFree(sessionId)?.let(::SubscriptionStream)

    override suspend fun waitingPermissions(sessionId: SessionId): List<SessionEvent.PermissionRequested>? =
        connection()?.waitingPermissions(sessionId)

    override val hostEvents: Flow<WsEvent> get() = connection()?.hostEvents ?: emptyFlow()
}

private class SubscriptionStream(private val subscription: SessionSubscription) : SessionStream {
    override val updates: Flow<SessionUpdate> get() = subscription.updates

    override val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>>
        get() = subscription.pendingPermissions

    override val cursor: StateFlow<SessionCursor> get() = subscription.cursor

    override fun close() = subscription.close()
}
