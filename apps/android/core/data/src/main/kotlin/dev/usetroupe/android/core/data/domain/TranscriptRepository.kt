package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.cache.CachedChat
import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.cache.ChatCache
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionIdPayload
import dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
import dev.usetroupe.android.core.model.SessionPayloadTailRequest
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * The slice of the offline cache the transcript needs: the rendered events of a chat, so it
 * opens instantly, plus its row, so the resume cursor survives process death. A thin seam over
 * `cache/ChatCache` (Room), so the domain tests run on the JVM with a map instead of a database.
 */
interface TranscriptCache {
    suspend fun recentEvents(sessionId: String, limit: Int): List<CachedEvent>

    suspend fun appendEvents(sessionId: String, events: List<CachedEvent>, keep: Int)

    suspend fun findChat(sessionId: String): CachedChat?

    suspend fun saveChat(chat: CachedChat)
}

/** [TranscriptCache] over the shipped Room-backed [ChatCache]. */
class ChatCacheTranscriptCache(
    private val cache: ChatCache,
    private val hostId: String,
) : TranscriptCache {
    override suspend fun recentEvents(sessionId: String, limit: Int): List<CachedEvent> =
        cache.recentEvents(hostId, sessionId, limit)

    override suspend fun appendEvents(sessionId: String, events: List<CachedEvent>, keep: Int) =
        cache.appendEvents(hostId, sessionId, events, keep)

    override suspend fun findChat(sessionId: String): CachedChat? = cache.findChat(hostId, sessionId)

    override suspend fun saveChat(chat: CachedChat) = cache.saveChat(chat)
}

/** One chat's live traffic, republished for the composer picker and the prompt queue. */
data class ChatEvent(val chatId: SessionId, val seq: Long, val event: SessionEvent)

/** A turn ended: `prompt_complete`, the authority for "no longer running" (protocol.md §3.7). */
data class TurnEnded(val chatId: SessionId, val turnId: TurnId?)

/** The outcome of [TranscriptRepository.older]. */
sealed interface OlderResult {
    data class Loaded(val added: Int) : OlderResult

    /** The host reached the start of the durable log. */
    data object NoMore : OlderResult

    data class Failed(val code: String?, val message: String?) : OlderResult
}

/**
 * One chat's transcript: cached render first, then the host tail, then the live stream.
 *
 * - **Instant open.** The cached render is emitted before any host call, so a chat draws on the
 *   first frame after a tap (`fromCache = true` until the tail lands).
 * - **Tail then subscribe.** `get_session_payload_tail` gives the last page and `(lastSeq,
 *   logEpoch)`, which is the resume cursor; `subscribe` replays whatever the tail does not cover
 *   (protocol.md §3.6, §4.2). The socket itself owns retry, gaps and snapshot recovery.
 * - **Reset replaces, Gone closes.** A [SessionUpdate.Reset] rebuilds the transcript from the
 *   snapshot; a [SessionUpdate.Gone] marks the chat gone and stops the stream.
 * - **Cursor persistence.** The chat row's `(lastSeq, logEpoch)` is refreshed as turns end, so a
 *   cold start subscribes from where this device stopped (protocol.md §4.6).
 *
 * One instance serves every open chat; [open] is idempotent and [close] releases one.
 */
