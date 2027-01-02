package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionIdPayload
import dev.usetroupe.android.core.model.SessionSnapshot
import dev.usetroupe.android.core.model.SessionSubscribeReply
import dev.usetroupe.android.core.model.SubscribePayload
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsRequest
import dev.usetroupe.android.core.model.installRequests
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** One item of a session's stream. */
sealed interface SessionUpdate {
    /** An applied event, in log order; [seq] is `0` for non-log events (permission cards, `agent_working`). */
    data class Event(val seq: Long, val event: SessionEvent) : SessionUpdate

    /**
     * Snapshot recovery after a gap, `stale` or an epoch change: **replace** the transcript with
     * [events] (protocol.md §4.3).
     */
    data class Reset(val snapshot: SessionSnapshot, val events: List<SessionEvent>) : SessionUpdate

    /**
     * The host's unanswered questions of the session from a `subscribe` reply, oldest first
     * (`payloads.rs` `SessionSubscribeReply.pending_questions`). Sent after the replay the reply
     * covers. A question answered on another device sends no event, so the list is the truth for
     * every question raised at or before [headSeq]. A snapshot carries its own list in [Reset].
     */
    data class PendingQuestions(val questions: List<SessionEvent.QuestionRequested>, val headSeq: Long) : SessionUpdate

    /**
     * The host's unanswered elicitations of the session from a `subscribe` reply, oldest first
     * (`payloads.rs` `SessionSubscribeReply.pending_elicitations`, filled by
     * `src-tauri/src/web/ws/subscribe.rs` `attach_pending_prompts`). Same rules as
     * [PendingQuestions]: nothing in the log says an elicitation was answered, so the list is the
     * truth for every request raised at or before [headSeq].
     */
    data class PendingElicitations(val elicitations: List<SessionEvent.ElicitationRequested>, val headSeq: Long) : SessionUpdate

    /**
     * The install requests of agents the host still holds for the session, from a `subscribe` reply
     * (`pending_mcp_installs`). They are live only: no replay carries one, so the list replaces what
     * was known, and what came while the reply was on its way follows it.
     */
    data class PendingInstalls(val installs: List<SessionEvent.InstallRequested>) : SessionUpdate

    /**
     * The host answered a subscribe and everything it replayed was sent before this. [permissions]
     * are the cards still waiting then, or null when the host sent no list: a card that is not on it
     * ended, which the log does not say.
     */
    data class CaughtUp(val permissions: List<SessionEvent.PermissionRequested>?) : SessionUpdate

    /** `not_found`: the host no longer has the session; the subscription ended. */
    data object Gone : SessionUpdate

    /** Subscribe failed six times in a row on this socket; retried after the next reconnect (`ws-session-retry.ts:12-15`). */
    data class Stalled(val code: String?) : SessionUpdate
}

/**
 * A live subscription to one session. [updates] has a single collector. [pendingPermissions]
 * holds the cards still waiting, restored from every subscribe and snapshot reply (they are not
 * in the durable log, protocol.md §3.8) and kept current from `permission_request` /
 * `permission_resolved`. [cursor] is what to persist across process death.
 */
class SessionSubscription internal constructor(
    val sessionId: SessionId,
    val updates: Flow<SessionUpdate>,
    val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>>,
    val cursor: StateFlow<SessionCursor>,
    private val onClose: () -> Unit,
) {
    fun close() = onClose()
}

/**
 * Session streams over the cursor model (protocol.md §4.1-4.3, §4.5; React `ws-transport.ts`,
 * Rune `ws.rs` / `cursor.rs`). Replay events arrive **before** the subscribe reply, so frames
 * that overtake a reply are held and judged once the reply names the replay frontier
 * (Rune `cursor.rs` `Held`).
 */
internal class SessionRegistry(private val host: LinkHost) {
    private sealed interface Held {
        data class Event(val event: WsEvent) : Held

        data object Gap : Held
    }

    private sealed interface Sync {
        /** Not subscribed on the current socket. */
        data object Idle : Sync

        /** A subscribe or snapshot is in flight on [linkId]. */
        class Syncing(val linkId: Int) : Sync {
            val held = ArrayList<Held>()
            var lost = false
        }

