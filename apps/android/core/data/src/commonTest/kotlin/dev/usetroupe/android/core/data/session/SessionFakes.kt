package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.testing.synchronizedList
import dev.usetroupe.android.core.data.testing.synchronizedMap
import dev.usetroupe.android.core.data.testing.synchronizedSet
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsRequest
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.FrameSocket
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.core.net.ws.SocketListener
import dev.usetroupe.android.core.net.ws.WsTiming
import kotlin.random.Random
import kotlin.concurrent.Volatile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull

/**
 * A scripted Troupe host for the session tests. Frame shapes follow the contract fixtures in
 * `crates/troupe-protocol/fixtures` (`ws-event.json` `auth_required`, `handwritten.json`
 * `auth_challenge`, `ws-reply.json` `authenticate.device` / `subscribe`), with ids substituted,
 * as the `:core:net` socket tests do. The device signature is not checked here: the socket
 * tests own that; these tests own route choice, lifecycle and persistence.
 */
internal class FakeHost(val hostId: String = "host-a", val identity: SoftwareDeviceSigner = SoftwareDeviceSigner.generate()) {
    val spki: String get() = identity.publicSpki

    val connections: MutableList<Conn> = synchronizedList(mutableListOf())

    /** `authenticate` refusal code, or null to accept. */
    @Volatile var refuseAuth: String? = null

    @Volatile var write = true

    val logEpoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2"

    /** Per-session durable log: event JSON by seq. */
    val logs: MutableMap<String, MutableList<Pair<Long, String>>> = synchronizedMap(mutableMapOf())

    val handlers: MutableMap<String, (Conn, WsRequest) -> Unit> = synchronizedMap(mutableMapOf())

    fun requests(type: String): List<WsRequest> =
        connections.toList().flatMap { c -> c.requests.toList().filter { it.type.value == type } }

    /** The connection carrying the session: the newest one still open. */
    fun sessionConn(): Conn = connections.toList().last { !it.closed }

    fun head(sessionId: String): Long = logs[sessionId]?.maxOfOrNull { it.first } ?: 0

    inner class Conn(private val out: (String) -> Unit, private val closer: (Int, String) -> Unit) {
        val requests: MutableList<WsRequest> = synchronizedList(mutableListOf())
        val lifecycle: MutableList<String> = synchronizedList(mutableListOf())

        @Volatile var closed = false

        fun push(json: String) {
            if (!closed) out(json)
        }

        fun ok(id: String, payload: String) = push("""{"id":"$id","ok":true,"payload":$payload}""")

        fun err(id: String, code: String) = push("""{"id":"$id","ok":false,"err":{"code":"$code","message":"$code"}}""")

        /** The host closes the socket. */
        fun close(code: Int, reason: String = "") {
            if (closed) return
            closed = true
            closer(code, reason)
        }

        fun onOpen() {
            push("""{"sid":null,"seq":0,"type":"auth_required","payload":{}}""")
            push(
                """{"sid":null,"seq":0,"type":"authChallenge","payload":{"version":2,"hostId":"$hostId",""" +
                    """"publicSpki":"$spki","nonce":"bm9uY2Utbm9uY2Utbm9uY2Utbm9uY2Utbm9uY2U","expiresAt":30000,"carrier":"ws"}}""",
            )
        }

        fun onText(text: String) {
            val obj = TroupeJson.parseToJsonElement(text).jsonObject
            if ("id" !in obj) {
                lifecycle += obj["type"]!!.jsonPrimitive.content
                return
            }
            val request = WsCodec.decodeRequest(obj)
            requests += request
            val handler = handlers[request.type.value] ?: defaults[request.type.value]
            handler?.invoke(this, request)
        }
    }

    private val defaults: Map<String, (Conn, WsRequest) -> Unit> = mapOf(
        "authenticate" to { c, r -> authenticate(c, r) },
        "ping" to { c, r -> c.ok(r.id, "{}") },
        "subscribe" to { c, r -> subscribe(c, r) },
        // A turn still running: `send_prompt` answers when it ends (protocol.md §3.7).
        "send_prompt" to { _, _ -> },
    )

