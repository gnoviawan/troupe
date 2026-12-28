package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.cache.CachedChat
import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.cache.ChatCache
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionIdPayload
import dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionPayloadTailRequest
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.installRequests
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
 * One chat's transcript: the host tail, then the live stream.
 *
 * - **Instant reopen.** The last [RECENT_CHATS] closed chats keep their model. Opening one again
 *   returns it before any host call; then the host sends only what the chat missed, or a new tail
 *   page when that is more than [RESUME_LIMIT] events.
 * - **Cached render.** Without a tail (offline) a chat shows its cached events (`fromCache = true`).
 * - **Tail then subscribe.** `get_session_payload_tail` gives the last page and `(lastSeq,
 *   logEpoch)`, which is the resume cursor; `subscribe` replays whatever the tail does not cover
 *   (protocol.md §3.6, §4.2). The socket itself owns retry, gaps and snapshot recovery.
 * - **Reset replaces, Gone closes.** A [SessionUpdate.Reset] rebuilds the transcript from the
 *   snapshot; a [SessionUpdate.Gone] marks the chat gone and stops the stream.
 * - **Cursor persistence.** The chat row's `(lastSeq, logEpoch)` is refreshed as turns end, so a
 *   cold start subscribes from where this device stopped (protocol.md §4.6).
 *
 * One instance serves every open chat; [open] is idempotent and [close] releases one.
 *
 * The state is confined to [scope]'s thread. The heavy pure steps (decoding and folding the cached
 * render, folding a history page, encoding frames for the cache) run on [compute], and a live
 * event never waits for the cache: frames are written behind the stream in batches.
 */