        data class Live(val linkId: Int) : Sync

        /** Waiting to retry, or gave up, on [linkId]. */
        data class Parked(val linkId: Int) : Sync
    }

    /** How one sync ended. */
    enum class Outcome { Live, Gone, Failed, Stalled, Closed }

    private class Entry(val id: SessionId, start: SessionCursor?) {
        val out = Channel<SessionUpdate>(Channel.UNLIMITED)
        val cursorState = MutableStateFlow(start ?: SessionCursor())
        val pending = MutableStateFlow<List<SessionEvent.PermissionRequested>>(emptyList())

        /** The host said what waits, so an empty [pending] means nothing does. */
        val listed = MutableStateFlow(false)
        var cursor: SessionCursor
            get() = cursorState.value
            set(value) {
                cursorState.value = value
            }

        /** No cursor from the caller: the first subscribe is live only (`subscribe.rs:9-20`). */
        var liveOnly = start == null
        var sync: Sync = Sync.Idle
        var failures = 0
        var lastProgressMs = 0L
        val seenTurns = HashSet<String>()
    }

    private val entries = LinkedHashMap<SessionId, Entry>()
    private var priority: List<SessionId> = emptyList()

    fun setPriority(order: List<SessionId>) {
        priority = order
    }

    fun subscribe(sessionId: SessionId, cursor: SessionCursor?, onClose: (SessionId, Any) -> Unit): SessionSubscription {
        entries.remove(sessionId)?.out?.close()
        val entry = Entry(sessionId, cursor)
        entries[sessionId] = entry
        host.authedLink()?.let { link -> link.scope.launch { if (entry.sync == Sync.Idle) sync(link, entry) } }
        return SessionSubscription(
            sessionId,
            entry.out.receiveAsFlow(),
            entry.pending.asStateFlow(),
            entry.cursorState.asStateFlow(),
        ) { onClose(sessionId, entry) }
    }

    fun isSubscribed(sessionId: SessionId): Boolean = sessionId in entries

    /** The waiting permissions of an open subscription, once the host said which; null without one. */
    suspend fun waitingPermissions(sessionId: SessionId): List<SessionEvent.PermissionRequested>? {
        val entry = entries[sessionId] ?: return null
        entry.listed.first { it }
        return entry.pending.value
    }

    /** Ends the subscription [token] created, unless a newer one replaced it. */
    fun close(sessionId: SessionId, token: Any) {
        if (entries[sessionId] === token) {
            entries.remove(sessionId)
            (token as Entry).out.close()
        }
    }

    fun onLinkDown() {
        entries.values.forEach {
            it.sync = Sync.Idle
            it.failures = 0
            it.listed.value = false
        }
    }

    /**
     * The order React resubscribes in before declaring live (`acp-store/index.ts:640-653`):
     * the caller's on-screen chats, then chats with pending permission cards, then chats with an
     * unconfirmed prompt.
     */
    fun priorityOrder(unconfirmed: List<SessionId>): List<SessionId> {
        val withCards = entries.values.filter { it.pending.value.isNotEmpty() }.map { it.id }
        return (priority + withCards + unconfirmed).distinct().filter { it in entries }
    }

    /** Subscribes [ids] one at a time on [link]; per-session failures retry on their own. */
    suspend fun resubscribe(link: Link, ids: List<SessionId>) {
        for (id in ids) {
            val entry = entries[id] ?: continue
            if (entry.sync != Sync.Idle) continue
            sync(link, entry)
        }
    }

    /**
     * The background pass (React step 7): the remaining sessions one at a time, re-reading the
     * priority list each step so a newly opened chat goes first. False when a subscribe stalled:
     * the caller replaces the socket.
     */
    suspend fun backgroundPass(link: Link): Boolean {
        while (!link.closed) {
            val next = (priority.mapNotNull { entries[it] } + entries.values).firstOrNull { it.sync == Sync.Idle }
                ?: return true
            if (sync(link, next) == Outcome.Stalled) return false
        }
        return true
    }