class TranscriptRepository(
    private val link: HostLink,
    private val hostId: String,
    private val scope: CoroutineScope,
    private val cache: TranscriptCache? = null,
    private val clock: () -> Long = System::currentTimeMillis,
    private val pageSize: Int = DEFAULT_PAGE_SIZE,
) {
    private class OpenChat(
        val state: MutableStateFlow<TranscriptModel>,
        var stream: SessionStream? = null,
        var job: Job? = null,
    ) {
        /** One stable read-only view per chat, so a caller can compare or re-collect it. */
        val view: StateFlow<TranscriptModel> = state.asStateFlow()

        var lastCachedSeq: Long = 0
        var cachedCount: Int = 0
    }

    private val open = LinkedHashMap<String, OpenChat>()

    private val _liveEvents = MutableSharedFlow<ChatEvent>(extraBufferCapacity = 512)
    val liveEvents: SharedFlow<ChatEvent> = _liveEvents.asSharedFlow()

    private val _turnEnds = MutableSharedFlow<TurnEnded>(extraBufferCapacity = 64)
    val turnEnds: SharedFlow<TurnEnded> = _turnEnds.asSharedFlow()

    /** The open model of [chatId], or null when it is not open. */
    fun observe(chatId: SessionId): StateFlow<TranscriptModel>? = open[chatId.value]?.view

    /** Every open chat, newest open first; for a UI that re-attaches after a recomposition. */
    fun openChats(): Set<String> = open.keys.toSet()

    /**
     * Opens [chatId]: cache, tail, then the live stream. Reopening an open chat returns its
     * existing model without a second subscribe (the socket allows one per session).
     */
    suspend fun open(chatId: SessionId, agentId: AgentId? = null): StateFlow<TranscriptModel> {
        open[chatId.value]?.let { return it.view }

        val cached = cache?.recentEvents(chatId.value, CACHE_WINDOW).orEmpty()
        val cachedChat = cache?.findChat(chatId.value)
        var model = TranscriptModel(
            chatId = chatId,
            agentId = agentId,
            title = cachedChat?.title?.takeUnless { it.isBlank() || it == TranscriptFold.UNTITLED },
            lastSeq = cachedChat?.lastSeq ?: 0,
            logEpoch = cachedChat?.epoch,
            fromCache = cached.isNotEmpty(),
        )
        model = TranscriptFold.applyAll(model, cached.mapNotNull(::decodeCached))
        val entry = OpenChat(MutableStateFlow(model))
        entry.lastCachedSeq = model.lastSeq
        entry.cachedCount = cached.size
        open[chatId.value] = entry

        refresh(chatId, agentId)
        subscribe(chatId, entry)
        return entry.view
    }

    /**
     * Refetches the tail page. A model already ahead of the page (live events arrived first, or a
     * refresh during a turn) keeps its items and only takes the metadata it lacks.
     */
    suspend fun refresh(chatId: SessionId, agentId: AgentId? = null): TranscriptModel {
        val entry = open[chatId.value] ?: return TranscriptModel(chatId, agentId = agentId)
        val current = entry.state.value
        val reply = link.request(
            WsMethods.GetSessionPayloadTail,
            SessionPayloadTailRequest(chatId, pageSize),
        )
        return when (reply) {
            is WsResult.Ok -> {
                val history = TranscriptFold.fromHistory(chatId, reply.value, agentId ?: current.agentId)
                val merged = if (current.lastSeq > history.lastSeq) {
                    current.copy(
                        title = history.title ?: current.title,
                        agentId = current.agentId ?: history.agentId,
                        logEpoch = current.logEpoch ?: history.logEpoch,
                        hasOlder = current.hasOlder && history.hasOlder,
                    )
                } else {
                    history.copy(agentId = agentId ?: history.agentId, fromCache = false)
                }
                entry.state.value = merged
                persistRow(chatId, merged)
                merged
            }
            is WsResult.Err -> {
                DataLog.warn("get_session_payload_tail ${chatId.value} refused: ${reply.error.code.value}")
                current
            }
            is WsResult.Failed -> {
                DataLog.warn("get_session_payload_tail ${chatId.value} failed: ${reply.failure.name}")
                current
            }
        }
    }

    /**
     * Loads the page above the oldest user message (`get_session_payload_before`, anchor
     * included). Returns [OlderResult.NoMore] once the host reports `exhausted`.
     */
    suspend fun older(chatId: SessionId, limit: Int = pageSize): OlderResult {
        val entry = open[chatId.value] ?: return OlderResult.Failed(null, "The chat is not open.")
        val current = entry.state.value
        if (!current.hasOlder) return OlderResult.NoMore
        val oldest = current.items.firstOrNull()?.seq ?: return OlderResult.NoMore
        val reply = link.request(
            WsMethods.GetSessionPayloadBefore,
            SessionPayloadBeforeRequest(chatId, beforeSeq = oldest, limit = limit),
        )
        return when (reply) {
            is WsResult.Ok -> {
                val page = TranscriptFold.fromHistory(chatId, reply.value, current.agentId)
                val known = current.items.mapTo(HashSet()) { it.key }
                val added = page.items.filter { it.key !in known }
                entry.state.value = current.copy(
                    items = added + current.items,
                    hasOlder = reply.value.exhausted != true,
                )
                OlderResult.Loaded(added.size)
            }
            is WsResult.Err -> OlderResult.Failed(reply.error.code.value, reply.error.message)
            is WsResult.Failed -> OlderResult.Failed(null, reply.failureText())
        }
    }

    /** Closes the stream of [chatId] and persists its cursor; the model stays readable. */
    fun close(chatId: SessionId) {
        val entry = open.remove(chatId.value) ?: return
        entry.job?.cancel()
        entry.stream?.close()
        scope.launch { persistRow(chatId, entry.state.value) }
    }

    private suspend fun subscribe(chatId: SessionId, entry: OpenChat) {
        val model = entry.state.value
        val cursor = if (model.lastSeq > 0 && model.logEpoch != null) {
            SessionCursor(logEpoch = model.logEpoch, lastSeq = model.lastSeq)
        } else {
            null
        }
        val stream = try {
            link.subscribe(chatId, cursor)
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            DataLog.warn("subscribe ${chatId.value} failed: ${failure.javaClass.simpleName}")
            return
        }
        entry.stream = stream
        entry.job = scope.launch {
            try {
                stream.updates.collect { update -> onUpdate(chatId, entry, update) }
            } catch (cancelled: kotlinx.coroutines.CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                DataLog.warn("session stream ${chatId.value} ended: ${failure.javaClass.simpleName}")
            }
        }
    }

    private suspend fun onUpdate(chatId: SessionId, entry: OpenChat, update: SessionUpdate) {
        when (update) {
            is SessionUpdate.Event -> applyEvent(chatId, entry, update.seq, update.event)
            is SessionUpdate.Reset -> {
                val events = update.snapshot.events.map { it.seq to it.decode() }
                entry.state.value = TranscriptFold.fromSnapshot(
                    entry.state.value,
                    update.snapshot.logEpoch,
                    update.snapshot.watermark,
                    events,
                )
                cache(chatId, update.snapshot.events)
                persistRow(chatId, entry.state.value)
            }
            SessionUpdate.Gone -> {
                entry.state.value = entry.state.value.copy(gone = true, runState = RunState.Idle, openTurn = null)
                entry.stream?.close()
                entry.job = null
            }
            is SessionUpdate.Stalled -> DataLog.warn("session stream ${chatId.value} stalled: ${update.code}")
        }
    }

    private suspend fun applyEvent(chatId: SessionId, entry: OpenChat, seq: Long, event: SessionEvent) {
        val next = TranscriptFold.apply(entry.state.value, seq, event)
        if (next === entry.state.value) return
        entry.state.value = next
        _liveEvents.emit(ChatEvent(chatId, seq, event))
        if (event is SessionEvent.PromptCompleted) {
            _turnEnds.emit(TurnEnded(chatId, event.turnId))
        }
        if (seq > 0) {
            cache(chatId, listOf(SessionEvents.envelope(chatId, seq, event)))
            val due = event is SessionEvent.PromptCompleted || seq - entry.lastCachedSeq >= PERSIST_EVERY
            if (due) persistRow(chatId, next)
        }
    }

    private suspend fun cache(chatId: SessionId, events: List<WsEvent>) {
        val store = cache ?: return
        if (events.isEmpty()) return
        val rendered = events.map { CachedEvent(it.seq, WsCodec.encodeServerFrame(it).toString()) }
        store.appendEvents(chatId.value, rendered, CACHE_WINDOW)
        val entry = open[chatId.value] ?: return
        entry.cachedCount = (entry.cachedCount + rendered.size).coerceAtMost(CACHE_WINDOW)
    }

    /** Persists `(lastSeq, logEpoch)` on the cached row, so a cold start resumes from here. */
    private suspend fun persistRow(chatId: SessionId, model: TranscriptModel) {
        val store = cache ?: return
        val row = store.findChat(chatId.value) ?: return
        if (row.lastSeq == model.lastSeq && row.epoch == model.logEpoch) return
        store.saveChat(row.copy(lastSeq = model.lastSeq, epoch = model.logEpoch, updatedAt = clock()))
        open[chatId.value]?.lastCachedSeq = model.lastSeq
    }

    private fun decodeCached(event: CachedEvent): Pair<Long, SessionEvent>? {
        val frame = try {
            WsCodec.decodeServerFrame(event.eventJson)
        } catch (malformed: Exception) {
            DataLog.warn("cached event ${event.seq} is not JSON")
            return null
        }
        val wire = frame as? WsEvent ?: return null
        return wire.seq to wire.decode()
    }

    companion object {
        /** How many rendered events a chat keeps for instant open (`ChatCache.TRANSCRIPT_WINDOW`). */
        const val CACHE_WINDOW: Int = 200

        /** One tail page; the host clamps `limit` to 1..500. */
        const val DEFAULT_PAGE_SIZE: Int = 50

        /** Persist the cursor at least every this many events, besides at every turn end. */
        const val PERSIST_EVERY: Long = 20
    }
}

/** A single-page read of a chat the socket does not need to subscribe to (a preview, a search hit). */
suspend fun HostLink.pageTail(chatId: SessionId, limit: Int = TranscriptRepository.DEFAULT_PAGE_SIZE): MaterializedSessionPayload? =
    when (val reply = request(WsMethods.GetSessionPayloadTail, SessionPayloadTailRequest(chatId, limit))) {
        is WsResult.Ok -> reply.value
        else -> null
    }

/** The chat's cursor, seeded without subscribing (`get_session_cursor`, protocol.md §4.3). */
suspend fun HostLink.sessionCursor(chatId: SessionId): SessionCursor? {
    val reply = request(WsMethods.GetSessionCursor, SessionIdPayload(chatId))
    if (reply !is WsResult.Ok) return null
    val value = reply.value
    return SessionCursor(logEpoch = value.logEpoch, lastSeq = value.watermark, headSeq = value.headSeq ?: 0)
}