class TranscriptRepository(
    private val link: HostLink,
    private val hostId: String,
    private val scope: CoroutineScope,
    private val cache: TranscriptCache? = null,
    private val clock: () -> Long = ::epochMillis,
    private val pageSize: Int = DEFAULT_PAGE_SIZE,
    private val compute: CoroutineContext = Dispatchers.Default,
    /** Every history page the host returns, for the controls it carries ([HostDomain] seeds the picker). */
    private val onHistoryPage: (SessionId, AgentId?, MaterializedSessionPayload) -> Unit = { _, _, _ -> },
    /** The events of every [SessionUpdate.Reset]: they are no [liveEvents]. */
    private val onReset: (SessionId, List<Pair<Long, SessionEvent>>) -> Unit = { _, _ -> },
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

        /** Live frames applied but not yet cached, oldest first. */
        val unsaved = ArrayList<WsEvent>()

        /** The model whose cursor is persisted once the frames before it are cached. */
        var cursorDue: TranscriptModel? = null

        /** The one job writing [unsaved]. */
        var flushing: Job? = null

        /** The cached events [state] was drawn from, null once it came from the host. */
        var stored: List<Pair<Long, SessionEvent>>? = emptyList()

        /** Worth keeping once the chat closes. */
        val loaded: Boolean get() = stored == null
    }

    private val opened = LinkedHashMap<String, OpenChat>()

    /** The models of the chats closed last, oldest first. */
    private val recent = LinkedHashMap<String, TranscriptModel>()

    /** The chats the host's activity watch shows busy; null until it answers. */
    private var busyChats: Set<String>? = null

    private val _liveEvents = MutableSharedFlow<ChatEvent>(extraBufferCapacity = 512)
    val liveEvents: SharedFlow<ChatEvent> = _liveEvents.asSharedFlow()

    private val _turnEnds = MutableSharedFlow<TurnEnded>(extraBufferCapacity = 64)
    val turnEnds: SharedFlow<TurnEnded> = _turnEnds.asSharedFlow()

    /** The open model of [chatId], or null when it is not open. */
    fun observe(chatId: SessionId): StateFlow<TranscriptModel>? = opened[chatId.value]?.view

    /** What this phone last saw of [chatId], open or closed lately. */
    fun lastSeen(chatId: SessionId): TranscriptModel? = opened[chatId.value]?.view?.value ?: recent[chatId.value]

    /** The host's activity watch ([ChatsRepository.busyChats]) moved: open chats take their part of it. */
    fun onHostActivity(busy: Set<String>?) {
        busyChats = busy
        for (entry in opened.values) entry.state.value = entry.state.value.withHostActivity()
    }

    private fun TranscriptModel.withHostActivity(): TranscriptModel =
        TranscriptFold.hostActivity(this, idle = busyChats?.contains(chatId.value) == false)

    /** A chat this phone still holds, open or closed lately, shows [key]. */
    fun shows(chatId: SessionId, key: String): Boolean =
        (opened[chatId.value]?.state?.value ?: recent[chatId.value])?.items.orEmpty().any { it.key == key }

    /** Every open chat, newest open first; for a UI that re-attaches after a recomposition. */
    fun openChats(): Set<String> = opened.keys.toSet()

    /**
     * Opens [chatId]: cache, tail, then the live stream. Reopening an open chat returns its
     * existing model without a second subscribe (the socket allows one per session), and one of the
     * [recent] chats returns without suspending. With [hostAway] a chat this phone cached does not wait
     * for the host either: it shows, and catches up when the host is back.
     */
    suspend fun open(chatId: SessionId, agentId: AgentId? = null, hostAway: Boolean = false): StateFlow<TranscriptModel> {
        opened[chatId.value]?.let { return it.view }
        recent.remove(chatId.value)?.let { return reopen(chatId, it, agentId) }

        val cached = cache?.recentEvents(chatId.value, CACHE_WINDOW).orEmpty()
        val cachedChat = cache?.findChat(chatId.value)
        val empty = TranscriptModel(
            chatId = chatId,
            agentId = agentId,
            title = cachedChat?.title?.takeUnless { it.isBlank() || it == TranscriptFold.UNTITLED },
            lastSeq = cachedChat?.lastSeq ?: 0,
            logEpoch = cachedChat?.epoch,
            fromCache = cached.isNotEmpty(),
        )
        // Up to CACHE_WINDOW JSON frames: decoding and folding them is the heaviest step of an open.
        val stored = if (cached.isEmpty()) emptyList() else withContext(compute) { cached.mapNotNull(::decodeCached) }
        val model = if (stored.isEmpty()) empty else withContext(compute) { TranscriptFold.applyAll(empty, stored) }
        // Another open of this chat may have finished while this one read the cache.
        opened[chatId.value]?.let { return it.view }
        val entry = OpenChat(MutableStateFlow(model.withHostActivity()))
        entry.lastCachedSeq = model.lastSeq
        entry.cachedCount = cached.size
        entry.stored = stored
        opened[chatId.value] = entry

        if (hostAway && cached.isNotEmpty()) {
            entry.job = scope.launch {
                refresh(chatId, agentId)
                subscribe(chatId, entry)
            }
            return entry.view
        }
        refresh(chatId, agentId)
        subscribe(chatId, entry)
        return entry.view
    }

    /** Shows [model] as the chat was left and catches up with the host behind it. */
    private fun reopen(chatId: SessionId, model: TranscriptModel, agentId: AgentId?): StateFlow<TranscriptModel> {
        val entry = OpenChat(MutableStateFlow(model.copy(agentId = agentId ?: model.agentId, catchingUp = true).withHostActivity()))
        entry.stored = null
        entry.lastCachedSeq = model.lastSeq
        opened[chatId.value] = entry
        entry.job = scope.launch {
            if (missed(chatId, model) > RESUME_LIMIT) refresh(chatId, agentId)
            subscribe(chatId, entry)
        }
        return entry.view
    }

    /** How many events the host logged since [model]; a new log counts as all of them, no answer as none. */
    private suspend fun missed(chatId: SessionId, model: TranscriptModel): Long {
        val host = link.sessionCursor(chatId) ?: return 0
        return if (host.logEpoch != model.logEpoch) Long.MAX_VALUE else maxOf(host.lastSeq, host.headSeq) - model.lastSeq
    }

    /**
     * Refetches the tail page. A model already ahead of the page (live events arrived first, or a
     * refresh during a turn) keeps its items and only takes the metadata it lacks. A model drawn from
     * the cache holds only the end of the chat: the first page replaces it, and only the events after
     * that page stay. A chat that continues an earlier session after an agent switch keeps the
     * earlier part it drew, and draws it now when its own log fits in this page ([SwitchChain]).
     */
    suspend fun refresh(chatId: SessionId, agentId: AgentId? = null): TranscriptModel {
        val entry = opened[chatId.value] ?: return TranscriptModel(chatId, agentId = agentId)
        val reply = link.request(
            WsMethods.GetSessionPayloadTail,
            SessionPayloadTailRequest(chatId, pageSize),
        )
        val page = reply.okOrNull()
        if (page == null) {
            DataLog.warn("get_session_payload_tail ${chatId.value} failed: ${reply.failureLabel()}")
            return entry.state.value
        }
        onHistoryPage(chatId, agentId ?: entry.state.value.agentId ?: page.metadata.agentId, page)
        val fetched = withContext(compute) { TranscriptFold.fromHistory(chatId, page, agentId ?: entry.state.value.agentId) }
        val history = if (page.isWholeLog(pageSize)) fetched.copy(hasOlder = false) else fetched
        // Read after the round trip: live events that landed meanwhile are part of the model.
        val current = entry.state.value
        val sameLog = current.logEpoch == null || history.logEpoch == null || current.logEpoch == history.logEpoch
        val drawn = if (entry.loaded && sameLog && current.lastSeq > history.lastSeq) {
            current.copy(
                title = history.title ?: current.title,
                agentId = current.agentId ?: history.agentId,
                logEpoch = current.logEpoch ?: history.logEpoch,
                hasOlder = current.hasOlder && history.hasOlder,
                commands = current.commands ?: history.commands,
                continuedFrom = current.continuedFrom ?: history.continuedFrom,
                switches = SwitchChain.merge(current.switches, history.switches),
            )
        } else {
            val fresh = history.copy(
                agentId = agentId ?: history.agentId,
                fromCache = false,
                // Only the stream that follows ends this: the page may be older than the newest message.
                catchingUp = current.catchingUp,
                commands = history.commands ?: current.commands,
                // The page of an older computer has no usage: the last report stays until the next one.
                usage = current.usage,
                // Places are comparable within one log only: against another, what the page says is newer.
                usageSeq = if (current.logEpoch == history.logEpoch) current.usageSeq else 0,
            )
            // The host's log leaves some events out, so the last ones the phone stored can be newer than all of it.
            val newer = entry.stored.orEmpty().filter { (seq, _) -> sameLog && seq > history.lastSeq }
            SwitchChain.keepEarlier(current, if (newer.isEmpty()) fresh else TranscriptFold.applyAll(fresh, newer))
        }
        val merged = drawn.withReports(page)
        entry.state.value = merged.withHostActivity()
        entry.stored = null
        rememberChat(chatId, page.metadata, merged)
        if (!merged.hasOlder && merged.earlier == null && merged.continuedFrom != null) earlierPage(chatId, entry, pageSize)
        return entry.state.value
    }

    /**
     * Loads the page above the oldest loaded message (`get_session_payload_before`, anchor
     * included). A tail also carries the file changes made before it, so its oldest item is not
     * where the loaded history starts. Once the host reports `exhausted`, a chat that continues an earlier session after
     * an agent switch goes on into that session ([SwitchChain.nextEarlierStep]). Returns
     * [OlderResult.NoMore] at the start of the conversation.
     */
    suspend fun older(chatId: SessionId, limit: Int = pageSize): OlderResult {
        val entry = opened[chatId.value] ?: return OlderResult.Failed(null, "The chat is not open.")
        val current = entry.state.value
        val own = current.items.filter { !it.spliced }
        val oldest = (own.firstOrNull { it.isMessage } ?: own.firstOrNull())?.seq
        if (!current.hasOlder || oldest == null) return earlierPage(chatId, entry, limit)
        val reply = link.request(
            WsMethods.GetSessionPayloadBefore,
            SessionPayloadBeforeRequest(chatId, beforeSeq = oldest, limit = limit),
        )
        val payload = reply.okOrNull()
            ?: return OlderResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        onHistoryPage(chatId, current.agentId, payload)
        val page = withContext(compute) { TranscriptFold.fromHistory(chatId, payload, current.agentId) }
        // Prepend to the model as it is now, not as it was before the round trip: live events that
        // arrived while the page loaded stay. The page goes under the earlier session's band.
        val latest = entry.state.value
        val (band, held) = latest.items.partition { it.spliced }
        val items = band + TranscriptFold.prependPage(held, page.items)
        val added = items.size - latest.items.size
        val exhausted = payload.exhausted == true
        entry.state.value = latest.copy(
            items = items,
            hasOlder = !exhausted,
            switches = SwitchChain.merge(latest.switches, page.switches),
        )
        if (added == 0 && exhausted) return earlierPage(chatId, entry, limit)
        return OlderResult.Loaded(added)
    }

    /** Draws the next page of the session this chat continues ([SwitchChain.splice]). */
    private suspend fun earlierPage(chatId: SessionId, entry: OpenChat, limit: Int): OlderResult {
        val step = SwitchChain.nextEarlierStep(entry.state.value) ?: return OlderResult.NoMore
        val reply = when (step) {
            is SwitchChain.EarlierStep.Tail ->
                link.request(WsMethods.GetSessionPayloadTail, SessionPayloadTailRequest(step.sessionId, limit))
            is SwitchChain.EarlierStep.Before ->
                link.request(WsMethods.GetSessionPayloadBefore, SessionPayloadBeforeRequest(step.sessionId, step.beforeSeq, limit))
        }
        val payload = reply.okOrNull()
        if (payload == null) {
            val error = reply.errOrNull()
            if (error?.code == WsErrorCode.NotFound) {
                entry.state.value = SwitchChain.endChain(entry.state.value, step.sessionId)
                return OlderResult.NoMore
            }
            DataLog.warn("earlier session of ${chatId.value} failed: ${reply.failureLabel()}")
            return OlderResult.Failed(error?.code?.value, reply.failureText())
        }
        val latest = entry.state.value
        val spliced = withContext(compute) { SwitchChain.splice(latest, step, payload, limit) }
        // Commit against the model as it is now: live events that landed during the splice stay,
        // and a page for a step the chain has already passed (a refresh and an older() racing) is dropped.
        val now = entry.state.value
        if (now !== latest && SwitchChain.nextEarlierStep(now) != step) return OlderResult.Loaded(0)
        val next = if (now === latest) spliced else SwitchChain.splice(now, step, payload, limit)
        entry.state.value = next
        return OlderResult.Loaded(next.items.size - now.items.size)
    }

    /**
     * Drops [questionId] from whichever open chat holds it: this device's answer landed, or the
     * host no longer holds the question. The host sends no event for an answer
     * (`web/permissions/questions.rs` `settle`), so nothing else would take the card down here.
     */
    fun settleQuestion(questionId: String) {
        scope.launch {
            for (entry in opened.values) {
                val model = entry.state.value
                if (model.pendingQuestions.any { it.questionId == questionId }) {
                    entry.state.value = TranscriptFold.settleQuestion(model, questionId)
                }
            }
        }
    }

    /**
     * Drops [requestId] from whichever open chat holds it: this device's answer landed. The host
     * sends no event for an answer (`web/permissions/elicitations.rs` `settle`).
     */
    fun settleElicitation(requestId: String) {
        scope.launch {
            for (entry in opened.values) {
                val model = entry.state.value
                if (model.pendingElicitations.any { it.requestId == requestId }) {
                    entry.state.value = TranscriptFold.settleElicitation(model, requestId)
                }
            }
        }
    }

    /** Drops the permission request [requestId] from whichever open chat holds it: the host no longer does, and may have sent no event. */
    fun settlePermission(requestId: String) {
        scope.launch {
            for (entry in opened.values) {
                val model = entry.state.value
                if (model.pendingPermissions.any { it.requestId == requestId }) {
                    entry.state.value = TranscriptFold.settlePermission(model, requestId)
                }
            }
        }
    }

    /** Drops the install request [requestId] from whichever open chat holds it: the host no longer does. */
    fun settleInstall(requestId: String) {
        scope.launch {
            for (entry in opened.values) {
                val model = entry.state.value
                if (model.pendingInstalls.any { it.requestId == requestId }) {
                    entry.state.value = TranscriptFold.settleInstall(model, requestId)
                }
            }
        }
    }

    /**
     * Closes the stream of [chatId] and persists its cursor. With [keep] its model stays among the
     * [recent] ones for the next [open]; without, that open loads the chat from the host again.
     */
    fun close(chatId: SessionId, keep: Boolean = true) {
        recent.remove(chatId.value)
        val entry = opened.remove(chatId.value) ?: return
        entry.job?.cancel()
        entry.stream?.close()
        if (keep && entry.loaded && !entry.state.value.gone) {
            recent[chatId.value] = entry.state.value
            if (recent.size > RECENT_CHATS) recent.remove(recent.keys.first())
        }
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
            DataLog.warn("subscribe ${chatId.value} failed: ${simpleNameOf(failure)}")
            return
        }
        entry.stream = stream
        entry.job = scope.launch {
            // The host's pending permissions (the subscribe reply's list, then live adds and
            // resolves) reach the card even when the log does not carry the request.
            val restoring = launch {
                stream.pendingPermissions.collect { listed ->
                    entry.state.value = TranscriptFold.restorePermissions(entry.state.value, listed)
                }
            }
            try {
                stream.updates.collect { update -> onUpdate(chatId, entry, update) }
            } catch (cancelled: kotlinx.coroutines.CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                DataLog.warn("session stream ${chatId.value} ended: ${simpleNameOf(failure)}")
            } finally {
                restoring.cancel()
            }
        }
    }

    private suspend fun onUpdate(chatId: SessionId, entry: OpenChat, update: SessionUpdate) {
        when (update) {
            is SessionUpdate.Event -> applyEvent(chatId, entry, update.seq, update.event)
            is SessionUpdate.Reset -> {
                val snapshot = update.snapshot
                val events = snapshot.events.map { it.seq to it.decode() }
                onReset(chatId, events)
                val rebuilt = TranscriptFold.fromSnapshot(entry.state.value, snapshot.logEpoch, snapshot.watermark, events)
                val withQuestions = snapshot.pendingQuestions
                    ?.let { TranscriptFold.restoreQuestions(rebuilt, it, snapshot.headSeq) }
                    ?: rebuilt
                val withElicitations = snapshot.pendingElicitations
                    ?.let { TranscriptFold.restoreElicitations(withQuestions, it, snapshot.headSeq) }
                    ?: withQuestions
                val withInstalls = TranscriptFold.restoreInstalls(
                    withElicitations,
                    snapshot.pendingMcpInstalls.orEmpty().installRequests(),
                    known = entry.state.value.pendingInstalls,
                )
                // A reset replaces the log, and the snapshot carries the pending list of the same moment.
                entry.state.value = TranscriptFold.restorePermissions(withInstalls, snapshot.pendingPermissions.orEmpty()).copy(catchingUp = false)
                entry.stored = null
                cache(chatId, update.snapshot.events)
                persistRow(chatId, entry.state.value)
            }
            is SessionUpdate.PendingQuestions ->
                entry.state.value = TranscriptFold.restoreQuestions(entry.state.value, update.questions, update.headSeq)
            is SessionUpdate.PendingElicitations ->
                entry.state.value = TranscriptFold.restoreElicitations(entry.state.value, update.elicitations, update.headSeq)
            is SessionUpdate.PendingInstalls ->
                entry.state.value = TranscriptFold.restoreInstalls(entry.state.value, update.installs)
            is SessionUpdate.CaughtUp -> {
                val current = entry.state.value.copy(catchingUp = false)
                // A turn end in the replay took the restored cards along, also one a later turn asked for.
                entry.state.value = update.permissions
                    ?.let { TranscriptFold.restorePermissions(TranscriptFold.dropSettledPermissions(current, it), it) }
                    ?: current
            }
            SessionUpdate.Gone -> {
                entry.state.value = entry.state.value.copy(gone = true, catchingUp = false, runState = RunState.Idle, openTurn = null)
                entry.stream?.close()
                entry.job = null
            }
            is SessionUpdate.Stalled -> DataLog.warn("session stream ${chatId.value} stalled: ${update.code}")
        }
    }

    private suspend fun applyEvent(chatId: SessionId, entry: OpenChat, seq: Long, event: SessionEvent) {
        val next = TranscriptFold.apply(entry.state.value, seq, event, atMs = clock())
        if (next === entry.state.value) return
        entry.state.value = next
        _liveEvents.emit(ChatEvent(chatId, seq, event))
        if (event is SessionEvent.PromptCompleted) {
            _turnEnds.emit(TurnEnded(chatId, event.turnId))
        }
        if (seq > 0 && cache != null) {
            entry.unsaved += SessionEvents.envelope(chatId, seq, event)
            val due = event is SessionEvent.PromptCompleted || seq - entry.lastCachedSeq >= PERSIST_EVERY
            if (due) entry.cursorDue = next
            // A running flush picks the frame up before it ends (the state is confined, so it cannot
            // finish between this check and its last look at `unsaved`).
            if (entry.flushing?.isActive != true) entry.flushing = scope.launch { flush(chatId, entry) }
        }
    }

    /**
     * Writes [OpenChat.unsaved] in batches behind the stream, then the due cursor. A burst (the
     * replay after a subscribe, a fast stream) becomes a few cache writes instead of one per event,
     * and the next event never waits for the database.
     */
    private suspend fun flush(chatId: SessionId, entry: OpenChat) {
        try {
            while (entry.unsaved.isNotEmpty() || entry.cursorDue != null) {
                val batch = entry.unsaved.toList()
                entry.unsaved.clear()
                val due = entry.cursorDue
                entry.cursorDue = null
                cache(chatId, batch)
                if (due != null) persistRow(chatId, due)
            }
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            entry.unsaved.clear()
            entry.cursorDue = null
            DataLog.warn("caching ${chatId.value} failed: ${simpleNameOf(failure)}")
        }
    }

    private suspend fun cache(chatId: SessionId, frames: List<WsEvent>) {
        val store = cache ?: return
        // An install request can quote a pasted configuration, so it never reaches the disk.
        val events = frames.filter { it.type != WsEventType.McpInstallRequest }
        if (events.isEmpty()) return
        val rendered = withContext(compute) { events.map { CachedEvent(it.seq, WsCodec.encodeServerFrame(it).toString()) } }
        store.appendEvents(chatId.value, rendered, CACHE_WINDOW)
        val entry = opened[chatId.value] ?: return
        entry.cachedCount = (entry.cachedCount + rendered.size).coerceAtMost(CACHE_WINDOW)
    }

    /**
     * Saves the chat's cached row from a tail page, creating it on the first open, so the offline
     * host screen can list the chat. It carries the cursor, as [persistRow] does.
     */
    private suspend fun rememberChat(chatId: SessionId, meta: SessionPayloadMetadata, model: TranscriptModel) {
        val store = cache ?: return
        val row = store.findChat(chatId.value)
        store.saveChat(
            CachedChat(
                hostId = hostId,
                sessionId = chatId.value,
                projectId = meta.projectId?.ifBlank { null } ?: row?.projectId,
                title = model.title ?: row?.title ?: TranscriptFold.UNTITLED,
                agentId = (model.agentId ?: meta.agentId)?.value ?: row?.agentId,
                updatedAt = clock(),
                lastSeq = model.lastSeq,
                epoch = model.logEpoch,
                unread = row?.unread ?: 0,
                status = row?.status ?: IDLE,
            ),
        )
        opened[chatId.value]?.lastCachedSeq = model.lastSeq
    }

    /** Persists `(lastSeq, logEpoch)` on the cached row, so a cold start resumes from here. */
    private suspend fun persistRow(chatId: SessionId, model: TranscriptModel) {
        val store = cache ?: return
        val row = store.findChat(chatId.value) ?: return
        if (row.lastSeq == model.lastSeq && row.epoch == model.logEpoch) return
        store.saveChat(row.copy(lastSeq = model.lastSeq, epoch = model.logEpoch, updatedAt = clock()))
        opened[chatId.value]?.lastCachedSeq = model.lastSeq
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

        /** How many closed chats keep their model: the ones a reader goes back and forth between. */
        const val RECENT_CHATS: Int = 8

        /** Up to this many missed events are replayed one by one; past it, one tail page is cheaper. */
        const val RESUME_LIMIT: Long = 500

        /** One tail page; the host clamps `limit` to 1..500. */
        const val DEFAULT_PAGE_SIZE: Int = 50

        /** Persist the cursor at least every this many events, besides at every turn end. */
        const val PERSIST_EVERY: Long = 20

        /** A new cached row's status word (`ChatCacheEntity.status`). */
        private const val IDLE = "idle"
    }
}

