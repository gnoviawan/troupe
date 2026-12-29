package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.DeviceAuthenticateReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.core.net.ws.ConnectionState
import dev.usetroupe.android.core.net.ws.DeviceSignIn
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.FrameSocket
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.RouteTarget
import dev.usetroupe.android.core.net.ws.SiblingChannel
import dev.usetroupe.android.core.net.ws.SocketChannel
import dev.usetroupe.android.core.net.ws.SocketListener
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.core.net.ws.WsTiming
import kotlin.random.Random
import kotlin.time.Clock
import kotlinx.atomicfu.atomic
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Where a host's `/terminal/ws` socket is. */
sealed interface TerminalLinkState {
    /** No route to follow: the host's `/ws` is not connected, or the connection was closed. */
    data object Offline : TerminalLinkState

    /** Opening the socket (on a relay, the E2EE channel) and signing in. */
    data object Connecting : TerminalLinkState

    /** Signed in. [write] false: a view-only device, every mutation is `FORBIDDEN` (terminal_ws.rs:728-741). */
    data class Live(val write: Boolean) : TerminalLinkState

    /** Signed in but not approved yet; `/ws` shows the approval code and the socket retries. */
    data object PendingApproval : TerminalLinkState

    data class Reconnecting(val attempt: Int, val reason: DisconnectReason, val retryInMs: Long) : TerminalLinkState

    /** The route or the sign-in was refused; nothing is retried until the host's route changes. */
    data class Unavailable(val reason: RefusalReason) : TerminalLinkState
}

/** What an attached terminal hears. Called on the connection's confined dispatcher. */
internal interface AttachSink {
    fun replay(reset: Boolean, gap: Boolean, bytes: ByteArray, snapshot: TerminalStateSnapshot)

    fun data(bytes: ByteArray)

    fun attached(result: TerminalAttachResult)

    fun event(event: TerminalEvent)

    /** The socket carrying the attachment dropped; it re-attaches from its cursor on the next one. */
    fun detached()

    /** The attach was refused (claim rotated or revoked, terminal gone): one generic `UNAUTHORIZED` (terminal_ws.rs:975-990). */
    fun lost(code: String, message: String)
}

