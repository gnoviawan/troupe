package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.crypto.Base64Url
import dev.usetroupe.android.core.net.crypto.E2eeClient
import dev.usetroupe.android.core.net.crypto.E2eeFailure
import dev.usetroupe.android.core.net.crypto.E2eeHello
import dev.usetroupe.android.core.net.crypto.E2eeSession
import dev.usetroupe.android.core.net.crypto.P256
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import java.security.interfaces.ECPublicKey
import java.util.Collections
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** The real OkHttp transport against MockWebServer: a direct route and the E2EE relay (connect-relay §4.1-4.2). */
class OkHttpSocketTest {
    private lateinit var server: MockWebServer
    private val host = FakeHost()
    private val signer = SoftwareDeviceSigner.generate()
    private var connection: HostConnection? = null

    @Before
    fun start() {
        server = MockWebServer()
        server.start()
    }

    @After
    fun stop() {
        connection?.let { c ->
            c.stop()
            runBlocking { withTimeout(5_000) { c.state.first { it == ConnectionState.Offline } } }
            c.close()
        }
        server.close()
    }

    /** Plays the host side of `/ws` on a MockWebServer WebSocket. */
    private inner class DirectHost : WebSocketListener() {
        private var conn: FakeHost.Conn? = null

        override fun onOpen(webSocket: WebSocket, response: Response) {
            val c = host.Conn(out = { webSocket.send(it) }, closer = { code, reason -> webSocket.close(code, reason) })
            host.connections += c
            conn = c
            c.onOpen()
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            conn?.onText(text)
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(code, null)
        }
    }