/** A single-page read of a chat the socket does not need to subscribe to (a preview, a search hit). */
suspend fun HostLink.pageTail(
    chatId: SessionId,
    limit: Int = TranscriptRepository.DEFAULT_PAGE_SIZE,
): MaterializedSessionPayload? = readTail(chatId, limit).okOrNull()

/** [pageTail] that says why there is no page. */
suspend fun HostLink.readTail(
    chatId: SessionId,
    limit: Int = TranscriptRepository.DEFAULT_PAGE_SIZE,
): WsResult<MaterializedSessionPayload> = request(WsMethods.GetSessionPayloadTail, SessionPayloadTailRequest(chatId, limit))

/**
 * What the host has of a chat: which of the messages somebody looked for, and the turn a message started last.
 * [known] is false when the host answered that it cannot read the chat: of the messages that are not in [keys]
 * nobody can say then whether it has them, and asking again says the same.
 */
data class Recorded(val keys: Set<String>, val lastTurn: TurnId? = null, val turnActive: Boolean? = null, val known: Boolean = true)

/** How far before a message was written it is looked for: the clocks of a phone and a computer differ. */
const val LOOK_BACK_MS: Long = 24L * 60 * 60 * 1000

private const val LOOK_PAGE = 200

/**
 * Which of [keys] (`turn:<id>`, `steer:<id>`) are messages of [chatId], looked up by their ids from the
 * newest message back to the ones before [sinceMs]. Null when the host could not be asked: then somebody has
 * to ask again. A chat the host does not have has none of them.
 */
