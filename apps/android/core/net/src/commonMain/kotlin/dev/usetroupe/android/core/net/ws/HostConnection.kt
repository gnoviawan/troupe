package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthenticatePayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WatchPayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsEventBatch
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsGap
import dev.usetroupe.android.core.model.WsLifecycleSignal
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsRequest
import dev.usetroupe.android.core.model.WsWatchFrame
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.crypto.DeviceAuthTranscript
import dev.usetroupe.android.core.net.crypto.DeviceChallenge
import dev.usetroupe.android.core.net.crypto.HostKeyChangedException
import dev.usetroupe.android.core.net.crypto.P256KeyPair
import dev.usetroupe.android.core.net.crypto.UnsupportedChallengeVersionException
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.core.net.monotonicMillis
import kotlin.concurrent.Volatile
import kotlin.random.Random
import kotlinx.atomicfu.atomic
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.SerializationException

/**
 * One authenticated, self-healing `/ws` connection to one host, over a direct route or the
 * Connect relay. Every piece of state lives on one confined dispatcher; socket threads only
 * post to a channel.
 *
 * Lifecycle of a socket (protocol.md §1.4, §2.2, §4.5; connect-relay §1.3, §4.2-4.4):
 * open (relay: E2EE handshake pinned to [pin]) -> `authChallenge` (2 s) -> signed v2
 * `authenticate` (10 s for all of it) -> approved: re-send watches, resubscribe the priority
 * sessions, report [ConnectionState.Connected], resend the command journal, resubscribe the
 * rest. Pending approval polls `get_auth_status` every second; a terminal refusal or close
 * code `4001` clears trust through [HostCredentialStore]. A drop backs off 0.5 s doubling to
 * 8 s with ±25 % jitter, reset after 20 s up.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class HostConnection(
    val pin: HostPin,
    route: HostRoute,
    private val identity: DeviceIdentity,
    private val credentials: HostCredentialStore,
    private val enrollment: EnrollmentSource = EnrollmentSource.None,
    private val sockets: SocketFactory,
    val timing: WsTiming = WsTiming(),
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val clock: () -> Long = ::monotonicMillis,
    private val random: Random = Random.Default,
    private val relayEphemeral: () -> P256KeyPair? = { null },
    /** Names this connection in [ConnectionLog]: `session` or `probe`. */
    private val logLabel: String = "session",
) {
    private val logId = "$logLabel#${SEQUENCE.incrementAndGet()}"

    /** One secret-free step in [ConnectionLog] (connect-relay §1.3: never a token, key or ciphertext). */
    private fun log(message: String) = ConnectionLog.record(pin.hostId, "$logId $message")

    private val confined = dispatcher.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + confined)

    private val host = object : LinkHost {
        override val timing: WsTiming get() = this@HostConnection.timing

        override fun nowMs(): Long = clock()

        override fun nextRequestId(): String = "a${++requestSeq}"

        override suspend fun call(link: Link, request: WsRequest, budgetMs: Long?): ReplyOutcome =
            link.call(request, budgetMs, backgrounded)

        override fun authedLink(): Link? = authed
    }
    private val journal = CommandJournal(host, scope)
    private val watches = WatchRegistry(host)
    private val sessions = SessionRegistry(host)

    private val _state = MutableStateFlow<ConnectionState>(ConnectionState.Offline)

    /** This host's connection state. */
    val state: StateFlow<ConnectionState> = _state.asStateFlow()

    private val _hostEvents = MutableSharedFlow<WsEvent>(extraBufferCapacity = 256, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Events with no session (`sid: null`): agent- and device-level (`device.*`, agent lifecycle). */
    val hostEvents: SharedFlow<WsEvent> = _hostEvents.asSharedFlow()

    @Volatile
    private var route: HostRoute = route
    private var requestSeq = 0
    private var linkSeq = 0
    private var attempt = 0
    private var runJob: Job? = null
    private var stopped = false
    private var current: Link? = null

    /** The socket that authenticated approved; set before the priority resubscribe. */
    private var authed: Link? = null

    /** [authed] once the priority sessions are resubscribed: what public requests wait for. */
    private val live = MutableStateFlow<Link?>(null)
    private var backgrounded = false
    private var lastExpediteMs = Long.MIN_VALUE / 2
    private val wake = Channel<Unit>(Channel.CONFLATED)

    /** Starts connecting. Idempotent. */
    fun start() {
        scope.launch {
            stopped = false
            if (runJob?.isActive == true) return@launch
            runJob = scope.launch { runLoop() }
        }
    }

    /** Closes the socket and stays [ConnectionState.Offline]; open commands fail `NotConnected`. */
    fun stop() {
        scope.launch { halt() }
    }

    /** [stop], then releases the connection for good. */
    fun close() {
        scope.launch {
            halt()
            scope.cancel()
        }
    }

    private suspend fun halt() {
        stopped = true
        runJob?.cancelAndJoin()
        runJob = null
        _state.value = ConnectionState.Offline
        journal.failAll(RequestFailure.NotConnected)
    }

    /** Use [route] from the next socket on; an open socket is replaced at once. */
    fun switchRoute(route: HostRoute) {
        scope.launch {
            this@HostConnection.route = route
            current?.end?.complete(AttemptEnd.Dropped(DisconnectReason.RouteChanged, reconnectNow = true))
            wake.trySend(Unit)
        }
    }

    /**
     * The app went to the background (`ON_STOP`): `{"type":"background"}` raises the host's idle
     * ceiling to 300 s, and the silence judge pauses (protocol.md §4.6).
     */
    fun background() {
        scope.launch {
            backgrounded = true
            authed?.sendLifecycle(WsLifecycleSignal.Background)
        }
    }

    /**
     * The app came back (`ON_START`): `{"type":"foreground"}`, then a `ping` probe with a 5 s
     * window. Any host frame inside it keeps the socket; otherwise it is replaced (protocol.md §4.6).
     */
    fun foreground() {
        scope.launch {
            backgrounded = false
            val link = authed
            if (link == null) {
                wake.trySend(Unit)
                return@launch
            }
            link.sendLifecycle(WsLifecycleSignal.Foreground)
            probe(link)
        }
    }

    /**
     * A wake signal (app resume, network change): probe a live socket now, or cut the backoff
     * short. At most once a second (`ws-transport-timing.ts:34`; React `ws-transport.ts:3622-3716`).
     */
    fun expedite() {
        scope.launch {
            val now = clock()
            if (now - lastExpediteMs < timing.expediteMinIntervalMs) return@launch
            lastExpediteMs = now
            val link = authed
            if (link != null) probe(link) else wake.trySend(Unit)
        }
    }

    /**
     * The sessions to resubscribe first after a reconnect, in order: the chats on screen
     * (React #1951). Connected is reported once these are back.
     */
    fun setResubscribePriority(sessionIds: List<SessionId>) {
        scope.launch { sessions.setPriority(sessionIds) }
    }

    /**
     * A typed request. Waits for [ConnectionState.Connected] within the same budget (failing
     * `NotConnected` at once when refused or stopped); the default budget is per type
     * (`ws-transport-timing.ts:66-95`). Not journaled: use [command] for a mutating request that
     * must survive a reconnect.
     */
    suspend fun <P, R> request(
        method: WsMethod<P, R>,
        payload: P,
        timeoutMs: Long? = timing.replyBudgetMs(method.type),
    ): WsResult<R> = withContext(confined) {
        val started = clock()
        val link = awaitLive(timeoutMs) ?: return@withContext WsResult.Failed(notLiveFailure())
        val remaining = timeoutMs?.let { (it - (clock() - started)).coerceAtLeast(1) }
        val request = method.request(host.nextRequestId(), payload)
        when (val outcome = link.call(request, remaining, backgrounded)) {
            is ReplyOutcome.Reply -> decode(method, outcome.reply)
            ReplyOutcome.Timeout -> WsResult.Failed(RequestFailure.Timeout)
            ReplyOutcome.Closed -> WsResult.Failed(RequestFailure.Closed)
        }
    }

    /**
     * A journaled request with [commandId]: kept until a terminal answer and re-sent with the
     * same id after a reconnect (protocol.md §4.4). A `{receipt}` answer is a success. The
     * command stays journaled if the caller stops waiting.
     */
    suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> {
        val entry = withContext(confined) {
            journal.submit(method.request(host.nextRequestId(), payload, commandId))
        }
        return when (val outcome = entry.result.await()) {
            is CommandOutcome.Reply -> decode(method, outcome.reply)
            is CommandOutcome.Failed -> WsResult.Failed(outcome.failure)
        }
    }

    /**
     * `send_prompt` with `command_id == turnId` (host `ws/commands.rs:158-190`). The reply comes
     * when the turn ends, or as a receipt for a resend; `prompt_complete` in the session stream
     * stays authoritative (protocol.md §3.7).
     */
    suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> {
        val turnId = requireNotNull(payload.turnId) { "send_prompt needs a client-minted turnId" }
        return command(WsMethods.SendPrompt, payload, CommandId(turnId.value))
    }

    /**
     * Follows a watch: the full state first, then deltas, and fresh full state after every
     * reconnect or out-of-sequence delta (replace, do not merge). Collecting starts the watch;
     * cancelling the last collector sends `unwatch`.
     */
    fun watch(name: WsWatchName, scope: String = ""): Flow<WatchUpdate> = channelFlow {
        val key = WatchPayload(name, scope)
        val inbox = Channel<WatchUpdate>(Channel.UNLIMITED)
        withContext(confined) { watches.register(key, inbox) }
        try {
            for (update in inbox) send(update)
        } finally {
            withContext(NonCancellable + confined) { watches.unregister(key, inbox) }
        }
    }

    /**
     * Subscribes to a session from [cursor] (from the transcript tail: `metadata.logEpoch` and
     * `lastSeq`); `null` = live only. Replaces an earlier subscription to the same session.
     */
    suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor? = null): SessionSubscription =
        withContext(confined) {
            sessions.subscribe(sessionId, cursor) { id, token -> scope.launch { sessions.close(id, token) } }
        }

    // ---- run loop -------------------------------------------------------------------------

    private suspend fun runLoop() {
        while (true) {
            val target = when (val resolved = RouteTargets.resolve(route)) {
                is RouteTarget.Refused -> {
                    log("route ${routeName(route)} not used: ${ConnectionText.refusal(resolved.reason)}")
                    refuse(resolved.reason)
                    return
                }
                is RouteTarget.Socket -> resolved
            }
            _state.value = ConnectionState.Connecting
            log(
                "open ${if (target.relay) "relay" else "direct"} ${target.url}" +
                    (if (target.relay) " connect-session=${if (target.headers.isEmpty()) "no" else "yes"}" else ""),
            )
            when (val end = runAttempt(target)) {
                is AttemptEnd.Refused -> {
                    log("refused: ${ConnectionText.refusal(end.reason)}")
                    refuse(end.reason)
                    return
                }
                is AttemptEnd.Dropped -> {
                    if (end.reconnectNow) {
                        log("reconnecting now: ${ConnectionText.reason(end.reason)}")
                        attempt = 0
                        continue
                    }
                    var delayMs = timing.backoffMs(attempt, random)
                    val retryAfter = (end.reason as? DisconnectReason.HttpRefused)?.retryAfterMs
                    if (retryAfter != null) delayMs = maxOf(delayMs, retryAfter)
                    attempt++
                    log("dropped: ${ConnectionText.reason(end.reason)}; retry $attempt in ${delayMs}ms")
                    _state.value = ConnectionState.Reconnecting(attempt, end.reason, delayMs)
                    while (wake.tryReceive().isSuccess) Unit
                    withTimeoutOrNull(delayMs) { wake.receive() }
                }
            }
        }
    }

    private suspend fun refuse(reason: RefusalReason) {
        if (reason.clearsTrust) credentials.clearTrust(pin.hostId, reason)
        _state.value = ConnectionState.Refused(reason)
        journal.failAll(RequestFailure.NotConnected)
    }

    private suspend fun runAttempt(target: RouteTarget.Socket): AttemptEnd = coroutineScope {
        val link = Link(++linkSeq, this, clock())
        current = link
        try {
            link.socket = if (target.relay) {
                RelayChannel.open(sockets, target.url, target.headers, pin, link.listener, relayEphemeral)
            } else {
                sockets.open(target.url, target.headers, link.listener)
            }
            launch { readLoop(link) }
            launch { link.end.complete(drive(link)) }
            val end = link.end.await()
            if (link.authenticated && clock() - link.authenticatedAtMs >= timing.stableMs) attempt = 0
            end
        } finally {
            teardown(link)
            coroutineContext.cancelChildren()
        }
    }

    private fun teardown(link: Link) {
        link.teardown()
        if (current === link) current = null
        if (authed === link) {
            authed = null
            live.value = null
            sessions.onLinkDown()
            journal.onLinkDown()
        }
    }

    private suspend fun readLoop(link: Link) {
        for (input in link.inbox) {
            when (input) {
                LinkInput.Opened -> {
                    log(if (link.socket is RelayChannel) "relay channel open, e2ee verified" else "socket open")
                    link.opened.complete(Unit)
                }
                is LinkInput.Text -> {
                    link.lastHeardMs = clock()
                    onText(link, input.text)
                }
                is LinkInput.Closed -> {
                    log("closed code=${input.code}${input.reason.takeIf { it.isNotBlank() }?.let { " reason=$it" }.orEmpty()}")
                    link.end.complete(closeOutcome(link, input.code, input.reason))
                    return
                }
                is LinkInput.Failed -> {
                    log("failed: ${ConnectionText.reason(input.reason)}")
                    link.end.complete(AttemptEnd.Dropped(input.reason))
                    return
                }
            }
        }
    }

    /**
     * Close codes (protocol.md §2.2, §4.6; connect-relay §4.4): `4001` revoked: stop and clear
     * trust; `1012` on an authenticated socket: access changed, re-authenticate; everything else
     * (`1001` host going away, relay `1012`/`1013`, `1000`) reconnects with backoff.
     */
    private fun closeOutcome(link: Link, code: Int, reason: String): AttemptEnd = when {
        code == CLOSE_REVOKED -> AttemptEnd.Refused(RefusalReason.Revoked(code.toString()))
        code == CLOSE_ACCESS_CHANGED && link.authenticated -> AttemptEnd.Dropped(DisconnectReason.AccessChanged)
        else -> AttemptEnd.Dropped(DisconnectReason.Closed(code, reason))
    }

    private fun onText(link: Link, text: String) {
        val frame = try {
            WsCodec.decodeServerFrame(text)
        } catch (_: SerializationException) {
            return
        }
        when (frame) {
            is WsReply -> link.onReply(frame)
            is WsEvent -> onEvent(link, frame)
            is WsEventBatch -> frame.events.forEach { onEvent(link, it) }
            is WsGap -> if (link.authenticated) sessions.onGap(link, frame.sid)
            is WsWatchFrame -> if (link.authenticated) watches.onFrame(link, frame)
            else -> Unit
        }
    }

    private fun onEvent(link: Link, event: WsEvent) {
        when {
            event.type == WsEventType.AuthChallenge -> {
                val challenge = runCatching {
                    TroupeJson.decodeFromJsonElement(AuthChallenge.serializer(), event.payload)
                }.getOrNull()
                if (challenge != null) link.challenge.complete(challenge)
            }
            event.type == WsEventType.AuthRequired -> Unit
            !link.authenticated -> Unit
            event.sid != null -> sessions.onEvent(link, event)
            else -> _hostEvents.tryEmit(event)
        }
    }

    // ---- one socket: handshake, approval, live ---------------------------------------------

    private sealed interface Handshake {
        data class Approved(val session: AuthenticatedSession) : Handshake

        data class Pending(val approvalCode: String?) : Handshake

        data class Ended(val end: AttemptEnd) : Handshake
    }

    private suspend fun drive(link: Link): AttemptEnd {
        val handshake = withTimeoutOrNull(timing.handshakeMs) { handshake(link) }
            ?: return AttemptEnd.Dropped(DisconnectReason.HandshakeTimeout).also {
                log("handshake timed out after ${timing.handshakeMs}ms (${if (link.opened.isCompleted) "after open" else "socket never opened"})")
            }
        return when (handshake) {
            is Handshake.Ended -> handshake.end
            is Handshake.Pending -> awaitApproval(link, handshake.approvalCode)
            is Handshake.Approved -> goLive(link, handshake.session)
        }
    }

    private suspend fun handshake(link: Link): Handshake {
        link.opened.await()
        _state.value = ConnectionState.Authenticating
        val challenge = withTimeoutOrNull(timing.challengeWaitMs) { link.challenge.await() }
            ?: return Handshake.Ended(AttemptEnd.Dropped(DisconnectReason.ChallengeMissing)).also {
                log("no authChallenge within ${timing.challengeWaitMs}ms")
            }
        log("authChallenge v${challenge.version} carrier=${challenge.carrier} host=${if (challenge.hostId == pin.hostId) "pinned" else "other"}")
        if (challenge.hostId != pin.hostId) {
            return Handshake.Ended(AttemptEnd.Refused(RefusalReason.HostIdMismatch(challenge.hostId)))
        }
        // A `/ws` challenge is issued for carrier `ws` (`ws/relay/mod.rs:235-255`); anything else is not ours to sign.
        val carrier = AuthCarrier.fromWire(challenge.carrier)?.takeIf { it == AuthCarrier.Ws }
            ?: return Handshake.Ended(AttemptEnd.Refused(RefusalReason.ProtocolMismatch("challenge carrier ${challenge.carrier}")))
        val stored = credentials.credential(pin.hostId)
        val enroll = if (stored == null) enrollment.enrollmentSecret(pin.hostId) else null
        val secret = stored?.credential ?: enroll?.value
            ?: return Handshake.Ended(AttemptEnd.Refused(RefusalReason.NoCredential)).also {
                log("no credential and no enrollment secret")
            }
        val signature = try {
            DeviceAuthTranscript.sign(
                identity.signer,
                DeviceChallenge(challenge.version, challenge.hostId, carrier, challenge.nonce, challenge.publicSpki),
                secret,
                pinnedHostPublicSpki = pin.hostPublicSpki,
            )
        } catch (_: HostKeyChangedException) {
            return Handshake.Ended(AttemptEnd.Refused(RefusalReason.HostKeyChanged))
        } catch (e: UnsupportedChallengeVersionException) {
            return Handshake.Ended(AttemptEnd.Refused(RefusalReason.ProtocolMismatch("challenge version ${e.version}")))
        }
        val payload = DeviceAuthenticatePayload(
            clientInstanceId = identity.clientInstanceId,
            deviceId = stored?.deviceId ?: identity.installId,
            credential = stored?.credential,
            publicSpki = identity.signer.publicSpki,
            signature = signature,
            pairingCode = (enroll as? EnrollmentSecret.PairingCode)?.value,
            connectGrant = (enroll as? EnrollmentSecret.ConnectGrant)?.value,
            name = identity.name,
            platform = identity.platform,
        )
        val secretKind = when {
            stored != null -> "credential"
            enroll is EnrollmentSecret.ConnectGrant -> "connectGrant"
            enroll is EnrollmentSecret.PairingCode -> "pairingCode"
            else -> "none"
        }
        log("authenticate v${payload.version} sent with $secretKind")
        val request = WsMethods.AuthenticateDevice.request(host.nextRequestId(), payload)
        val reply = when (val outcome = link.call(request, null, backgrounded = false)) {
            is ReplyOutcome.Reply -> outcome.reply
            // The handshake timer bounds the wait; Closed is reported by the reader.
            else -> awaitCancellation()
        }
        return when (reply) {
            is WsReply.Err -> when (val refusal = AuthRefusals.classify(reply.error).also { log("authenticate refused: ${reply.error.code.value}") }) {
                is AuthRefusal.Terminal -> Handshake.Ended(AttemptEnd.Refused(refusal.reason))
                is AuthRefusal.Retry -> Handshake.Ended(AttemptEnd.Dropped(DisconnectReason.AuthRetry(refusal.code)))
            }
            is WsReply.Ok -> authenticated(reply)
        }
    }

    private suspend fun authenticated(reply: WsReply.Ok): Handshake {
        val body = runCatching { WsMethods.AuthenticateDevice.decodeReply(reply) }.getOrNull()
            ?: return Handshake.Ended(AttemptEnd.Dropped(DisconnectReason.Transport("malformed authenticate reply")))
        // The authenticated host must still be the pinned one (Rune `ws.rs` pinned-key check).
        if (body.host.id != pin.hostId) {
            return Handshake.Ended(AttemptEnd.Refused(RefusalReason.HostIdMismatch(body.host.id)))
        }
        if (body.host.publicSpki != pin.hostPublicSpki) {
            return Handshake.Ended(AttemptEnd.Refused(RefusalReason.HostKeyChanged))
        }
        log("authenticate ok: approval=${body.device.approval} write=${body.capabilities.write} credential=${if (body.credential != null) "issued" else "kept"}")
        // Issued once: persist it before anything else (connect-relay §1.3).
        body.credential?.let { credentials.saveCredential(pin.hostId, HostCredential(body.device.id, it)) }
        return when (body.device.approval) {
            DeviceApproval.Approved -> Handshake.Approved(
                AuthenticatedSession(
                    host = body.host,
                    device = body.device,
                    capabilities = body.capabilities,
                    historyMode = body.historyMode,
                    runtimePolicy = body.runtimePolicy,
                    routes = body.routes.orEmpty(),
                ),
            )
            DeviceApproval.Pending -> Handshake.Pending(body.approvalCode?.takeIf { it.isNotEmpty() })
            else -> Handshake.Ended(AttemptEnd.Refused(RefusalReason.Rejected("DEVICE_REJECTED")))
        }
    }

    /**
     * Pending approval: poll `get_auth_status` every second on the same socket; on `approved`
     * close and reconnect with the stored credential; stop on `rejected` or a trust-clearing
     * code; anything else keeps polling (connect-relay §1.3; Rune `ws.rs:1105-1150`).
     */
    private suspend fun awaitApproval(link: Link, approvalCode: String?): AttemptEnd {
        _state.value = ConnectionState.PendingApproval(approvalCode)
        while (true) {
            delay(timing.approvalPollMs)
            val request = WsMethods.GetAuthStatus.request(host.nextRequestId(), Empty)
            val reply = when (val outcome = link.call(request, timing.requestMs, backgrounded = false)) {
                is ReplyOutcome.Reply -> outcome.reply
                ReplyOutcome.Timeout -> continue
                ReplyOutcome.Closed -> awaitCancellation()
            }
            when (reply) {
                is WsReply.Ok -> {
                    val status = runCatching { WsMethods.GetAuthStatus.decodeReply(reply) }.getOrNull() ?: continue
                    when (status.approval) {
                        DeviceApproval.Pending -> Unit
                        DeviceApproval.Approved -> return AttemptEnd.Dropped(DisconnectReason.Approved, reconnectNow = true)
                        else -> return AttemptEnd.Refused(RefusalReason.Rejected("DEVICE_REJECTED"))
                    }
                }
                is WsReply.Err -> AuthRefusals.isTerminalForApproval(reply.error)?.let { return AttemptEnd.Refused(it) }
            }
        }
    }

    private suspend fun goLive(link: Link, session: AuthenticatedSession): AttemptEnd {
        link.authenticated = true
        link.authenticatedAtMs = clock()
        link.lastHeardMs = clock()
        authed = link
        if (backgrounded) link.sendLifecycle(WsLifecycleSignal.Background)
        link.scope.launch { keepalive(link) }
        link.scope.launch { watchdog(link) }
        watches.resendAll(link)
        sessions.resubscribe(link, sessions.priorityOrder(journal.unconfirmedPromptSessions()))
        log("connected")
        _state.value = ConnectionState.Connected(route, session.capabilities.write, session)
        live.value = link
        journal.resendAll(link)
        if (!sessions.backgroundPass(link)) return AttemptEnd.Dropped(DisconnectReason.ResubscribeStalled)
        awaitCancellation()
    }

    /** Application `ping` every 30 s while foreground (protocol.md §1.6). */
    private suspend fun keepalive(link: Link) {
        while (true) {
            delay(timing.pingEveryMs)
            if (!backgrounded) firePing(link)
        }
    }

    /** No host frame for 25 s while foreground starts a 5 s probe (`liveness.ts:111-116`). */
    private suspend fun watchdog(link: Link) {
        while (true) {
            val wait = link.lastHeardMs + timing.silenceMs - clock()
            if (wait > 0) {
                delay(wait)
                continue
            }
            if (backgrounded) {
                delay(timing.silenceMs)
                continue
            }
            probe(link)
        }
    }

    /** Sends a `ping`; any host frame inside the probe window keeps the socket, otherwise it is replaced. */
    private suspend fun probe(link: Link) {
        val sentAt = clock()
        firePing(link)
        delay(timing.probeMs)
        if (link.lastHeardMs < sentAt) link.end.complete(AttemptEnd.Dropped(DisconnectReason.Silent))
    }

    private fun firePing(link: Link) {
        link.scope.launch { link.call(WsMethods.Ping.request(host.nextRequestId(), Empty), timing.probeMs, backgrounded) }
    }

    // ---- helpers ----------------------------------------------------------------------------

    private suspend fun awaitLive(budgetMs: Long?): Link? {
        live.value?.let { return it }
        val waited = withTimeoutOrNull(budgetMs ?: Long.MAX_VALUE) {
            combine(live, _state) { link, state -> if (link != null) LiveOrStop.Live(link) else if (state.isTerminal) LiveOrStop.Stop else null }
                .first { it != null }
        }
        return (waited as? LiveOrStop.Live)?.link
    }

    private fun notLiveFailure(): RequestFailure =
        if (_state.value.isTerminal) RequestFailure.NotConnected else RequestFailure.Timeout

    private val ConnectionState.isTerminal: Boolean
        get() = this is ConnectionState.Refused || stopped

    private sealed interface LiveOrStop {
        data class Live(val link: Link) : LiveOrStop

        data object Stop : LiveOrStop
    }

    private fun <P, R> decode(method: WsMethod<P, R>, reply: WsReply): WsResult<R> = when (reply) {
        is WsReply.Ok -> runCatching { method.decodeReply(reply) }
            .fold({ WsResult.Ok(it, reply.visibleAt) }, { WsResult.Failed(RequestFailure.Malformed) })
        is WsReply.Err -> WsResult.Err(reply.error)
    }

    private companion object {
        private val SEQUENCE = atomic(0)

        fun routeName(route: HostRoute): String = when (route) {
            is HostRoute.Direct -> route.url
            is HostRoute.Relay -> "relay ${route.connectUrl}"
        }

        /** Device revoked: stop, do not retry (`reader.rs:53-80`, `devices.rs` `device_wake_close`). */
        const val CLOSE_REVOKED = 4001

        /** Device access changed: reconnect and re-authenticate (`DEVICE_ACCESS_CHANGED_CLOSE_CODE`). */
        const val CLOSE_ACCESS_CHANGED = 1012
    }
}
