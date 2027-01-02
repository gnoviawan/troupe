package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.cache.CachedChat
import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.takeWhile

/**
 * An in-memory host: scripted replies per request type, watch flows the test drives, and one
 * session stream per subscribed chat. It records every call in [calls] so a test can assert the
 * exact frames the domain would have sent (the wire shapes themselves are `:core:model`'s tests).
 */
class FakeHostLink : HostLink {
    data class Call(val type: String, val payload: Any?, val commandId: String?)

    private val handlers = mutableMapOf<String, (Any?) -> WsResult<Any>>()
    private val watchFlows = mutableMapOf<String, MutableSharedFlow<WatchUpdate>>()
    private val streams = mutableMapOf<String, FakeSessionStream>()
    private val holds = mutableMapOf<String, CompletableDeferred<Unit>>()

    val calls = mutableListOf<Call>()
    val sentPrompts = mutableListOf<SendPromptPayload>()
    var subscribeCursor: SessionCursor? = null
    var subscribeCount: Int = 0

    /** False: the host could not open its chats. */
    override var keepsChats: Boolean = true

    /** A prompt reply; the default answers at once, a test can hold it to keep a turn running. */
    var promptReply: suspend (SendPromptPayload) -> WsResult<SendPromptReply> = {
        WsResult.Ok(SendPromptReply.Completed(dev.usetroupe.android.core.model.StopReason.EndTurn))
    }

    fun on(type: WsRequestType, handler: (Any?) -> WsResult<Any>) {
        handlers[type.value] = handler
    }

    /** Replies `WsResult.Ok(value)` to [type]. */
    fun <R : Any> respond(type: WsRequestType, value: R) {
        on(type) { WsResult.Ok(value) }
    }

    fun refuse(type: WsRequestType, code: String, message: String = "refused") {
        on(type) { WsResult.Err(WsError(WsErrorCode(code), message)) }
    }

    fun failWith(type: WsRequestType, failure: RequestFailure) {
        on(type) { WsResult.Failed(failure) }
    }

    fun watchFlow(name: WsWatchName, scope: String = ""): MutableSharedFlow<WatchUpdate> =
        watchFlows.getOrPut(name.value + "|" + scope) {
            MutableSharedFlow(extraBufferCapacity = 32, onBufferOverflow = BufferOverflow.DROP_OLDEST)
        }

    /** Holds every [type] request until the returned gate completes. */
    fun hold(type: WsRequestType): CompletableDeferred<Unit> = CompletableDeferred<Unit>().also { holds[type.value] = it }

    fun stream(chatId: String): FakeSessionStream = streams.getOrPut(chatId) { FakeSessionStream(SessionId(chatId)) }

    fun callsOf(type: WsRequestType): List<Call> = calls.filter { it.type == type.value }

    override val hostEvents = MutableSharedFlow<WsEvent>(extraBufferCapacity = 32)

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = watchFlow(name, scope).asSharedFlow()

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> {
        calls += Call(method.type.value, payload, null)
        holds[method.type.value]?.await()
        return dispatch(method, payload)
    }

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> {
        calls += Call(method.type.value, payload, commandId.value)
        holds[method.type.value]?.await()
        return dispatch(method, payload)
    }

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> {
        sentPrompts += payload
        calls += Call(WsRequestType.SendPrompt.value, payload, payload.turnId?.value)
        return promptReply(payload)
    }

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream {
        subscribeCount++
        subscribeCursor = cursor
        calls += Call(WsRequestType.Subscribe.value, sessionId, null)
        return stream(sessionId.value)
    }

    @Suppress("UNCHECKED_CAST")
    private fun <P, R> dispatch(method: WsMethod<P, R>, payload: P): WsResult<R> {
        val handler = handlers[method.type.value] ?: return WsResult.Failed(RequestFailure.NotConnected)
        return handler(payload) as WsResult<R>
    }
}

/** One chat's stream in a [FakeHostLink]; the test pushes events into it. */
class FakeSessionStream(val sessionId: SessionId) : SessionStream {
    private val updatesFlow = MutableSharedFlow<SessionUpdate?>(
        replay = 0,
        extraBufferCapacity = 128,
        onBufferOverflow = BufferOverflow.SUSPEND,
    )
    override val updates: Flow<SessionUpdate> = updatesFlow.takeWhile { it != null }.filterNotNull()

    /** The host's pending permissions for the chat, as the registry holds them; a test sets it. */
    val pending = MutableStateFlow<List<SessionEvent.PermissionRequested>>(emptyList())

    override val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>> = pending.asStateFlow()

    override val cursor: StateFlow<SessionCursor> = MutableStateFlow(SessionCursor()).asStateFlow()

    var closed: Boolean = false
        private set

    suspend fun push(update: SessionUpdate) {
        updatesFlow.emit(update)
    }

    /** Another subscription to the chat took this one's place. */
    suspend fun end() = updatesFlow.emit(null)

    suspend fun event(seq: Long, event: SessionEvent) = push(SessionUpdate.Event(seq, event))

    suspend fun event(frame: Pair<Long, SessionEvent>) = event(frame.first, frame.second)

    override fun close() {
        closed = true
    }
}

/** A cache the test owns: rendered events in a list, chat rows in a map. */
class FakeTranscriptCache : TranscriptCache {
    val events = mutableMapOf<String, MutableList<CachedEvent>>()
    val chats = mutableMapOf<String, CachedChat>()

    /** Writes so far; a test sets [appendGate] to hold each write until it completes. */
    var appendCalls: Int = 0
    var appendGate: CompletableDeferred<Unit>? = null

    override suspend fun recentEvents(sessionId: String, limit: Int): List<CachedEvent> =
        events[sessionId].orEmpty().takeLast(limit)

    override suspend fun appendEvents(sessionId: String, events: List<CachedEvent>, keep: Int) {
        appendCalls++
        appendGate?.await()
        val list = this.events.getOrPut(sessionId) { mutableListOf() }
        for (event in events) {
            val index = list.indexOfFirst { it.seq == event.seq }
            if (index >= 0) list[index] = event else list.add(event)
        }
        val sorted = list.sortedBy { it.seq }
        this.events[sessionId] = sorted.takeLast(keep).toMutableList()
    }

    override suspend fun findChat(sessionId: String): CachedChat? = chats[sessionId]

    override suspend fun saveChat(chat: CachedChat) {
        chats[chat.sessionId] = chat
    }

    fun cachedChat(sessionId: String, lastSeq: Long = 0, epoch: String? = null): CachedChat = CachedChat(
        hostId = "host-fixture",
        sessionId = sessionId,
        projectId = "fixture-proj-a",
        title = "cached title",
        agentId = "agent-fixture",
        updatedAt = 1,
        lastSeq = lastSeq,
        epoch = epoch,
        unread = 0,
        status = "active",
    )
}

/** A gate a test closes to keep `send_prompt` unanswered. */
class PromptGate {
    private val deferred = CompletableDeferred<WsResult<SendPromptReply>>()

    suspend fun await(): WsResult<SendPromptReply> = deferred.await()

    fun release(reply: WsResult<SendPromptReply> = WsResult.Ok(SendPromptReply.Receipt(
        dev.usetroupe.android.core.model.PromptReceipt.InProgress,
    ))) {
        deferred.complete(reply)
    }
}

/** The event type of a recorded session event, for a readable assertion. */
fun SessionEvent.typeName(): WsEventType = type