    fun onEvent(link: Link, event: WsEvent) {
        val entry = event.sid?.let { entries[it] } ?: return
        if (event.seq == 0L) {
            // Not a cursor event (`ws-transport.ts:4475-4482`): deliver as it comes.
            deliver(entry, 0, event.decode())
            return
        }
        when (val sync = entry.sync) {
            is Sync.Syncing -> if (sync.linkId == link.id) {
                entry.lastProgressMs = host.nowMs()
                hold(sync, Held.Event(event))
            }
            is Sync.Live -> if (sync.linkId == link.id && !apply(entry, event)) {
                startRecovery(link, entry, listOf(Held.Event(event)))
            }
            else -> Unit
        }
    }

    fun onGap(link: Link, sessionId: SessionId) {
        val entry = entries[sessionId] ?: return
        when (val sync = entry.sync) {
            is Sync.Syncing -> if (sync.linkId == link.id) hold(sync, Held.Gap)
            is Sync.Live -> if (sync.linkId == link.id) startRecovery(link, entry, emptyList())
            else -> Unit
        }
    }

    private fun hold(sync: Sync.Syncing, item: Held) {
        if (sync.held.size >= HELD_LIMIT) sync.lost = true else sync.held += item
    }

    /** Applies [event] by the cursor verdict; false on a gap (the caller recovers). */
    private fun apply(entry: Entry, event: WsEvent): Boolean {
        when (entry.cursor.judge(event.seq)) {
            SessionCursor.Verdict.Duplicate -> return true
            SessionCursor.Verdict.Apply -> {
                entry.cursor = entry.cursor.copy(lastSeq = event.seq)
                val typed = event.decode()
                // `prompt_complete` is idempotent: dedupe by turn; the cursor still advances (`ws-transport.ts:4508-4515`).
                if (typed is SessionEvent.PromptCompleted) {
                    val turn = typed.turnId?.value
                    if (turn != null && !entry.seenTurns.add(turn)) return true
                }
                deliver(entry, event.seq, typed)
                return true
            }
            SessionCursor.Verdict.Gap -> return false
        }
    }

    private fun deliver(entry: Entry, seq: Long, event: SessionEvent) {
        when (event) {
            is SessionEvent.PermissionRequested ->
                entry.pending.value = entry.pending.value.filter { it.requestId != event.requestId } + event
            is SessionEvent.PermissionResolved ->
                entry.pending.value = entry.pending.value.filter { it.requestId != event.requestId }
            // The host releases a turn's requests when it ends. An end in the replay is older than the list.
            is SessionEvent.PromptCompleted -> if (seq > entry.cursor.headSeq) {
                entry.pending.value = entry.pending.value.filter { it.agentId != event.agentId }
            }
            else -> Unit
        }
        entry.out.trySend(SessionUpdate.Event(seq, event))
    }

    /** Subscribes (or recovers) [entry] on [link] and retries per `ws-session-retry.ts`. */
    private suspend fun sync(link: Link, entry: Entry): Outcome {
        if (entries[entry.id] !== entry || link.closed) return Outcome.Closed
        val snapshotMode = entry.failures >= CURSOR_ATTEMPTS || entry.cursor.needsRecovery
        val syncing = begin(link, entry, emptyList())
        val outcome = if (snapshotMode) {
            snapshot(link, entry, syncing)
        } else {
            subscribe(link, entry, syncing, entry.liveOnly)
        }
        return finish(link, entry, outcome)
    }

    /**
     * Snapshot recovery after a gap: the session leaves live streaming at once, so frames that
     * arrive meanwhile are held instead of judged again.
     */
    private fun startRecovery(link: Link, entry: Entry, carried: List<Held>) {
        if (entries[entry.id] !== entry || link.closed) return
        val syncing = begin(link, entry, carried)
        link.scope.launch { finish(link, entry, snapshot(link, entry, syncing)) }
    }

    private fun begin(link: Link, entry: Entry, carried: List<Held>): Sync.Syncing {
        val syncing = Sync.Syncing(link.id)
        syncing.held += carried
        entry.sync = syncing
        entry.lastProgressMs = host.nowMs()
        return syncing
    }