    private fun authenticate(c: Conn, r: WsRequest) {
        refuseAuth?.let {
            c.err(r.id, it)
            return
        }
        val deviceId = r.payload.jsonObject["deviceId"]?.jsonPrimitive?.content ?: "device-approved"
        // Fixture `ws-reply.json` `authenticate.device`, host id and key substituted.
        c.ok(
            r.id,
            """{"version":2,"host":{"id":"$hostId","displayName":"Fixture host","publicSpki":"$spki","generation":1},""" +
                """"device":{"id":"$deviceId","approval":"approved","access":"full-control"},""" +
                """"capabilities":{"write":$write,"hostLocal":false},"protocolVersion":7}""",
        )
    }

    private fun subscribe(c: Conn, r: WsRequest) {
        val payload = r.payload.jsonObject
        val sid = payload["sessionId"]!!.jsonPrimitive.content
        val lastSeq = (payload["lastSeq"] as? JsonPrimitive)?.longOrNull
        if (lastSeq != null) {
            logs[sid].orEmpty().filter { it.first > lastSeq }.sortedBy { it.first }.forEach { c.push(it.second) }
        }
        // Fixture `ws-reply.json` `subscribe`.
        c.ok(
            r.id,
            """{"sessionId":"$sid","replayed":0,"logEpoch":"$logEpoch","headSeq":${head(sid)},""" +
                """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}""",
        )
    }

    companion object {
        const val AGENT = "e57cf051-ca37-42f1-ba67-7be8bfeb93c0"

        /** Fixture `ws-event.json` `message_chunk`. */
        fun chunk(sid: String, seq: Long) =
            """{"sid":"$sid","seq":$seq,"type":"message_chunk","payload":{"agentId":"$AGENT","sessionId":"$sid",""" +
                """"role":"agent","content":{"type":"text","text":"chunk-$seq"}}}"""
    }
}

/**
 * Sockets by URL: each socket URL reaches a [FakeHost], or nothing (the open fails as a
 * transport error, like a LAN address off the home network). Frames in both directions are
 * delivered through [scope], so ordering is FIFO and time is virtual.
 */
internal class FakeNetwork(private val scope: CoroutineScope) : SocketFactory {
    val reachable: MutableMap<String, FakeHost> = synchronizedMap(mutableMapOf())
    val opened: MutableList<String> = synchronizedList(mutableListOf())

    /** URLs whose open never completes: no upgrade, no failure (a slow or black-holed path). */
    val silent: MutableSet<String> = synchronizedSet(mutableSetOf())

    override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
        opened += url
        if (url in silent) {
            return object : FrameSocket {
                override fun send(text: String) = false

                override fun close(code: Int, reason: String) = Unit
            }
        }
        val host = reachable[url]
        if (host == null) {
            scope.launch { listener.onFailure(DisconnectReason.Transport("unreachable $url")) }
            return object : FrameSocket {
                override fun send(text: String) = false

                override fun close(code: Int, reason: String) = Unit
            }
        }
        var clientClosed = false
        val conn = host.Conn(
            out = { text -> scope.launch { if (!clientClosed) listener.onText(text) } },
            closer = { code, reason -> scope.launch { if (!clientClosed) listener.onClosed(code, reason) } },
        )
        host.connections += conn
        scope.launch {
            listener.onOpen()
            conn.onOpen()
        }
        return object : FrameSocket {
            override fun send(text: String): Boolean {
                if (clientClosed || conn.closed) return false
                conn.onText(text)
                return true
            }

            override fun close(code: Int, reason: String) {
                clientClosed = true
                conn.closed = true
            }
        }
    }
}

/** A trust store in memory that records what the session layer does with it. */
internal class MemoryCredentialStore(initial: HostCredential? = HostCredential(DeviceId("device-approved"), "cred-0")) :
    HostCredentialStore {
    @Volatile var stored: HostCredential? = initial
    val cleared: MutableList<RefusalReason> = synchronizedList(mutableListOf())

    override suspend fun credential(hostId: String): HostCredential? = stored

    override suspend fun saveCredential(hostId: String, credential: HostCredential) {
        stored = credential
    }

    override suspend fun clearTrust(hostId: String, reason: RefusalReason) {
        cleared += reason
        stored = null
    }
}