/**
 * One host's `/terminal/ws`: a self-healing, signed-in socket that follows the route the host's
 * `/ws` [HostConnection] is connected on (direct, tunnel or relay alike: the relay forwards
 * `/terminal/ws` inside its E2EE channel, `connect_relay.rs:526-529`), plus the terminals
 * attached on it. Every piece of state lives on one confined dispatcher.
 *
 * Per socket: open -> `authChallenge` (carrier `terminal/ws`, terminal_ws.rs:309-330) -> signed
 * v2 `authenticate` with the stored device credential -> re-attach every terminal from its
 * cursor (`lastSeq` + `logEpoch`, terminal_ws.rs:964-1025) -> resend unanswered ledgered
 * commands with their `commandId` (commands.rs:1-12). The host writes nothing on a timer here
 * (Rune `link.rs:160`), so there is no ping: only a close or failure ends a socket.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class TerminalConnection(
    private val channel: SiblingChannel,
    routes: Flow<HostRoute?>,
    private val timing: WsTiming = WsTiming(),
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val random: Random = Random.Default,
    private val newCommandId: () -> String = ::randomId,
    private val now: () -> Long = { Clock.System.now().toEpochMilliseconds() },
) {
    private val logId = "terminal#${SEQUENCE.incrementAndGet()}"
    internal val confined = dispatcher.limitedParallelism(1)
    internal val scope = CoroutineScope(SupervisorJob() + confined)

    private val _state = MutableStateFlow<TerminalLinkState>(TerminalLinkState.Connecting)
    val state: StateFlow<TerminalLinkState> = _state.asStateFlow()

    private val live = MutableStateFlow<Socket?>(null)
    private val attachments = LinkedHashMap<String, Attachment>()
    private val journal = ArrayList<Command>()
    private var visible = true
    private var requestSeq = 0
    private var attempt = 0

    /** Whether there is a route. Null until the first word about it, which comes a moment after the connection was made. */
    private val following = MutableStateFlow<Boolean?>(null)

    init {
        scope.launch {
            routes.collectLatest { route ->
                if (route == null) {
                    following.value = false
                    _state.value = TerminalLinkState.Offline
                    failJournal()
                } else {
                    following.value = true
                    attempt = 0
                    follow(route)
                }
            }
        }
    }

    // ---- terminals ----------------------------------------------------------------------------

    /**
     * Spawns a shell in [projectId] and attaches to it. The PTY keeps running after this device
     * leaves; its claim (64 hex, terminal.rs:316-318) lets this or another connection re-attach.
     */
    suspend fun spawn(
        projectId: String,
        cols: Int,
        rows: Int,
        cwd: String? = null,
        preface: String? = null,
    ): WsResult<TerminalSession> =
        when (
            val spawned = command(
                TerminalRequestType.Spawn,
                TerminalCodec.payload(SpawnPayload.serializer(), SpawnPayload(projectId, cols, rows, cwd)),
                SpawnedTerminal.serializer(),
            )
        ) {
            is WsResult.Ok -> WsResult.Ok(open(spawned.value.id, spawned.value.claim, cols, rows, preface = preface))
            is WsResult.Err -> spawned
            is WsResult.Failed -> spawned
        }

    /**
     * The terminals the host keeps for [projectId], each with a claim. Without [terminalId] a
     * terminal nobody is attached to gets a fresh claim that invalidates the old one; a terminal
     * another connection is attached to gets a shared claim and keeps its holder
     * (`pty/manager/lifecycle.rs:509-560`).
     */
    suspend fun listPreserved(projectId: String, terminalId: String? = null): WsResult<PreservedTerminals> =
        request(
            TerminalRequestType.ListPreserved,
            TerminalCodec.payload(ListPreservedPayload.serializer(), ListPreservedPayload(projectId, terminalId)),
            PreservedTerminals.serializer(),
        )

    /**
     * Joins a terminal another device (or an earlier run of this one) started: a claim narrowed to
     * [terminalId], then attach. Both devices then read and write the same PTY (#851).
     */
    suspend fun join(projectId: String, terminalId: String, cols: Int, rows: Int): WsResult<TerminalSession> =
        when (val listed = listPreserved(projectId, terminalId)) {
            is WsResult.Ok -> {
                val claim = listed.value.terminals.firstOrNull { it.id == terminalId }?.claim
                if (claim == null) {
                    // The host offers no claim for a terminal it does not keep or cannot share; it
                    // reports both as the one generic refusal (terminal_ws.rs:1255-1257).
                    WsResult.Err(WsError(WsErrorCode(UNAUTHORIZED), "no claim for terminal $terminalId"))
                } else {
                    WsResult.Ok(open(terminalId, claim, cols, rows))
                }
            }
            is WsResult.Err -> listed
            is WsResult.Failed -> listed
        }

    /** Attaches to [terminalId] with [claim]; the session re-attaches by itself after every reconnect. */
    fun open(
        terminalId: String,
        claim: String,
        cols: Int,
        rows: Int,
        scrollback: Int = DEFAULT_SCROLLBACK,
        preface: String? = null,
    ): TerminalSession {
        val session = TerminalSession(this, terminalId, cols, rows, scrollback, preface)
        scope.launch {
            attachments.remove(terminalId)?.sink?.detached()
            val attachment = Attachment(terminalId, claim, session)
            attachments[terminalId] = attachment
            live.value?.let { attach(it, attachment) }
        }
        return session
    }

    /**
     * This device's window was hidden or shown. The host pauses PTY, cwd and git polling only
     * while every connection says hidden (terminal.rs:36-39).
     */
    fun setVisible(isVisible: Boolean) {
        scope.launch {
            visible = isVisible
            live.value?.let { sendVisibility(it) }
        }
    }

    /** Closes the socket and stops following the host for good. PTYs keep running. */
    fun close() {
        scope.launch {
            following.value = false
            failJournal()
            live.value?.teardown()
            scope.cancel()
        }
    }

    // ---- session plumbing (confined) ----------------------------------------------------------

    internal fun write(terminalId: String, text: String) {
        submit(Command(TerminalRequestType.Write, TerminalCodec.payload(WritePayload.serializer(), WritePayload(terminalId, text)), newCommandId()))
    }

    internal fun resize(terminalId: String, cols: Int, rows: Int) {
        val attachment = attachments[terminalId] ?: return
        val socket = live.value
        if (socket == null || !socket.attachedIds.contains(terminalId)) {
            attachment.pendingSize = cols to rows
            return
        }
        sendResize(socket, terminalId, cols, rows)
    }

    /**
     * Waits [AWAY_AFTER_MS] at most for the next socket when this one is gone. False when the host refused, was
     * not there in that time, or the caller gave up: the request is then taken back and never reaches the wire.
     */
    internal suspend fun kill(terminalId: String, until: Long = now() + AWAY_AFTER_MS): Boolean {
        val payload = TerminalCodec.payload(TerminalIdPayload.serializer(), TerminalIdPayload(terminalId))
        val command = Command(TerminalRequestType.Kill, payload, newCommandId(), until)
        submit(command)
        return try {
            withTimeoutOrNull(until - now()) { command.result.await() } is TerminalFrame.Ok
        } finally {
            journal.remove(command)
        }
    }

    /**
     * Ends a terminal whose claim the host no longer takes. The shell may still run, so it is joined again for a
     * new claim and ended with that. It counts as gone only when the host does not list it any more.
     */
    internal suspend fun killLost(projectId: String, terminalId: String): Boolean {
        val until = now() + AWAY_AFTER_MS
        val listed = (listPreserved(projectId, terminalId) as? WsResult.Ok)?.value ?: return false
        val terminal = listed.terminals.firstOrNull { it.id == terminalId } ?: return true
        val session = open(terminalId, terminal.claim ?: return false, terminal.cols, terminal.rows)
        return try {
            // The host ends a terminal only for a connection that is attached to it.
            val joined = withTimeoutOrNull(until - now()) { session.screen.first { it.status != TerminalStatus.Connecting } }
            when (joined?.status) {
                is TerminalStatus.Exited -> true
                TerminalStatus.Live -> kill(terminalId, until)
                else -> false
            }
        } finally {
            session.close()
        }
    }

    internal fun detach(terminalId: String, sink: AttachSink) {
        val attachment = attachments[terminalId]?.takeIf { it.sink === sink } ?: return
        attachments.remove(terminalId)
        live.value?.let { socket ->
            socket.attachedIds.remove(attachment.terminalId)
            socket.send(TerminalRequestType.Detach, TerminalCodec.payload(TerminalIdPayload.serializer(), TerminalIdPayload(terminalId)))
        }
    }

    internal fun post(block: () -> Unit) {
        scope.launch { block() }
    }

    // ---- requests -----------------------------------------------------------------------------

    private suspend fun <T> request(type: TerminalRequestType, payload: JsonElement, reply: KSerializer<T>): WsResult<T> =
        withContext(confined) {
            if (!hasRoute()) return@withContext WsResult.Failed(RequestFailure.NotConnected)
            val socket = awaitLive(timing.requestMs) ?: return@withContext WsResult.Failed(notLiveFailure())
            val frame = withTimeoutOrNull(timing.requestMs) { socket.send(type, payload).await() }
                ?: return@withContext WsResult.Failed(RequestFailure.Timeout)
            decode(frame, reply)
        }

    /** Waits for the first word about the route, but no longer than the app itself takes to call a computer away. */
    private suspend fun hasRoute(): Boolean = withTimeoutOrNull(AWAY_AFTER_MS) { following.first { it != null } } == true

    private suspend fun <T> command(type: TerminalRequestType, payload: JsonElement, reply: KSerializer<T>): WsResult<T> {
        val command = withContext(confined) {
            if (!hasRoute()) return@withContext null
            Command(type, payload, newCommandId()).also { submit(it) }
        } ?: return WsResult.Failed(RequestFailure.NotConnected)
        return when (val outcome = command.result.await()) {
            null -> WsResult.Failed(RequestFailure.NotConnected)
            else -> decode(outcome, reply)
        }
    }

    private fun <T> decode(frame: TerminalFrame?, reply: KSerializer<T>): WsResult<T> = when (frame) {
        is TerminalFrame.Ok -> runCatching { TroupeJson.decodeFromJsonElement(reply, frame.data) }
            .fold({ WsResult.Ok(it) }, { WsResult.Failed(RequestFailure.Malformed) })
        is TerminalFrame.Err -> WsResult.Err(WsError(WsErrorCode(frame.code), frame.error))
        else -> WsResult.Failed(RequestFailure.Closed)
    }

    /** Journals a ledgered request; sent now when signed in, else on the next socket. */
    private fun submit(command: Command) {
        if (following.value != true) {
            command.result.complete(null)
            return
        }
        if (command.isLate()) {
            command.result.complete(null)
            return
        }
        journal += command
        live.value?.let { dispatch(it, command) }
    }

    private fun dispatch(socket: Socket, command: Command) {
        val reply = socket.send(command.type, command.payload, command.commandId)
        socket.scope.launch {
            val frame = reply.await() ?: return@launch
            if (frame is TerminalFrame.Ok && frame.isInProgressReceipt()) {
                // The first run is still going (commands.rs:20-25): resend the same id later.
                delay(timing.commandRetryMs.first())
                if (live.value === socket && command in journal) dispatch(socket, command)
                return@launch
            }
            journal.remove(command)
            command.result.complete(frame)
        }
    }

    private fun failJournal(which: (Command) -> Boolean = { true }) {
        val failed = journal.filter(which)
        journal.removeAll(failed)
        failed.forEach { it.result.complete(null) }
    }

    /** By the wall clock: a sleeping phone stops its timers, and a late kill must not come out when it wakes. */
    private fun Command.isLate(): Boolean = until != null && now() >= until

    private suspend fun awaitLive(budgetMs: Long): Socket? {
        live.value?.let { return it }
        return withTimeoutOrNull(budgetMs) {
            combine(live, _state) { socket, state ->
                when {
                    socket != null -> Waited.Live(socket)
                    state is TerminalLinkState.Unavailable || state == TerminalLinkState.Offline -> Waited.Stop
                    else -> null
                }
            }.first { it != null }
        }.let { (it as? Waited.Live)?.socket }
    }

    private fun notLiveFailure(): RequestFailure = when (_state.value) {
        is TerminalLinkState.Unavailable, TerminalLinkState.Offline -> RequestFailure.NotConnected
        else -> RequestFailure.Timeout
    }

    private sealed interface Waited {
        data class Live(val socket: Socket) : Waited

        data object Stop : Waited
    }

    // ---- sockets ------------------------------------------------------------------------------

    private suspend fun follow(route: HostRoute) {
        while (true) {
            val target = when (val resolved = channel.target(route)) {
                is RouteTarget.Refused -> {
                    log("route not used: ${resolved.reason}")
                    _state.value = TerminalLinkState.Unavailable(resolved.reason)
                    awaitCancellation()
                }
                is RouteTarget.Socket -> resolved
            }
            _state.value = TerminalLinkState.Connecting
            log("open ${if (target.relay) "relay" else "direct"} ${target.url}")
            val end = runSocket(target)
            when (end) {
                is SocketEnd.Refused -> {
                    log("refused: ${end.reason}")
                    _state.value = TerminalLinkState.Unavailable(end.reason)
                    awaitCancellation()
                }
                SocketEnd.Pending -> _state.value = TerminalLinkState.PendingApproval
                is SocketEnd.Dropped -> Unit
            }
            val delayMs = timing.backoffMs(attempt, random)
            attempt++
            if (end is SocketEnd.Dropped) {
                log("dropped: ${end.reason}; retry $attempt in ${delayMs}ms")
                _state.value = TerminalLinkState.Reconnecting(attempt, end.reason, delayMs)
            }
            delay(delayMs)
        }
    }

    private suspend fun runSocket(target: RouteTarget.Socket): SocketEnd = coroutineScope {
        val socket = Socket(this)
        try {
            socket.raw = channel.open(target, socket)
            launch { read(socket) }
            launch { socket.end.complete(drive(socket)) }
            socket.end.await()
        } finally {
            if (live.value === socket) live.value = null
            if (socket.authed) attachments.values.forEach { it.sink.detached() }
            socket.teardown()
            coroutineContext.cancelChildren()
        }
    }

    private suspend fun read(socket: Socket) {
        for (input in socket.inbox) {
            when (input) {
                SocketInput.Opened -> socket.opened.complete(Unit)
                is SocketInput.Text -> onText(socket, input.text)
                is SocketInput.Closed -> {
                    log("closed code=${input.code}")
                    socket.end.complete(closeOutcome(socket, input.code, input.reason))
                    return
                }
                is SocketInput.Failed -> {
                    log("failed: ${input.reason}")
                    socket.end.complete(SocketEnd.Dropped(input.reason))
                    return
                }
            }
        }
    }

    /**
     * `4001` device revoked stops; `1012` access changed re-authenticates; anything else
     * (`1001` host going away, relay codes) reconnects (terminal_ws.rs:166-258, the same codes `/ws` uses).
     */
    private fun closeOutcome(socket: Socket, code: Int, reason: String): SocketEnd = when {
        code == CLOSE_REVOKED -> SocketEnd.Refused(RefusalReason.Revoked(code.toString()))
        code == CLOSE_ACCESS_CHANGED && socket.authed -> SocketEnd.Dropped(DisconnectReason.AccessChanged)
        else -> SocketEnd.Dropped(DisconnectReason.Closed(code, reason))
    }

    private suspend fun drive(socket: Socket): SocketEnd {
        val outcome = withTimeoutOrNull(timing.handshakeMs) { signIn(socket) }
            ?: return SocketEnd.Dropped(DisconnectReason.HandshakeTimeout).also { log("handshake timed out") }
        return when (outcome) {
            is DeviceSignIn.Outcome.Approved -> goLive(socket, outcome.session.capabilities.write)
            is DeviceSignIn.Outcome.Pending -> SocketEnd.Pending
            is DeviceSignIn.Outcome.Refused -> SocketEnd.Refused(outcome.reason)
            is DeviceSignIn.Outcome.Retry -> SocketEnd.Dropped(outcome.reason)
        }
    }

    private suspend fun signIn(socket: Socket): DeviceSignIn.Outcome {
        socket.opened.await()
        val challenge = withTimeoutOrNull(timing.challengeWaitMs) { socket.challenge.await() }
            ?: return DeviceSignIn.Outcome.Retry(DisconnectReason.ChallengeMissing).also { log("no authChallenge within ${timing.challengeWaitMs}ms") }
        val ready = when (val prepared = channel.signIn.prepare(challenge, AuthCarrier.TerminalWs)) {
            is DeviceSignIn.Prepared.Ready -> prepared
            is DeviceSignIn.Prepared.Refused -> return DeviceSignIn.Outcome.Refused(prepared.reason)
        }
        log("authenticate sent with ${ready.secretKind}")
        return when (val reply = socket.send(TerminalRequestType.Authenticate, TerminalCodec.authenticate(ready.payload)).await()) {
            is TerminalFrame.Ok -> channel.signIn.accepted(
                runCatching { TroupeJson.decodeFromJsonElement(DeviceAuthenticateReply.serializer(), reply.data) }.getOrNull(),
            )
            is TerminalFrame.Err -> {
                log("authenticate refused: ${reply.code}")
                channel.signIn.refused(WsError(WsErrorCode(reply.code), reply.error))
            }
            // The handshake timer bounds the wait; a close is reported by the reader.
            else -> awaitCancellation()
        }
    }

    private suspend fun goLive(socket: Socket, write: Boolean): SocketEnd {
        socket.authed = true
        attempt = 0
        log("signed in write=$write; re-attaching ${attachments.size}")
        _state.value = TerminalLinkState.Live(write)
        live.value = socket
        if (!visible) sendVisibility(socket)
        attachments.values.toList().forEach { attach(socket, it) }
        failJournal { it.isLate() }
        journal.toList().forEach { dispatch(socket, it) }
        awaitCancellation()
    }

    private fun attach(socket: Socket, attachment: Attachment) {
        attachment.resyncing = true
        val payload = AttachPayload(attachment.terminalId, attachment.claim, attachment.lastSeq, attachment.logEpoch)
        val reply = socket.send(TerminalRequestType.Attach, TerminalCodec.payload(AttachPayload.serializer(), payload))
        socket.scope.launch {
            val frame = reply.await() ?: return@launch
            if (attachments[attachment.terminalId] !== attachment) return@launch
            when (frame) {
                is TerminalFrame.Ok -> {
                    socket.attachedIds += attachment.terminalId
                    runCatching { TroupeJson.decodeFromJsonElement(TerminalAttachResult.serializer(), frame.data) }
                        .onSuccess { attachment.sink.attached(it) }
                    attachment.pendingSize?.let { (cols, rows) ->
                        attachment.pendingSize = null
                        sendResize(socket, attachment.terminalId, cols, rows)
                    }
                }
                is TerminalFrame.Err -> {
                    log("attach refused: ${frame.code}")
                    attachments.remove(attachment.terminalId)
                    attachment.sink.lost(frame.code, frame.error)
                }
                else -> Unit
            }
        }
    }

    private fun sendResize(socket: Socket, terminalId: String, cols: Int, rows: Int) {
        if (!socket.write) return
        socket.send(TerminalRequestType.Resize, TerminalCodec.payload(ResizePayload.serializer(), ResizePayload(terminalId, cols, rows)))
    }

    private fun sendVisibility(socket: Socket) {
        socket.send(TerminalRequestType.SetVisibility, TerminalCodec.payload(VisibilityPayload.serializer(), VisibilityPayload(visible)))
    }

    private fun onText(socket: Socket, text: String) {
        val frame = TerminalCodec.decode(text) ?: return
        when (frame) {
            is TerminalFrame.Challenge -> socket.challenge.complete(frame.challenge)
            is TerminalFrame.Ok -> socket.pending.remove(frame.id)?.complete(frame)
            is TerminalFrame.Err -> socket.pending.remove(frame.id)?.complete(frame)
            is TerminalFrame.Replay -> if (socket.authed) onReplay(frame)
            is TerminalFrame.Data -> if (socket.authed) onData(socket, frame)
            is TerminalFrame.Gap -> if (socket.authed) {
                log("terminal ${frame.terminalId} lost output after ${frame.lastSeq}; re-attaching")
                attachments[frame.terminalId]?.let { attach(socket, it) }
            }
            is TerminalFrame.Event -> if (socket.authed) attachments[frame.event.terminalId]?.sink?.event(frame.event)
            TerminalFrame.Ignored -> Unit
        }
    }

    /** Only the chunks past the cursor, or every chunk after a `reset` (Rune `terminal.rs:522-544`). */
    private fun onReplay(frame: TerminalFrame.Replay) {
        val attachment = attachments[frame.terminalId] ?: return
        val floor = if (frame.reset) 0L else attachment.lastSeq
        val fresh = frame.chunks.filter { it.seq > floor }
        val bytes = ByteArray(fresh.sumOf { it.bytes.size })
        var at = 0
        fresh.forEach {
            it.bytes.copyInto(bytes, at)
            at += it.bytes.size
        }
        attachment.logEpoch = frame.logEpoch
        attachment.lastSeq = frame.latestSeq
        attachment.resyncing = false
        attachment.sink.replay(frame.reset, frame.gap, bytes, frame.snapshot)
    }

    /** In-order chunks only; a hole re-attaches from the cursor (Rune `terminal.rs:545-570`). */
    private fun onData(socket: Socket, frame: TerminalFrame.Data) {
        val attachment = attachments[frame.terminalId] ?: return
        if (attachment.resyncing || frame.seq <= attachment.lastSeq) return
        if (frame.seq != attachment.lastSeq + 1) {
            log("terminal ${frame.terminalId} seq ${frame.seq} after ${attachment.lastSeq}; re-attaching")
            attach(socket, attachment)
            return
        }
        attachment.lastSeq = frame.seq
        attachment.sink.data(frame.bytes)
    }

    private fun log(message: String) = ConnectionLog.record(channel.pin.hostId, "$logId $message")

    private class Attachment(val terminalId: String, val claim: String, val sink: AttachSink) {
        var lastSeq: Long = 0
        var logEpoch: String? = null

        /** A re-attach is in flight: data frames wait for its replay. */
        var resyncing: Boolean = false

        /** A resize made while the attachment was down: sent once it is back. */
        var pendingSize: Pair<Int, Int>? = null
    }

    /**
     * A ledgered request; [result] completes with the host's answer, or null when it can never come.
     * [until]: the moment after which it is not sent any more, null for none.
     */
    private class Command(val type: TerminalRequestType, val payload: JsonElement, val commandId: String, val until: Long? = null) {
        val result = CompletableDeferred<TerminalFrame?>()
    }

    private sealed interface SocketInput {
        data object Opened : SocketInput

        data class Text(val text: String) : SocketInput

        data class Closed(val code: Int, val reason: String) : SocketInput

        data class Failed(val reason: DisconnectReason) : SocketInput
    }

    private sealed interface SocketEnd {
        data class Dropped(val reason: DisconnectReason) : SocketEnd

        data object Pending : SocketEnd

        data class Refused(val reason: RefusalReason) : SocketEnd
    }

    /** One socket attempt. Socket threads only feed [inbox]; everything else is confined. */
    private inner class Socket(val scope: CoroutineScope) : SocketListener {
        val inbox = Channel<SocketInput>(Channel.UNLIMITED)
        val opened = CompletableDeferred<Unit>()
        val challenge = CompletableDeferred<AuthChallenge>()
        val end = CompletableDeferred<SocketEnd>()
        val pending = HashMap<String, CompletableDeferred<TerminalFrame?>>()
        val attachedIds = HashSet<String>()
        lateinit var raw: FrameSocket
        var authed = false
        val write: Boolean get() = authed && (_state.value as? TerminalLinkState.Live)?.write == true
        private var closed = false

        override fun onOpen() {
            inbox.trySend(SocketInput.Opened)
        }

        override fun onText(text: String) {
            inbox.trySend(SocketInput.Text(text))
        }

        override fun onClosed(code: Int, reason: String) {
            inbox.trySend(SocketInput.Closed(code, reason))
        }

        override fun onFailure(reason: DisconnectReason) {
            inbox.trySend(SocketInput.Failed(reason))
        }

        /** Writes a request; the deferred completes with its reply, or null when the socket closes first. */
        fun send(type: TerminalRequestType, payload: JsonElement, commandId: String? = null): CompletableDeferred<TerminalFrame?> {
            val deferred = CompletableDeferred<TerminalFrame?>()
            if (closed) {
                deferred.complete(null)
                return deferred
            }
            val id = "t${++requestSeq}"
            pending[id] = deferred
            if (!raw.send(TerminalCodec.request(id, type, payload, commandId))) {
                pending.remove(id)
                deferred.complete(null)
            }
            return deferred
        }

        fun teardown() {
            if (closed) return
            closed = true
            val waiters = pending.values.toList()
            pending.clear()
            waiters.forEach { it.complete(null) }
            inbox.close()
            if (this::raw.isInitialized) raw.close(1000, "")
        }
    }

    companion object {
        /** What a new session keeps above the screen (React `terminal-config.ts`, Rune `SCROLLBACK`). */
        const val DEFAULT_SCROLLBACK: Int = 10_000

        /** As long as a dropped computer may take before the app calls it away. */
        private const val AWAY_AFTER_MS = 30_000L
        private const val UNAUTHORIZED = "UNAUTHORIZED"
        private const val CLOSE_REVOKED = 4001
        private const val CLOSE_ACCESS_CHANGED = 1012
        private val SEQUENCE = atomic(0)

        /**
         * The terminal socket for [connection]'s host: it signs in as the same device and follows
         * the route that connection is connected on, so it never races routes or enrolls itself.
         */
        fun forHost(
            connection: HostConnection,
            dispatcher: CoroutineDispatcher = Dispatchers.Default,
        ): TerminalConnection =
            TerminalConnection(connection.sibling(SocketChannel.TerminalWs), connection.state.followedRoute(), connection.timing, dispatcher)
    }
}

/**
 * The route to follow for a `/ws` connection state: its route once connected, null when it is
 * offline or refused, and no change while it reconnects, so a `/ws` blip leaves an open
 * terminal socket alone. A connection that has not started yet is offline too; that one says
 * nothing, because the app still looks for a way to the computer.
 */
fun Flow<ConnectionState>.followedRoute(): Flow<HostRoute?> =
    dropWhile { it == ConnectionState.Offline }.transform { state ->
        when (state) {
            is ConnectionState.Connected -> emit(state.route)
            ConnectionState.Offline, is ConnectionState.Refused -> emit(null)
            else -> Unit
        }
    }.distinctUntilChanged()

private fun TerminalFrame.Ok.isInProgressReceipt(): Boolean =
    ((data as? JsonObject)?.get("receipt") as? JsonPrimitive)?.content == "in_progress"

private fun randomId(): String {
    val bytes = Random.Default.nextBytes(16)
    return bytes.joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }
}