    private fun finish(link: Link, entry: Entry, outcome: Outcome): Outcome {
        if (outcome == Outcome.Failed || outcome == Outcome.Stalled) scheduleRetry(link, entry)
        return outcome
    }

    private suspend fun subscribe(link: Link, entry: Entry, syncing: Sync.Syncing, liveOnly: Boolean): Outcome {
        val cursor = entry.cursor
        val payload = if (liveOnly) {
            SubscribePayload(entry.id)
        } else {
            SubscribePayload(entry.id, cursor.lastSeq, cursor.logEpoch)
        }
        val reply = await(link, entry, WsMethods.Subscribe.request(host.nextRequestId(), payload))
        return when (reply) {
            null -> Outcome.Stalled
            is ReplyOutcome.Timeout -> Outcome.Stalled
            is ReplyOutcome.Closed -> Outcome.Closed
            is ReplyOutcome.Reply -> when (val r = reply.reply) {
                is WsReply.Ok -> {
                    val body = runCatching { WsMethods.Subscribe.decodeReply(r) }.getOrNull() ?: return Outcome.Failed
                    if (cursor.logEpoch != null && body.logEpoch != cursor.logEpoch) {
                        // A new log incarnation even without `stale`: clear the cursor and recover (`ws-transport.ts:1017-1031`).
                        entry.cursor = SessionCursor()
                        return snapshot(link, entry, syncing)
                    }
                    subscribed(link, entry, syncing, body, liveOnly)
                }
                is WsReply.Err -> when (r.error.code) {
                    WsErrorCode.NotFound -> gone(entry)
                    WsErrorCode.Stale -> snapshot(link, entry, syncing)
                    else -> Outcome.Failed
                }
            }
        }
    }

    private fun subscribed(
        link: Link,
        entry: Entry,
        syncing: Sync.Syncing,
        body: SessionSubscribeReply,
        liveOnly: Boolean,
    ): Outcome {
        val base = entry.cursor
        entry.cursor = base.copy(
            logEpoch = body.logEpoch,
            headSeq = body.headSeq,
            // A live-only subscribe starts at the head: the next reconnect replays from there.
            lastSeq = if (liveOnly) maxOf(base.lastSeq, body.headSeq) else base.lastSeq,
        )
        entry.liveOnly = false
        entry.pending.value = body.pendingPermissions.orEmpty()
        entry.listed.value = true
        // The list is of the moment at `headSeq`: a turn that ended before it must not take a request
        // along, and what came after it must not be undone.
        val outcome = goLive(link, entry, syncing, body.headSeq) {
            body.pendingMcpInstalls?.let { entry.out.trySend(SessionUpdate.PendingInstalls(it.installRequests())) }
        }
        body.pendingQuestions?.let { entry.out.trySend(SessionUpdate.PendingQuestions(it, body.headSeq)) }
        body.pendingElicitations?.let { entry.out.trySend(SessionUpdate.PendingElicitations(it, body.headSeq)) }
        // A held gap started a recovery instead: its Reset is what catches up.
        if (entry.sync is Sync.Live) entry.out.trySend(SessionUpdate.CaughtUp(body.pendingPermissions?.let { entry.pending.value }))
        return outcome
    }