suspend fun HostLink.recorded(chatId: SessionId, keys: Set<String>, sinceMs: Long): Recorded? {
    val tail = readTail(chatId, LOOK_PAGE)
    if (tail.errOrNull()?.code == WsErrorCode.NotFound) return Recorded(emptySet())
    var page = tail.okOrNull() ?: return if (tail.asksAgain) null else Recorded(emptySet(), known = false)
    val turnActive = page.metadata.turnActive
    var lastTurn: TurnId? = null
    val found = HashSet<String>()
    var reached = Long.MAX_VALUE
    while (true) {
        page.messages.mapNotNullTo(found) { message -> message.id.takeIf { it in keys } }
        if (lastTurn == null) lastTurn = page.messages.filter { it.id.startsWith("turn:") }.maxByOrNull { it.seq }?.let { TurnId(it.id.removePrefix("turn:")) }
        val oldest = page.messages.minByOrNull { it.seq }
        val all = found.size == keys.size && lastTurn != null
        if (all || oldest == null || page.exhausted == true || oldest.timestamp < sinceMs || oldest.seq >= reached) {
            return Recorded(found, lastTurn, turnActive)
        }
        reached = oldest.seq
        val before = request(WsMethods.GetSessionPayloadBefore, SessionPayloadBeforeRequest(chatId, beforeSeq = oldest.seq, limit = LOOK_PAGE))
        page = before.okOrNull() ?: return if (before.asksAgain) null else Recorded(found, lastTurn, turnActive, known = false)
    }
}

/** The request did not reach what it asks, so another time it can say more. */
private val WsResult<*>.asksAgain: Boolean
    get() = when (val code = errOrNull()?.code) {
        null -> requestFailureOrNull() != RequestFailure.Malformed
        else -> code == WsErrorCode.Unauthorized || code == WsErrorCode.RateLimited
    }

/** The chat's cursor, seeded without subscribing (`get_session_cursor`, protocol.md §4.3). */
suspend fun HostLink.sessionCursor(chatId: SessionId): SessionCursor? {
    val value = request(WsMethods.GetSessionCursor, SessionIdPayload(chatId)).okOrNull() ?: return null
    return SessionCursor(logEpoch = value.logEpoch, lastSeq = value.watermark, headSeq = value.headSeq ?: 0)
}
