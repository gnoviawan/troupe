package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.ConnectionState
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.HostPin
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.WsResult
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Knobs of [HostSessionManager]; production keeps the defaults. */
data class SessionManagerConfig(
    val race: RaceTiming = RaceTiming(),
    /** While a host keeps failing, re-race its routes at most this often (on top of its own backoff). */
    val reraceIntervalMs: Long = 30_000,
    /** Foreground or a network change re-races a host that is not connected at most this often. */
    val wakeReraceIntervalMs: Long = 2_000,
    /** Plain `http://` LAN and tailnet routes (connect-relay §4.6 "Open caveats"; Rune allows them). */
    val allowCleartextDirect: Boolean = true,
    /** A streaming chat's cursor is written at most this often. */
    val cursorWriteIntervalMs: Long = 1_000,
    /** Journaled commands older than this are dropped on restore (`command-journal.ts:31-35`). */
    val journalRetentionMs: Long = 600_000,
    /** How often a healthy standby direct route is re-checked against the switch policy. */
    val standbyCheckMs: Long = 1_000,
)

/** The final answer to a journaled command, including one re-sent after a restart. */
data class CommandSettled(val hostId: String, val commandId: CommandId, val type: String, val result: WsResult<*>)

/**
 * Owns one live [HostConnection] per started host and keeps it connected without the user.
 *
 * - **Route choice.** A start, a drop, a network change or a return to the foreground races the
 *   host's routes ([RoutePlanner], [RouteRacer]: last good route for this network, then LAN and
 *   tailnet, then tunnel < custom < relay 250 ms later, at most 3 probes of 3 s, the winner
 *   authenticated as the pinned host id and key). The session socket then uses the winner
 *   ([HostConnection.switchRoute]) and the winner is recorded as this network's hint. A
 *   healthy session moves to a direct route only through [RouteSwitchPolicy].
 * - **Self-healing.** A transient drop shows [HostStatus.Reconnecting] and heals through the
 *   socket's backoff plus a re-race; only a refusal surfaces [HostStatus.NeedsPairing] or
 *   [HostStatus.Refused]. A device without a credential is never raced: its one-time secret
 *   goes to one route.
 * - **Lifecycle.** [ForegroundSignal] drives `background()`/`foreground()`; [NetworkMonitor]
 *   drives `expedite()` and a re-race.
 * - **Persistence.** Chat cursors and unanswered commands live in [SessionStore]. On start the
 *   journal is re-sent with the original command ids, so a prompt sent just before the process
 *   died runs once.
 *
 * Every mutable field lives on one confined dispatcher.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class HostSessionManager(
    private val directory: HostDirectory,
    private val credentials: HostCredentialStore,
    private val store: SessionStore,
    private val connections: HostConnectionFactory,
    private val foreground: ForegroundSignal,
    private val networks: NetworkMonitor,
    private val enrollment: EnrollmentSource = EnrollmentSource.None,
    private val relayBearer: suspend () -> RelayBearer? = { null },
    private val config: SessionManagerConfig = SessionManagerConfig(),
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val clock: () -> Long = { System.nanoTime() / 1_000_000 },
    private val wallClock: () -> Long = System::currentTimeMillis,
) {
    private val confined = dispatcher.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + confined)

    private val hosts = LinkedHashMap<String, Host>()
    private val liveConnections = ConcurrentHashMap<String, HostConnection>()

    private val _states = MutableStateFlow<Map<String, HostSessionState>>(emptyMap())

    /** Every started (or once started) host's state, keyed by host id. */
    val states: StateFlow<Map<String, HostSessionState>> = _states.asStateFlow()

    private val _activeHostId = MutableStateFlow<String?>(null)

    /** The host the UI is showing. */
    val activeHostId: StateFlow<String?> = _activeHostId.asStateFlow()

    private val _settled = MutableSharedFlow<CommandSettled>(extraBufferCapacity = 64)

    /** Final answers of journaled commands, re-sent ones included: reconcile optimistic UI here. */
    val settledCommands: SharedFlow<CommandSettled> = _settled.asSharedFlow()

    init {
        scope.launch {
            foreground.foreground.drop(1).distinctUntilChanged().collect { visible ->
                if (visible) onForeground() else onBackground()
            }
        }
        scope.launch {
            networks.network.drop(1).distinctUntilChanged().collect { network ->
                if (network != null) onNetworkChanged()
            }
        }
    }

    // ---- public API -----------------------------------------------------------------------

    /**
     * Starts keeping [hostId] connected. Idempotent: a started host is only expedited.
     * [preferredRouteUrl] picks the route for a device that is not enrolled yet (its one-time
     * secret is never raced); an enrolled device ignores it and races.
     */
    fun start(hostId: String, preferredRouteUrl: String? = null) {
        scope.launch { startHost(hostId, preferredRouteUrl) }
    }

    /** Stops the host's socket; its state goes [HostStatus.Offline]. Unanswered commands stay journaled. */
    fun stop(hostId: String) {
        scope.launch { hosts[hostId]?.let { stopHost(it) } }
    }

    /** Makes [hostId] the shown host and starts it; `null` clears the selection. Other hosts keep running. */
    fun selectHost(hostId: String?) {
        _activeHostId.value = hostId
        if (hostId != null) start(hostId)
    }

    /** Stops [hostId] and forgets it, for a removed host. Its journal and cursors are dropped by the row cascade. */
    fun forget(hostId: String) {
        scope.launch {
            val host = hosts.remove(hostId) ?: return@launch
            stopHost(host)
            host.stateJob?.cancel()
            host.connection.close()
            liveConnections.remove(hostId)
            _states.update { it - hostId }
            if (_activeHostId.value == hostId) _activeHostId.value = null
        }
    }

    /**
     * The chats on screen for [hostId], first first: resubscribed before anything else after a
     * reconnect (protocol.md §4.5; React #1951). Kept across restarts of the host.
     */
    fun setVisibleChats(hostId: String, sessionIds: List<SessionId>) {
        scope.launch {
            val host = hosts[hostId] ?: return@launch
            host.priority = sessionIds
            host.connection.setResubscribePriority(sessionIds)
        }
    }

    /**
     * The host's live connection for requests and watches. The same object for the life of the
     * host in this manager: a route change replaces its socket, not the connection.
     */
    fun connection(hostId: String): HostConnection? = liveConnections[hostId]

    /**
     * Subscribes to a chat from its persisted cursor (live only when none is stored) and keeps
     * the cursor persisted. Fails when the host was never started.
     */
    suspend fun subscribe(hostId: String, sessionId: SessionId): ChatSubscription {
        val host = withContext(confined) { hosts[hostId] } ?: error("host $hostId is not started")
        val stored = store.cursor(hostId, sessionId.value)
        val cursor = stored?.let { SessionCursor(logEpoch = it.logEpoch, lastSeq = it.lastSeq) }
        val subscription = host.connection.subscribe(sessionId, cursor)
        lateinit var chat: ChatSubscription
        val writer = scope.launch {
            subscription.cursor.conflate().collect { value ->
                saveCursor(hostId, sessionId, value)
                delay(config.cursorWriteIntervalMs)
            }
        }
        chat = ChatSubscription(hostId, subscription) {
            writer.cancel()
            subscription.close()
            scope.launch {
                host.chats.remove(chat)
                saveCursor(hostId, sessionId, subscription.cursor.value)
            }
        }
        withContext(confined) { host.chats += chat }
        return chat
    }

    /**
     * A mutating request with [commandId], journaled in [SessionStore] until the host answers,
     * and re-sent with the same id after a reconnect or a process restart (protocol.md §4.4).
     * The wait continues in the manager if the caller stops waiting.
     */
    suspend fun <P, R> command(hostId: String, method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> {
        val host = withContext(confined) { hosts[hostId] } ?: return WsResult.Failed(RequestFailure.NotConnected)
        val json = TroupeJson.encodeToString(method.payloadSerializer, payload)
        store.addCommand(
            JournaledCommand(hostId, commandId.value, method.type.value, json, sessionIdOf(json), wallClock()),
        )
        return scope.async { runCommand(host, method, payload, commandId) }.await()
    }

    /** `send_prompt` with `command_id == turnId` (host `ws/commands.rs:158-190`), journaled. */
    suspend fun sendPrompt(hostId: String, payload: SendPromptPayload): WsResult<SendPromptReply> {
        val turnId = requireNotNull(payload.turnId) { "send_prompt needs a client-minted turnId" }
        return command(hostId, WsMethods.SendPrompt, payload, CommandId(turnId.value))
    }

    /**
     * Releases everything. Unanswered commands stay journaled for the next process; the last
     * cursors are written first.
     */
    fun close() {
        scope.launch {
            withContext(NonCancellable) { flushCursors() }
            hosts.values.forEach {
                it.racing?.cancel()
                it.standby?.cancel()
                it.connection.close()
            }
            scope.cancel()
        }
    }

    // ---- hosts ----------------------------------------------------------------------------

    private inner class Host(val hostId: String, val pin: HostPin, val connection: HostConnection) {
        var running = false
        var enrolled = false
        var route: StoredRoute? = null
        var everConnected = false
        var attempt = 0
        var lastReason: DisconnectReason? = null

        /** A route refused this host (wrong host, invalid route): re-racing before giving up. */
        var rerouting = false

        /** The host has no usable route at all. */
        var noRoute = false
        var racing: Job? = null

        /** When the last race started or ended, whichever is later. */
        var lastRaceAt = Long.MIN_VALUE / 2
        var lastRerouteAt = Long.MIN_VALUE / 2
        var standby: Job? = null
        var stateJob: Job? = null
        val policy = RouteSwitchPolicy()
        var priority: List<SessionId> = emptyList()
        val chats = mutableListOf<ChatSubscription>()
    }

    private suspend fun startHost(hostId: String, preferredRouteUrl: String?) {
        val host = hosts[hostId] ?: createHost(hostId) ?: return
        if (host.running) {
            host.connection.expedite()
            return
        }
        host.running = true
        host.noRoute = false
        host.enrolled = credentials.credential(hostId) != null
        host.connection.setResubscribePriority(host.priority)
        publish(host)
        if (host.enrolled) {
            race(host, RaceTrigger.Start)
            return
        }
        // A one-time secret (pairing code, Connect grant) goes to one route, never raced
        // (connect-relay §3.2 "Which secret a probe may send").
        val plan = plan(host) ?: return
        val preferred = preferredRouteUrl?.let(RoutePlanner::normalizeUrl)
        switchTo(host, plan.firstOrNull { it.route.url == preferred }?.route ?: plan.first().route)
    }

    private suspend fun createHost(hostId: String): Host? {
        val saved = directory.host(hostId)
        if (saved == null) {
            DataLog.warn("cannot start unknown host $hostId")
            return null
        }
        val pin = try {
            HostPin(saved.hostId, saved.pinnedPublicSpki)
        } catch (e: IllegalArgumentException) {
            DataLog.warn("host $hostId has no usable pin", e)
            return null
        }
        val first = RoutePlanner.plan(saved.routes, hintFor(saved.lastRouteByNetwork)).firstOrNull()?.route
        val initialRoute = first?.toHostRoute(hostId, relayBearer(), config.allowCleartextDirect)
            ?: HostRoute.Direct(saved.routes.firstOrNull()?.url.orEmpty())
        val connection = connections.create(pin, initialRoute, credentials, enrollment)
        val host = Host(hostId, pin, connection)
        host.route = first
        hosts[hostId] = host
        liveConnections[hostId] = connection
        if (!foreground.foreground.value) connection.background()
        host.stateJob = scope.launch { connection.state.collect { onConnectionState(host, it) } }
        restoreJournal(host)
        return host
    }

    private fun stopHost(host: Host) {
        host.running = false
        host.racing?.cancel()
        host.standby?.cancel()
        host.rerouting = false
        host.connection.stop()
        scope.launch { flushCursors(host) }
        publish(host)
    }

    private suspend fun onConnectionState(host: Host, state: ConnectionState) {
        when (state) {
            is ConnectionState.Connected -> {
                host.everConnected = true
                host.enrolled = true
                host.attempt = 0
                host.lastReason = null
                host.rerouting = false
                host.route?.let { route ->
                    host.policy.noteHealthy(route.url, clock())
                    networks.network.value?.let { network ->
                        runCatching { directory.recordLastGoodRoute(host.hostId, network, route.url) }
                            .onFailure { DataLog.warn("could not record the route hint for ${host.hostId}", it) }
                    }
                }
                (credentials as? RepositoryHostCredentialStore)?.let { store ->
                    runCatching { store.recordAccess(host.hostId, state.session.device.access) }
                }
            }
            is ConnectionState.Reconnecting -> {
                host.attempt = state.attempt
                host.lastReason = state.reason
                host.route?.let { host.policy.noteUnhealthy(it.url) }
                // The first drop after a good spell re-races at once; a host that keeps failing
                // re-races on a slower clock while the socket backs off on its own.
                val sinceRace = clock() - host.lastRaceAt
                val due = (state.attempt == 1 && sinceRace >= config.wakeReraceIntervalMs) ||
                    sinceRace >= config.reraceIntervalMs
                if (host.running && host.enrolled && due) race(host, RaceTrigger.Drop)
            }
            is ConnectionState.Refused -> {
                val reason = state.reason
                if (reason.clearsTrust) {
                    host.enrolled = false
                    runCatching { store.clearJournal(host.hostId) }
                }
                val rerouteDue = clock() - host.lastRerouteAt >= config.reraceIntervalMs
                if (host.running && host.enrolled && reason.isRouteSpecific && !host.rerouting && rerouteDue) {
                    host.rerouting = true
                    host.lastRerouteAt = clock()
                    host.route?.let { host.policy.noteUnhealthy(it.url) }
                    race(host, RaceTrigger.RouteRefused)
                }
            }
            else -> Unit
        }
        publish(host)
    }

    private fun onForeground() {
        hosts.values.filter { it.running }.forEach { host ->
            host.connection.foreground()
            if (host.connection.state.value !is ConnectionState.Connected) wake(host)
        }
    }

    private suspend fun onBackground() {
        hosts.values.filter { it.running }.forEach { it.connection.background() }
        flushCursors()
    }

    private fun onNetworkChanged() {
        hosts.values.filter { it.running }.forEach { host ->
            host.connection.expedite()
            // The old network's hint no longer applies and its socket may be dead.
            if (host.enrolled) race(host, RaceTrigger.Network)
        }
    }

    private fun wake(host: Host) {
        if (!host.enrolled || clock() - host.lastRaceAt < config.wakeReraceIntervalMs) {
            host.connection.expedite()
            return
        }
        race(host, RaceTrigger.Wake)
    }

    // ---- racing ---------------------------------------------------------------------------

    private enum class RaceTrigger { Start, Drop, Network, Wake, RouteRefused }

    private fun race(host: Host, trigger: RaceTrigger) {
        if (host.racing?.isActive == true) {
            // A network change makes an older race's hint and probes stale; anything else joins it.
            if (trigger != RaceTrigger.Network) return
            host.racing?.cancel()
        }
        host.lastRaceAt = clock()
        host.racing = scope.launch {
            val plan = plan(host) ?: return@launch
            val bearer = relayBearer()
            val probe = ConnectionProbe(connections, host.pin, credentials) {
                it.toHostRoute(host.hostId, bearer, config.allowCleartextDirect)
            }
            val racer = RouteRacer(probe, close = { it.close() }, timing = config.race)
            when (val result = racer.race(host.pin, plan)) {
                is RaceResult.Won -> {
                    // The probe proved the route; the session socket signs in on it next.
                    result.connection.close()
                    applyWinner(host, result.route)
                }
                is RaceResult.NoRoute -> onNoRoute(host, plan, result.failures)
            }
            host.rerouting = false
            host.lastRaceAt = clock()
            publish(host)
        }
    }

    /** The race plan for [host] on the current network, or null (and [HostStatus.Refused]) with no usable route. */
    private suspend fun plan(host: Host): List<RouteCandidate>? {
        val saved = directory.host(host.hostId)
        val plan = saved?.let { RoutePlanner.plan(it.routes, hintFor(it.lastRouteByNetwork)) }.orEmpty()
        if (plan.isEmpty()) {
            host.noRoute = true
            publish(host)
            return null
        }
        host.noRoute = false
        return plan
    }

    private fun hintFor(hints: Map<String, String>): String? = networks.network.value?.let { hints[it] }

    private fun applyWinner(host: Host, winner: StoredRoute) {
        if (!host.running) return
        val current = host.route
        val state = host.connection.state.value
        val healthy = state is ConnectionState.Connected || state is ConnectionState.PendingApproval
        when {
            !healthy -> switchTo(host, winner)
            current == null -> switchTo(host, winner)
            current.url == winner.url -> Unit
            host.policy.shouldSwitch(current, winner, currentFailed = false, now = clock()) -> {
                host.policy.noteVoluntarySwitch(clock())
                switchTo(host, winner)
            }
            winner.isDirect && current.isFallback -> watchStandby(host, winner)
        }
    }

    /**
     * No route authenticated. A refusal is handed to the session socket on the refusing route,
     * so the one trust path (clear trust, needs pairing, refused) runs there. An unreachable
     * host keeps the session socket backing off on its current route until the next re-race.
     */
    private fun onNoRoute(host: Host, plan: List<RouteCandidate>, failures: List<RouteFailure>) {
        val refusals = failures.filter { it.reason is RouteFailure.Reason.Refused }
        val trustRefusal = refusals.firstOrNull { (it.reason as RouteFailure.Reason.Refused).reason.clearsTrust }
        val hostRefusal = refusals.firstOrNull { !(it.reason as RouteFailure.Reason.Refused).reason.isRouteSpecific }
        val target = trustRefusal ?: hostRefusal
        if (target != null) {
            switchTo(host, target.route)
            return
        }
        val state = host.connection.state.value
        if (state is ConnectionState.Offline || (state is ConnectionState.Refused && !host.rerouting)) {
            switchTo(host, host.route ?: plan.first().route)
        }
    }

    /** Points the session socket at [route] and (re)starts it. */
    private fun switchTo(host: Host, route: StoredRoute) {
        if (!host.running) return
        val same = host.route?.url == route.url
        val state = host.connection.state.value
        host.route = route
        host.standby?.cancel()
        when {
            same && state is ConnectionState.Reconnecting -> host.connection.expedite()
            same && (state is ConnectionState.Connecting || state is ConnectionState.Authenticating) -> Unit
            else -> {
                scope.launch {
                    val bearer = relayBearer()
                    host.connection.switchRoute(route.toHostRoute(host.hostId, bearer, config.allowCleartextDirect))
                    host.connection.start()
                }
            }
        }
        publish(host)
    }

    /**
     * A direct route answered while a fallback carries the session: keep a probe signed in on it
     * and move once it has been healthy for the standby window and the dwell allows
     * (`ws-transport.ts` standby monitor; connect-relay §3.2 step 8).
     */
    private fun watchStandby(host: Host, candidate: StoredRoute) {
        if (host.standby?.isActive == true) return
        host.standby = scope.launch {
            val probe = ConnectionProbe(connections, host.pin, credentials) {
                it.toHostRoute(host.hostId, null, config.allowCleartextDirect)
            }
            val outcome = withTimeoutOrNull(config.race.probeTimeoutMs) { probe.probe(candidate) }
            val connection = (outcome as? ProbeOutcome.Authenticated)?.takeIf { !it.pending }?.connection
            if (connection == null) {
                host.policy.noteUnhealthy(candidate.url)
                (outcome as? ProbeOutcome.Authenticated)?.connection?.close()
                return@launch
            }
            try {
                host.policy.noteHealthy(candidate.url, clock())
                while (true) {
                    delay(config.standbyCheckMs)
                    if (connection.state.value !is ConnectionState.Connected) {
                        host.policy.noteUnhealthy(candidate.url)
                        return@launch
                    }
                    val current = host.route ?: return@launch
                    if (!host.running || host.connection.state.value !is ConnectionState.Connected) return@launch
                    if (current.url == candidate.url) return@launch
                    if (host.policy.shouldSwitch(current, candidate, currentFailed = false, now = clock())) {
                        host.policy.noteVoluntarySwitch(clock())
                        host.standby = null
                        connection.close()
                        switchTo(host, candidate)
                        return@launch
                    }
                }
            } finally {
                connection.close()
            }
        }
    }

    // ---- journal and cursors ----------------------------------------------------------------

    private suspend fun <P, R> runCommand(host: Host, method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> {
        val result = host.connection.command(method, payload, commandId)
        settle(host.hostId, commandId, method.type.value, result)
        return result
    }

    /**
     * A host answer, a malformed reply, a timeout after the retry ladder or an expiry is final:
     * the row goes. `NotConnected` (stopped, refused, closing) and `Closed` keep it for the next
     * start; trust clearing drops the whole journal.
     */
    private suspend fun settle(hostId: String, commandId: CommandId, type: String, result: WsResult<*>) {
        val final = result !is WsResult.Failed ||
            (result.failure != RequestFailure.NotConnected && result.failure != RequestFailure.Closed)
        if (final) {
            runCatching { store.removeCommand(hostId, commandId.value) }
                .onFailure { DataLog.warn("could not settle journaled command on $hostId", it) }
        }
        _settled.tryEmit(CommandSettled(hostId, commandId, type, result))
    }

    /** Re-sends the host's persisted journal with the original command ids, oldest first. */
    private suspend fun restoreJournal(host: Host) {
        val entries = try {
            store.pruneCommands(wallClock() - config.journalRetentionMs)
            store.journal(host.hostId)
        } catch (e: Exception) {
            DataLog.warn("could not read the command journal of ${host.hostId}", e)
            return
        }
        for (entry in entries) {
            val method = JOURNALED[entry.type]
            val payload = method?.let { decodePayload(it, entry.payloadJson) }
            if (method == null || payload == null) {
                runCatching { store.removeCommand(host.hostId, entry.commandId) }
                continue
            }
            @Suppress("UNCHECKED_CAST")
            val typed = method as WsMethod<Any?, Any?>
            scope.launch { runCommand(host, typed, payload, CommandId(entry.commandId)) }
        }
    }

    private fun decodePayload(method: WsMethod<*, *>, json: String): Any? = try {
        TroupeJson.decodeFromString(method.payloadSerializer, json)
    } catch (e: Exception) {
        DataLog.warn("dropping an unreadable journaled ${method.type}", e)
        null
    }

    private suspend fun saveCursor(hostId: String, sessionId: SessionId, cursor: SessionCursor) {
        // Without an epoch the seq cannot be checked on resume (`ws-transport.ts:994-1003`).
        val epoch = cursor.logEpoch ?: return
        runCatching { store.saveCursor(StoredCursor(hostId, sessionId.value, epoch, cursor.lastSeq)) }
            .onFailure { DataLog.warn("could not persist a chat cursor on $hostId", it) }
    }

    private suspend fun flushCursors(only: Host? = null) {
        val targets = only?.let(::listOf) ?: hosts.values.toList()
        for (host in targets) {
            for (chat in host.chats.toList()) saveCursor(host.hostId, chat.sessionId, chat.cursor.value)
        }
    }

    // ---- state ----------------------------------------------------------------------------

    private fun publish(host: Host) {
        val connection = host.connection.state.value
        val state = HostSessionState(
            hostId = host.hostId,
            status = statusOf(host, connection),
            route = host.route,
            write = (connection as? ConnectionState.Connected)?.write ?: false,
            approvalCode = (connection as? ConnectionState.PendingApproval)?.approvalCode,
        )
        _states.update { it + (host.hostId to state) }
    }

    private fun statusOf(host: Host, connection: ConnectionState): HostStatus {
        if (!host.running) return HostStatus.Offline
        if (host.noRoute) return HostStatus.Refused(RefusalReason.InvalidRoute(""))
        val retrying = host.everConnected || host.attempt > 0
        return when (connection) {
            ConnectionState.Offline, ConnectionState.Connecting, ConnectionState.Authenticating ->
                if (retrying) HostStatus.Reconnecting(host.attempt, host.lastReason) else HostStatus.Connecting
            is ConnectionState.Reconnecting -> HostStatus.Reconnecting(connection.attempt, connection.reason)
            is ConnectionState.Connected -> HostStatus.Connected(connection.session)
            is ConnectionState.PendingApproval -> HostStatus.PendingApproval(connection.approvalCode)
            is ConnectionState.Refused -> when {
                connection.reason.clearsTrust || connection.reason == RefusalReason.NoCredential ->
                    HostStatus.NeedsPairing(connection.reason)
                host.rerouting -> HostStatus.Reconnecting(host.attempt, host.lastReason)
                else -> HostStatus.Refused(connection.reason)
            }
        }
    }

    private companion object {
        /** Requests whose journal entries can be re-sent after a restart: the ledgered mutations (protocol.md §4.4). */
        val JOURNALED: Map<String, WsMethod<*, *>> = listOf(
            WsMethods.SendPrompt,
            WsMethods.RespondPermission,
            WsMethods.CancelPrompt,
            WsMethods.CreateSession,
            WsMethods.SpawnAgent,
            WsMethods.LoadSession,
            WsMethods.ResumeSession,
            WsMethods.SetModel,
            WsMethods.SetMode,
            WsMethods.SetConfigOption,
        ).associateBy { it.type.value }

        fun sessionIdOf(json: String): String? =
            ((TroupeJson.parseToJsonElement(json) as? JsonObject)?.get("sessionId") as? JsonPrimitive)
                ?.takeIf { it.isString }?.content
    }
}

/** A refusal that belongs to one route, not to the host: another route may still work. */
internal val RefusalReason.isRouteSpecific: Boolean
    get() = this is RefusalReason.HostIdMismatch || this is RefusalReason.InvalidRoute || this == RefusalReason.InsecureRoute