/** Saved hosts in memory; network hints recorded the way [dev.usetroupe.android.core.data.host.HostRepository] keeps them. */
internal class FakeDirectory : HostDirectory {
    val hosts: MutableMap<String, SavedHost> = synchronizedMap(mutableMapOf())

    /** A real read suspends; a test that races two starts sets this above zero. */
    var readDelayMs = 0L

    override suspend fun host(hostId: String): SavedHost? {
        if (readDelayMs > 0) delay(readDelayMs)
        return hosts[hostId]
    }

    override suspend fun recordLastGoodRoute(hostId: String, networkKey: String, routeUrl: String) {
        val host = hosts[hostId] ?: return
        hosts[hostId] = host.copy(lastRouteByNetwork = host.lastRouteByNetwork - networkKey + (networkKey to routeUrl))
    }

    fun hint(hostId: String, networkKey: String): String? = hosts[hostId]?.lastRouteByNetwork?.get(networkKey)
}

/** A [SessionStore] in memory. One instance shared by two managers stands for the disk across a restart. */
internal class MemorySessionStore : SessionStore {
    val cursors: MutableMap<Pair<String, String>, StoredCursor> = synchronizedMap(mutableMapOf())
    val commands: MutableMap<Pair<String, String>, JournaledCommand> = synchronizedMap(linkedMapOf())

    /** Nothing can be written any more. */
    @Volatile var full = false

    /** The journal cannot be read. */
    @Volatile var damaged = false

    override suspend fun cursor(hostId: String, sessionId: String): StoredCursor? = cursors[hostId to sessionId]

    override suspend fun saveCursor(cursor: StoredCursor) {
        cursors[cursor.hostId to cursor.sessionId] = cursor
    }

    override suspend fun deleteCursor(hostId: String, sessionId: String) {
        cursors.remove(hostId to sessionId)
    }

    override suspend fun journal(hostId: String): List<JournaledCommand> = if (damaged) error("the database is damaged") else
        commands.values.filter { it.hostId == hostId }.sortedBy { it.createdAtMs }

    override suspend fun addCommand(command: JournaledCommand) {
        if (full) error("the disk is full")
        commands[command.hostId to command.commandId] = command
    }

    override suspend fun removeCommand(hostId: String, commandId: String) {
        commands.remove(hostId to commandId)
    }

    override suspend fun pruneCommands(beforeMs: Long) {
        commands.values.removeAll { it.createdAtMs < beforeMs }
    }

    override suspend fun clearJournal(hostId: String) {
        commands.values.removeAll { it.hostId == hostId }
    }
}

internal class TestForeground(initial: Boolean = true) : ForegroundSignal {
    override val foreground = MutableStateFlow(initial)
}

internal class TestNetwork(initial: String? = "net-1") : NetworkMonitor {
    override val network = MutableStateFlow(initial)
}