    /**
     * Plays the relay leg plus the host's E2EE half (host `connect_relay.rs:640-669`): a signed
     * `e2ee_hello`, then `e2ee_client`, then sealed frames carrying the plain `/ws` protocol.
     */
    private inner class RelayHost(private val helloKey: SoftwareDeviceSigner = host.identity) : WebSocketListener() {
        val raw: MutableList<String> = Collections.synchronizedList(mutableListOf())
        private val ephemeral = P256.generateKeyPair()
        private val channelId = "chan-42"

        @Volatile private var session: E2eeSession? = null

        @Volatile private var conn: FakeHost.Conn? = null

        @Volatile var socket: WebSocket? = null

        override fun onOpen(webSocket: WebSocket, response: Response) {
            socket = webSocket
            val ephemeralSpki = P256.encodeSpki(ephemeral.public as ECPublicKey)
            val signature = helloKey.sign(E2eeClient.helloTranscript(host.hostId, channelId, ephemeralSpki).encodeToByteArray())
            webSocket.send(
                E2eeHello(1, host.hostId, channelId, host.identity.publicSpki, ephemeralSpki, Base64Url.encode(signature)).toJson(),
            )
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            raw += text
            val current = session
            if (current == null) {
                val frame = Json.parseToJsonElement(text).jsonObject
                val peer = P256.parseSpki(frame["ephemeralSpki"]!!.jsonPrimitive.content)
                val s = E2eeSession.derive(P256.ecdh(ephemeral.private, peer), channelId, E2eeSession.Role.Host)
                session = s
                val c = host.Conn(
                    out = { plain -> synchronized(this) { webSocket.send(s.seal(plain)) } },
                    closer = { code, reason -> webSocket.close(code, reason) },
                )
                host.connections += c
                conn = c
                c.onOpen()
            } else {
                conn?.onText(current.open(text))
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(code, null)
        }

        /** Seals two frames and sends only the second: the client sees a seq gap. */
        fun sendOutOfOrder() {
            val s = session!!
            synchronized(this) {
                s.seal("""{"type":"heartbeat"}""")
                socket!!.send(s.seal("""{"type":"heartbeat"}"""))
            }
        }
    }

    /** A long backoff: no reconnect starts against the empty response queue before teardown. */
    private fun connect(route: HostRoute, timing: WsTiming = WsTiming(backoffBaseMs = 60_000, backoffMaxMs = 60_000)): HostConnection {
        val c = HostConnection(
            pin = host.pin,
            route = route,
            identity = DeviceIdentity(signer, DeviceId("install-1"), "client-1"),
            credentials = RecordingCredentialStore(),
            timing = timing,
            dispatcher = Dispatchers.Default,
        )
        connection = c
        c.start()
        return c
    }

    private fun HostConnection.awaitState(predicate: (ConnectionState) -> Boolean): ConnectionState = runBlocking {
        withTimeout(15_000) { state.first(predicate) }
    }

    @Test
    fun direct_route_authenticates_over_okhttp_without_an_origin_header() {
        server.enqueue(MockResponse.Builder().webSocketUpgrade(DirectHost()).build())
        val url = server.url("/ignored?x=1").toString()
        val c = connect(HostRoute.Direct(url, allowInsecureLan = true))
        val connected = c.awaitState { it is ConnectionState.Connected } as ConnectionState.Connected
        assertTrue(connected.write)

        val upgrade = server.takeRequest(5, TimeUnit.SECONDS)!!
        assertEquals("/ws", upgrade.target)
        assertNull(upgrade.headers["Origin"])
        assertTrue(host.signatureFailures.isEmpty())

        val pong = runBlocking { c.request(WsMethods.Ping, Empty) }
        assertEquals(WsResult.Ok(Empty), pong)
    }

    @Test
    fun insecure_direct_route_is_refused_without_touching_the_network() {
        val url = server.url("/ws").toString()
        val c = connect(HostRoute.Direct(url))
        assertEquals(ConnectionState.Refused(RefusalReason.InsecureRoute), c.awaitState { it is ConnectionState.Refused })
        assertEquals(0, server.requestCount)
    }

    @Test
    fun relay_route_runs_the_pinned_e2ee_handshake_and_carries_ws_encrypted() {
        val relay = RelayHost()
        server.enqueue(MockResponse.Builder().webSocketUpgrade(relay).build())
        val connectUrl = server.url("/").toString()
        val c = connect(HostRoute.Relay(host.hostId, connectUrl, RelayBearer("tcs_session", connectUrl)))
        c.awaitState { it is ConnectionState.Connected }

        val upgrade = server.takeRequest(5, TimeUnit.SECONDS)!!
        assertEquals("/v1/relay/host-fixture/ws", upgrade.target)
        assertEquals("Bearer tcs_session", upgrade.headers["X-Troupe-Connect-Authorization"])

        assertEquals(WsResult.Ok(Empty), runBlocking { c.request(WsMethods.Ping, Empty) })
        val frames = relay.raw.toList()
        assertTrue(frames.first().contains("\"e2ee_client\""))
        assertTrue("every later frame is sealed", frames.drop(1).all { it.startsWith("{\"type\":\"e2ee_msg\"") })
        assertFalse("no plaintext /ws on the wire", frames.any { it.contains("authenticate") || it.contains("ping") || it.contains("cred-0") })
        assertTrue(host.signatureFailures.isEmpty())
        assertEquals("authenticate", host.connections.single().requests.first().type.value)
    }

    @Test
    fun an_out_of_order_relay_frame_closes_the_socket() {
        val relay = RelayHost()
        server.enqueue(MockResponse.Builder().webSocketUpgrade(relay).build())
        val connectUrl = server.url("/").toString()
        val c = connect(HostRoute.Relay(host.hostId, connectUrl))
        c.awaitState { it is ConnectionState.Connected }
        relay.sendOutOfOrder()
        val dropped = c.awaitState { it is ConnectionState.Reconnecting } as ConnectionState.Reconnecting
        assertEquals(DisconnectReason.E2ee(E2eeFailure.OutOfOrder), dropped.reason)
    }

    @Test
    fun a_relay_hello_signed_by_another_key_never_reaches_authenticate() {
        val relay = RelayHost(helloKey = SoftwareDeviceSigner.generate())
        server.enqueue(MockResponse.Builder().webSocketUpgrade(relay).build())
        val connectUrl = server.url("/").toString()
        val c = connect(HostRoute.Relay(host.hostId, connectUrl))
        val dropped = c.awaitState { it is ConnectionState.Reconnecting } as ConnectionState.Reconnecting
        assertEquals(DisconnectReason.E2ee(E2eeFailure.InvalidSignature), dropped.reason)
        assertTrue(host.authPayloads.isEmpty())
        assertTrue(relay.raw.isEmpty())
    }

    @Test
    fun a_refused_upgrade_reports_the_status_and_retry_after() {
        server.enqueue(MockResponse.Builder().code(429).setHeader("Retry-After", "30").build())
        val connectUrl = server.url("/").toString()
        val c = connect(HostRoute.Relay(host.hostId, connectUrl))
        val dropped = c.awaitState { it is ConnectionState.Reconnecting } as ConnectionState.Reconnecting
        assertEquals(DisconnectReason.HttpRefused(429, 30_000), dropped.reason)
        assertTrue(dropped.retryInMs >= 30_000)
    }
}
