package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsLifecycleSignal
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsRequest
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withTimeoutOrNull

/** What a socket callback reports to the connection's confined reader. */
internal sealed interface LinkInput {
    data object Opened : LinkInput

    data class Text(val text: String) : LinkInput

    data class Closed(val code: Int, val reason: String) : LinkInput

    data class Failed(val reason: DisconnectReason) : LinkInput
}

/** The answer to one request on one socket. */
internal sealed interface ReplyOutcome {
    data class Reply(val reply: WsReply) : ReplyOutcome

    data object Timeout : ReplyOutcome

    data object Closed : ReplyOutcome
}

/** How one socket attempt ended. */
internal sealed interface AttemptEnd {
    /** Retry. [reconnectNow] skips the backoff (approval granted, route switched). */
    data class Dropped(
        val reason: DisconnectReason,
        val reconnectNow: Boolean = false,
    ) : AttemptEnd

    data class Refused(val reason: RefusalReason) : AttemptEnd
}

/**
 * One socket attempt. Every field is read and written on the connection's confined
 * dispatcher, except [inbox], which socket threads feed. [scope] is the attempt's scope:
 * everything launched in it dies with the socket.
 */
internal class Link(
    val id: Int,
    val scope: CoroutineScope,
    openedAtMs: Long,
) {
    val inbox = Channel<LinkInput>(Channel.UNLIMITED)
    val opened = CompletableDeferred<Unit>()
    val challenge = CompletableDeferred<AuthChallenge>()
    val end = CompletableDeferred<AttemptEnd>()
    lateinit var socket: FrameSocket

    /** Any inbound frame counts as liveness, replay frames included (#2920; protocol.md §1.5). */
    var lastHeardMs: Long = openedAtMs

    /** Set once `authenticate` answered approved. Lifecycle frames are ignored before it. */
    var authenticated: Boolean = false
    var authenticatedAtMs: Long = 0
    var closed: Boolean = false

    private val pending = HashMap<String, CompletableDeferred<ReplyOutcome>>()

    val listener: SocketListener = object : SocketListener {
        override fun onOpen() {
            inbox.trySend(LinkInput.Opened)
        }

        override fun onText(text: String) {
            inbox.trySend(LinkInput.Text(text))
        }

        override fun onClosed(code: Int, reason: String) {
            inbox.trySend(LinkInput.Closed(code, reason))
        }

        override fun onFailure(reason: DisconnectReason) {
            inbox.trySend(LinkInput.Failed(reason))
        }
    }

    /** Registers [request] and writes it; the reply completes the returned deferred. */
    fun send(request: WsRequest, backgrounded: Boolean): CompletableDeferred<ReplyOutcome> {
        val deferred = CompletableDeferred<ReplyOutcome>()
        if (closed) {
            deferred.complete(ReplyOutcome.Closed)
            return deferred
        }
        pending[request.id] = deferred
        if (!socket.send(WsCodec.encodeRequestText(request))) {
            pending.remove(request.id)
            deferred.complete(ReplyOutcome.Closed)
            return deferred
        }
        // Any frame drops the host's background ceiling back to 75 s, so a hidden client
        // re-sends `background` after each request (`ws-transport.ts:4744-4750`).
        if (backgrounded && authenticated) socket.send(WsCodec.lifecycleFrame(WsLifecycleSignal.Background))
        return deferred
    }

    /** [send], then wait up to [budgetMs] (`null` = no timer). */
    suspend fun call(request: WsRequest, budgetMs: Long?, backgrounded: Boolean): ReplyOutcome {
        val deferred = send(request, backgrounded)
        if (budgetMs == null) return deferred.await()
        return withTimeoutOrNull(budgetMs) { deferred.await() } ?: run {
            pending.remove(request.id)
            ReplyOutcome.Timeout
        }
    }

    fun forget(requestId: String) {
        pending.remove(requestId)
    }

    /** Routes a reply; one for an unknown id is ignored (protocol.md §1.3). */
    fun onReply(reply: WsReply) {
        pending.remove(reply.id)?.complete(ReplyOutcome.Reply(reply))
    }

    fun sendLifecycle(signal: WsLifecycleSignal) {
        if (authenticated && !closed) socket.send(WsCodec.lifecycleFrame(signal))
    }

    /** Closes the socket and fails every waiter with [ReplyOutcome.Closed]. Idempotent. */
    fun teardown(code: Int = 1000, reason: String = "") {
        if (closed) return
        closed = true
        val waiters = pending.values.toList()
        pending.clear()
        waiters.forEach { it.complete(ReplyOutcome.Closed) }
        inbox.close()
        if (this::socket.isInitialized) socket.close(code, reason)
    }
}