/**
 * A [HostSessionManager] over real [HostConnection]s to [FakeHost]s, all on one virtual clock.
 * [directory], [credentials] and [store] outlive a manager so a second one can stand for the
 * next process.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class SessionWorld(val test: TestScope) {
    val host = FakeHost()
    val net = FakeNetwork(test)
    val directory = FakeDirectory()
    val credentials = MemoryCredentialStore()
    val store = MemorySessionStore()
    val foreground = TestForeground()
    val network = TestNetwork()
    private val dispatcher = StandardTestDispatcher(test.testScheduler)
    private val signer = SoftwareDeviceSigner.generate()

    /** Host sessions the manager built. A route probe wraps [credentials], so it is not counted. */
    @Volatile var sessionsMade = 0

    val factory = HostConnectionFactory { pin, route, credentials, enrollment ->
        if (credentials === this@SessionWorld.credentials) sessionsMade++
        HostConnection(
            pin = pin,
            route = route,
            identity = DeviceIdentity(signer, DeviceId("install-1"), "client-1", name = "Pixel 8"),
            credentials = credentials,
            enrollment = enrollment,
            sockets = net,
            timing = WsTiming(),
            dispatcher = dispatcher,
            clock = { test.testScheduler.currentTime },
            random = Random(7),
        )
    }

    fun saveHost(vararg routes: StoredRoute, hints: Map<String, String> = emptyMap()) {
        directory.hosts[host.hostId] = SavedHost(
            hostId = host.hostId,
            name = "Studio",
            pinnedPublicSpki = host.spki,
            fingerprint = "",
            e2eeOnly = false,
            routes = routes.toList(),
            lastRouteByNetwork = hints,
            addedAt = 0,
            lastSeenAt = 0,
            archived = false,
        )
    }

    /** Makes [route] reach [host] (or nothing). */
    fun reach(route: StoredRoute, target: FakeHost? = host) {
        val socket = socketUrl(route)
        if (target == null) net.reachable.remove(socket) else net.reachable[socket] = target
    }

    /** Plain `http://` LAN is opt-in in production; these tests opt in unless they say otherwise. */
    fun manager(
        config: SessionManagerConfig = SessionManagerConfig(),
        enrollment: EnrollmentSource = EnrollmentSource.None,
        allowCleartext: StateFlow<Boolean> = MutableStateFlow(true),
        relayBearer: suspend () -> RelayBearer? = { null },
    ): HostSessionManager = HostSessionManager(
        directory = directory,
        credentials = credentials,
        store = store,
        connections = factory,
        foreground = foreground,
        networks = network,
        enrollment = enrollment,
        relayBearer = relayBearer,
        allowCleartextDirect = allowCleartext,
        config = config,
        dispatcher = dispatcher,
        clock = { test.testScheduler.currentTime },
        wallClock = { WALL_START + test.testScheduler.currentTime },
    )

    /** Every status [manager] publishes for the host, in order, without duplicates. */
    fun record(manager: HostSessionManager): MutableList<HostStatus> {
        val seen = synchronizedList(mutableListOf<HostStatus>())
        test.backgroundScope.launch(UnconfinedTestDispatcher(test.testScheduler)) {
            manager.states.collect { states ->
                val status = states[host.hostId]?.status ?: return@collect
                if (seen.lastOrNull() != status) seen += status
            }
        }
        return seen
    }

    /** Advances virtual time and runs what became due. Never `advanceUntilIdle`: keepalive loops forever. */
    fun settle(ms: Long = 50) {
        test.advanceTimeBy(ms)
        test.runCurrent()
    }

    fun state(manager: HostSessionManager): HostSessionState =
        checkNotNull(manager.states.value[host.hostId]) { "no state for ${host.hostId}" }

    companion object {
        const val WALL_START = 1_700_000_000_000L

        val LAN = StoredRoute(url = "http://192.168.1.5:7681", kind = ConnectRouteKind.LAN)
        val TUNNEL = StoredRoute(url = "https://studio.example.dev", kind = ConnectRouteKind.TUNNEL)
        val CUSTOM = StoredRoute(url = "https://studio.custom.example", kind = ConnectRouteKind.CUSTOM)

        /** The Connect origin, as `/v1/fleet` lists it for every host (`infra/connect/src/app.ts`). */
        val RELAY = StoredRoute(url = "https://connect.example.dev", kind = ConnectRouteKind.RELAY)

        /**
         * `ws(s)://<authority>/ws` for a direct route; `wss://<connect>/v1/relay/<host>/ws` for
         * the relay, as `RouteTargets` builds them.
         */
        fun socketUrl(route: StoredRoute, hostId: String = "host-a"): String =
            if (route.kind == ConnectRouteKind.RELAY) {
                route.url.replaceFirst("https://", "wss://") + "/v1/relay/$hostId/ws"
            } else {
                route.url.replaceFirst("https://", "wss://").replaceFirst("http://", "ws://") + "/ws"
            }
    }
}