    private suspend fun snapshot(link: Link, entry: Entry, syncing: Sync.Syncing): Outcome {
        val request = WsMethods.RecoverSessionSnapshot.request(host.nextRequestId(), SessionIdPayload(entry.id))
        val reply = await(link, entry, request)
        return when (reply) {
            null, is ReplyOutcome.Timeout -> Outcome.Stalled
            is ReplyOutcome.Closed -> Outcome.Closed
            is ReplyOutcome.Reply -> when (val r = reply.reply) {
                is WsReply.Ok -> {
                    val snap = runCatching { WsMethods.RecoverSessionSnapshot.decodeReply(r) }.getOrNull()
                        ?: return Outcome.Failed
                    // Cursor to (logEpoch, watermark), head to headSeq, seen turns cleared, transcript replaced (protocol.md §4.3).
                    entry.cursor = SessionCursor(snap.logEpoch, snap.watermark, snap.headSeq)
                    entry.liveOnly = false
                    entry.seenTurns.clear()
                    val typed = snap.events.map { it.decode() }
                    typed.forEach { event ->
                        if (event is SessionEvent.PromptCompleted) event.turnId?.let { entry.seenTurns += it.value }
                    }
                    entry.pending.value = snap.pendingPermissions.orEmpty()
                    entry.listed.value = true
                    entry.out.trySend(SessionUpdate.Reset(snap, typed))
                    goLive(link, entry, syncing)
                }
                is WsReply.Err -> when (r.error.code) {
                    WsErrorCode.NotFound -> gone(entry)
                    // `live_only` history: fall back to a subscribe without a cursor (protocol.md §4.3).
                    WsErrorCode.Unsupported -> {
                        entry.cursor = SessionCursor()
                        subscribe(link, entry, syncing, liveOnly = true)
                    }
                    else -> Outcome.Failed
                }
            }
        }
    }

    /**
     * Judges what overtook the reply, then streams live. A held gap or overflow recovers. [atHead]
     * runs after the held events up to [headSeq] and before the later ones; a recovery brings its own list.
     */
    private fun goLive(link: Link, entry: Entry, syncing: Sync.Syncing, headSeq: Long = 0, atHead: () -> Unit = {}): Outcome {
        entry.sync = Sync.Live(link.id)
        entry.failures = 0
        if (syncing.lost) {
            startRecovery(link, entry, emptyList())
            return Outcome.Live
        }
        val held = syncing.held.toList()
        val later = held.indexOfFirst { it is Held.Event && it.event.seq > headSeq }
        for ((index, item) in held.withIndex()) {
            if (index == later) atHead()
            val applied = item is Held.Event && apply(entry, item.event)
            if (!applied) {
                // Recover, carrying the rest so nothing that already arrived is lost.
                val carried = held.drop(if (item is Held.Event) index else index + 1)
                startRecovery(link, entry, carried)
                break
            }
        }
        if (later < 0) atHead()
        return Outcome.Live
    }

    private fun gone(entry: Entry): Outcome {
        if (entries[entry.id] === entry) entries.remove(entry.id)
        entry.out.trySend(SessionUpdate.Gone)
        entry.out.close()
        return Outcome.Gone
    }

    /**
     * Waits for a subscribe or snapshot reply with the no-progress bound: 15 s without a
     * replay frame for this session, or 300 s in total, is a stall (`ws-transport-timing.ts:39-47`).
     * Null = stalled.
     */
    private suspend fun await(link: Link, entry: Entry, request: WsRequest): ReplyOutcome? {
        val deferred: CompletableDeferred<ReplyOutcome> = link.send(request, backgrounded = false)
        val started = host.nowMs()
        val timing = host.timing
        while (true) {
            val now = host.nowMs()
            val idle = now - entry.lastProgressMs
            val wait = minOf(timing.resubscribeNoProgressMs - idle, timing.subscribeMaxMs - (now - started))
            if (wait <= 0) {
                link.forget(request.id)
                return null
            }
            withTimeoutOrNull(wait) { deferred.await() }?.let { return it }
        }
    }

    private fun scheduleRetry(link: Link, entry: Entry) {
        if (entries[entry.id] !== entry) return
        entry.failures++
        entry.sync = Sync.Parked(link.id)
        if (entry.failures >= GIVE_UP_AFTER) {
            entry.out.trySend(SessionUpdate.Stalled(null))
            return
        }
        link.scope.launch {
            delay(host.timing.sessionRetryMs(entry.failures))
            if (entries[entry.id] === entry && entry.sync == Sync.Parked(link.id) && !link.closed) sync(link, entry)
        }
    }

    private companion object {
        /** Frames held at most while one subscribe or snapshot is in flight (Rune `cursor.rs` `HELD_LIMIT`). */
        const val HELD_LIMIT = 2_048

        /** Two cursor attempts, then snapshot mode, give up after six (`ws-session-retry.ts:12-15`). */
        const val CURSOR_ATTEMPTS = 2
        const val GIVE_UP_AFTER = 6
    }
}
