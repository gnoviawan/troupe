package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.HistoryMode
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.ConnectionState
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
 * The slice of one host's `/ws` connection the domain layer needs
 * (`core/net/ws/HostConnection.kt`). The domain never builds a socket itself: every
 * repository here is a pure state machine over this interface, so its tests drive a fake
 * host with recorded frames instead of a live connection.
 *
 * The one shipped implementation is [HostConnectionLink]. A second implementation would be
 * a second host; nothing else changes.
 */
interface HostLink {
    /** The full state first, then deltas; fresh state after every reconnect (replace, never merge). */
    fun watch(name: WsWatchName, scope: String = ""): Flow<WatchUpdate>

    /** A typed read: no `command_id`, the per-type reply budget (protocol.md §1.6). */
    suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R>

    /** A journaled mutating request: resent with the same [commandId] after a reconnect (protocol.md §4.4). */
    suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R>

    /** `send_prompt` with `command_id == turnId`; the reply arrives when the turn ends (protocol.md §3.7). */
    suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply>

    /** Live-only or cursor resume of one chat's log (protocol.md §4.2). One collector per stream. */
    suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor? = null): SessionStream

    /** False once the connection is closed for good, as after the computer was removed. */
    val isOpen: Boolean get() = true

    /**
     * The host, connected now, keeps its chats, so a chat that is not in its list is gone. One that could not
     * open its store answers with an empty list (`live_only`).
     */
    val keepsChats: Boolean get() = true

    /** A live subscription to [sessionId] of its own, or null when the chat is subscribed already or the link is not [isOpen]. */
    suspend fun subscribeIfFree(sessionId: SessionId): SessionStream? = subscribe(sessionId)

    /**
     * The requests waiting in a chat that is subscribed already, or null when it is not. Waits until
     * the host said which.
     */
    suspend fun waitingPermissions(sessionId: SessionId): List<SessionEvent.PermissionRequested>? = null

    /** Events of the computer itself, outside any chat, as they come: one missed offline is gone. */
    val hostEvents: Flow<WsEvent> get() = emptyFlow()
}

/**
 * One chat's live event stream, as the domain consumes it. Mirrors
 * `core/net/ws/SessionSubscription` without its internal constructor, so tests can build one.
 *
 * [SessionUpdate.Reset] means replace the transcript, [SessionUpdate.Gone] means the host no
 * longer has the chat; both are handled by [TranscriptRepository].
 */
interface SessionStream {
    val updates: Flow<SessionUpdate>

    /** Cards still waiting, restored from every subscribe reply and kept current (protocol.md §3.8). */
    val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>>

    /** What to persist across process death (protocol.md §4.6). */
    val cursor: StateFlow<SessionCursor>

    fun close()
}

/** [HostLink] over the shipped `:core:net` connection. Create one per host, next to the connection. */
class HostConnectionLink(private val connection: HostConnection) : HostLink {
    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = connection.watch(name, scope)

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> =
        connection.request(method, payload)

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> =
        connection.command(method, payload, commandId)

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> =
        connection.sendPrompt(payload)

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream =
        SubscriptionStream(connection.subscribe(sessionId, cursor))

    override suspend fun subscribeIfFree(sessionId: SessionId): SessionStream? =
        connection.subscribeIfFree(sessionId)?.let(::SubscriptionStream)

    override suspend fun waitingPermissions(sessionId: SessionId): List<SessionEvent.PermissionRequested>? =
        connection.waitingPermissions(sessionId)

    override val hostEvents: Flow<WsEvent> get() = connection.hostEvents

    override val keepsChats: Boolean get() = connection.keepsChats
}

/** What [HostLink.keepsChats] is on this connection: false as well while it is not connected. */
val HostConnection.keepsChats: Boolean
    get() = (state.value as? ConnectionState.Connected)?.let { it.session.historyMode != HistoryMode.LiveOnly } == true

private class SubscriptionStream(private val subscription: SessionSubscription) : SessionStream {
    override val updates: Flow<SessionUpdate> get() = subscription.updates

    override val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>>
        get() = subscription.pendingPermissions

    override val cursor: StateFlow<SessionCursor> get() = subscription.cursor

    override fun close() = subscription.close()
}

/** The wire error, or null when the call did not reach the host. */
internal fun WsResult<*>.errOrNull(): WsError? = (this as? WsResult.Err)?.error

/** The transport failure, or null when the host answered. */
internal fun WsResult<*>.requestFailureOrNull(): RequestFailure? = (this as? WsResult.Failed)?.failure

/**
 * The value of an `Ok`, else null. `WsResult.Ok` carries its own type parameter, so this is the
 * one place with an unchecked cast; every call site stays typed.
 */
@Suppress("UNCHECKED_CAST")
internal fun <T> WsResult<T>.okOrNull(): T? = (this as? WsResult.Ok<T>)?.value

/** A one-line reason for a failed or refused call, for a banner. Never carries a secret. */
internal fun WsResult<*>.failureText(): String? {
    errOrNull()?.let { return it.message.ifBlank { it.code.value } }
    return when (requestFailureOrNull()) {
        null -> null
        RequestFailure.Timeout -> "The computer did not answer in time."
        RequestFailure.Closed -> "The connection dropped."
        RequestFailure.Malformed -> "The computer sent a reply this app could not read."
        RequestFailure.Expired -> "The computer never confirmed the request."
        RequestFailure.NotConnected -> "Not connected to the computer."
    }
}

/** What to log when a call failed: the host's code, else the transport failure's name. */
internal fun WsResult<*>.failureLabel(): String =
    errOrNull()?.code?.value ?: requestFailureOrNull()?.name ?: "ok"
