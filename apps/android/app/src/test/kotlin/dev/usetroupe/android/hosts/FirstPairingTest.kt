package dev.usetroupe.android.hosts

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import dev.usetroupe.android.connect.ClientConnectGateway
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.ForegroundSignal
import dev.usetroupe.android.core.data.session.HostConnectionFactory
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.NetworkMonitor
import dev.usetroupe.android.core.data.session.RepositoryHostCredentialStore
import dev.usetroupe.android.core.data.session.RoomSessionStore
import dev.usetroupe.android.core.data.session.asHostDirectory
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.connect.ConnectClient
import dev.usetroupe.android.core.net.connect.ConnectRoute
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.connect.OkHttpTransport
import dev.usetroupe.android.core.net.crypto.DeviceSigner
import dev.usetroupe.android.core.net.crypto.HostFingerprint
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.FrameSocket
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.OkHttpSocketFactory
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.core.net.ws.SocketListener
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.NoSnapshots
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.AppSessions
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.PendingEnrollments
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.MainDispatcherRule
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * A fresh install and its first pairing link, over the app's own database, session manager and
 * start ("open the first saved computer"). The pairing is held where it asks for the time, so the
 * app always wakes in the worst moment: the computer is saved, its pairing code is not there yet.
 * The sockets come last, so what they still have to close is still open.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class FirstPairingTest {
    @get:Rule
    val main = MainDispatcherRule(StandardTestDispatcher())

    @get:Rule
    val folder = TemporaryFolder()

    /** The connection's own thread. */
    private val sockets = TestCoroutineScheduler()
    private val io = CoroutineScope(Dispatchers.IO + SupervisorJob())
    private val appScope by lazy { CoroutineScope(main.dispatcher + SupervisorJob()) }
    private val phone by lazy { Phone() }

    @After
    fun tearDown() {
        phone.manager.close()
        settle()
        appScope.cancel()
        io.cancel()
        phone.db.close()
    }

    @Test
    fun theComputerIsNotOpenedBeforeItsPairingCodeIsThere() {
        val pairing = phone.pairUntilSaved()
        assertEquals("sockets opened while the pairing still holds the code", 0, phone.host.opened)

        phone.finish(pairing)
        assertEquals(1, phone.host.opened)
        assertEquals(listOf("ABCD-1234"), phone.host.codes)
    }

    @Test
    fun aFreshInstallPairsAndConnects() {
        val pairing = phone.pairUntilSaved()
        assertEquals(OpenHostResult.Started, phone.finish(pairing))

        assertEquals(true, (phone.sessions.links.value[HOST] as? LinkState.Connected)?.write)
        assertEquals(HOST, phone.sessions.activeHostId.value)
        assertEquals(listOf("ABCD-1234"), phone.host.codes)
    }

    @Test
    fun leavingAComputerEndsItsNotificationsAndKeepsIt() {
        val pairing = phone.pairUntilSaved()
        phone.finish(pairing)
        runBlocking { phone.controller.leave(HOST) }
        assertEquals(listOf(HOST), phone.left)
        assertEquals(listOf(HOST), phone.controller.hosts.value?.map { it.hostId })
    }

    @Test
    fun aNewCodeIsNotSpentByTheRefusalFromBeforeIt() {
        phone.finish(phone.pairUntilSaved())
        phone.openWithoutACode()
        assertEquals(LinkState.NeedsPairing(rejected = false), phone.sessions.links.value[OTHER])

        // The first computer stops before the other one can, and says so while its socket still closes.
        phone.manager.stop(HOST)
        phone.pairAgain("WXYZ-5678")
        waitFor { phone.sessions.links.value[OTHER] is LinkState.Connected }

        assertEquals(listOf("WXYZ-5678"), phone.other.codes)
        assertEquals(true, (phone.sessions.links.value[OTHER] as? LinkState.Connected)?.write)
    }

    /** Runs what is due on the main thread, and gives the database's own threads the time to answer. */
    private fun runMain(rounds: Int, done: () -> Boolean = { false }): Boolean {
        repeat(rounds) {
            main.dispatcher.scheduler.runCurrent()
            if (done()) return true
            Thread.sleep(10)
        }
        return false
    }

    /** The app goes as far as it can before the sockets do anything, as on a phone that opens its first one. */
    private fun settle() {
        runMain(30)
        sockets.runCurrent()
        runMain(1)
    }

    private fun waitFor(done: () -> Boolean) {
        repeat(100) {
            if (runMain(5, done)) return
            sockets.runCurrent()
        }
    }

    private inner class Phone {
        val host = PairingHost(HOST, appScope)
        val other = PairingHost(OTHER, appScope).apply { answers.complete(Unit) }
        val db = TroupeDb.inMemory(RuntimeEnvironment.getApplication())
        private val keys = SoftwareHostKeys()
        private val repository = HostRepository(db, PlainCipher, keys)
        private val credentials = RepositoryHostCredentialStore(repository, db, keys, DeviceId("install-1"))
        private val time = HeldTime()
        private val enrollments = PendingEnrollments(time::now)
        private val http = ChallengeHttp(host.challenge)

        val manager = HostSessionManager(
            directory = repository.asHostDirectory(),
            credentials = credentials,
            store = RoomSessionStore(db),
            connections = HostConnectionFactory { pin, route, store, enrollment ->
                HostConnection(
                    pin = pin,
                    route = route,
                    identity = DeviceIdentity(keys.signer(pin.hostId), DeviceId("install-1"), "client-1", name = "Pixel 9"),
                    credentials = store,
                    enrollment = enrollment,
                    sockets = if (pin.hostId == OTHER) other else host,
                    dispatcher = StandardTestDispatcher(this@FirstPairingTest.sockets),
                )
            },
            foreground = object : ForegroundSignal {
                override val foreground = MutableStateFlow(true)
            },
            networks = object : NetworkMonitor {
                override val network = MutableStateFlow<String?>("net-1")
            },
            enrollment = enrollments,
            allowCleartextDirect = MutableStateFlow(true),
            dispatcher = main.dispatcher,
        )

        val sessions = AppSessions(manager, cacheFor = { null }, snapshots = NoSnapshots, scope = appScope)

        /** Computers whose notifications were ended. */
        val left = mutableListOf<String>()

        val controller = HostsController(
            repository = repository,
            credentials = credentials,
            sessions = ConnectSessionStore(PreferenceDataStoreFactory.create(scope = io) { folder.root.resolve("connect.preferences_pb") }, PlainCipher),
            gateway = ClientConnectGateway(ConnectClient(http = OkHttpTransport(http))),
            enrollments = enrollments,
            manager = manager,
            hostKeys = keys,
            http = OkHttpTransport(http),
            sockets = OkHttpSocketFactory(http),
            scope = appScope,
            beforeRemove = { left += it },
        )

        init {
            HostsViewModel(controller, sessions, FakeSignIn(), InMemoryLastPlaceStore())
            settle()
        }

        /** The pairing as far as the saved computer, and then everything else the app does with it. */
        fun pairUntilSaved(): Deferred<OpenHostResult> {
            val link = AddHostInput.PairingLink("http://10.0.2.2:8188/", "ABCD-1234", HOST, HostFingerprint.of(host.spki))
            val pairing = io.async { controller.pair(link) }
            waitFor { time.asked || pairing.isCompleted }
            check(time.asked) { "the pairing never came as far as its code" }
            waitFor { controller.hosts.value.orEmpty().isNotEmpty() }
            settle()
            return pairing
        }

        /** The rest of the pairing in one go, as on the main thread of a phone, and then the app and the sockets. */
        fun finish(pairing: Deferred<OpenHostResult>): OpenHostResult {
            time.goOn()
            val result = runBlocking { withTimeout(5_000) { pairing.await() } }
            settle()
            host.answers.complete(Unit)
            waitFor { sessions.links.value[HOST] is LinkState.Connected }
            return result
        }

        /** A second computer, saved and started with nothing to sign in with. */
        fun openWithoutACode() {
            runBlocking { repository.saveHost(OTHER, "Attic", other.spki, routes = listOf(ConnectRoute(OTHER_URL, ConnectRouteKind.LAN))) }
            manager.start(OTHER)
            waitFor { sessions.links.value[OTHER] is LinkState.NeedsPairing }
        }

        /** The whole pairing, before the main thread runs anything it asks for. */
        fun pairAgain(code: String) = runBlocking {
            controller.pair(AddHostInput.PairingLink(OTHER_URL, code, OTHER, HostFingerprint.of(other.spki)))
        }
    }

    /**
     * The time as the kept pairing codes ask for it. The first to ask is a pairing that saved its
     * computer and is about to keep its code: it waits here until the test lets it go on.
     */
    private class HeldTime {
        private val released = CountDownLatch(1)

        @Volatile
        var asked = false
            private set

        fun now(): Long {
            asked = true
            check(released.await(10, TimeUnit.SECONDS)) { "nobody let the pairing go on" }
            return System.currentTimeMillis()
        }

        fun goOn() = released.countDown()
    }

    /** A computer: its sockets open once [answers] completes, and a pairing code gets a credential. */
    private class PairingHost(private val id: String, private val scope: CoroutineScope) : SocketFactory {
        val spki = SoftwareDeviceSigner.generate().publicSpki
        val challenge = """{"sid":null,"seq":0,"type":"authChallenge","payload":{"version":2,"hostId":"$id","publicSpki":"$spki",""" +
            """"nonce":"bm9uY2Utbm9uY2Utbm9uY2Utbm9uY2Utbm9uY2U","expiresAt":30000,"carrier":"ws"}}"""
        val answers = CompletableDeferred<Unit>()
        var opened = 0
        val codes = mutableListOf<String?>()

        override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
            opened++
            var closed = false
            fun later(block: suspend () -> Unit) = scope.launch { block() }
            later {
                answers.await()
                if (closed) return@later
                listener.onOpen()
                listener.onText(challenge)
            }
            return object : FrameSocket {
                override fun send(text: String): Boolean {
                    val request = Json.parseToJsonElement(text).jsonObject
                    if (request["type"]?.jsonPrimitive?.content != "authenticate") return !closed
                    codes += request.getValue("payload").jsonObject["pairingCode"]?.jsonPrimitive?.content
                    val reply = """{"id":${request["id"]},"ok":true,"payload":{"version":2,""" +
                        """"host":{"id":"$id","displayName":"Studio","publicSpki":"$spki","generation":1},""" +
                        """"device":{"id":"device-1","approval":"approved","access":"full-control"},"credential":"cred-1",""" +
                        """"capabilities":{"write":true,"hostLocal":false},"protocolVersion":7}}"""
                    later { if (!closed) listener.onText(reply) }
                    return !closed
                }

                override fun close(code: Int, reason: String) {
                    closed = true
                }
            }
        }
    }

    /** The one socket the key probe opens: it hears the host's challenge at once. */
    private class ChallengeHttp(private val challenge: String) : OkHttpClient() {
        override fun newWebSocket(request: Request, listener: WebSocketListener): WebSocket {
            val socket = object : WebSocket {
                override fun request() = request

                override fun queueSize() = 0L

                override fun send(text: String) = true

                override fun send(bytes: ByteString) = true

                override fun close(code: Int, reason: String?) = true

                override fun cancel() = Unit
            }
            listener.onMessage(socket, challenge)
            return socket
        }
    }

    private class SoftwareHostKeys : HostKeyManager {
        private val signers = mutableMapOf<String, DeviceSigner>()

        override fun signer(hostId: String): DeviceSigner = signers.getOrPut(hostId) { SoftwareDeviceSigner.generate() }

        override fun delete(hostId: String) {
            signers -= hostId
        }

        override fun contains(hostId: String): Boolean = hostId in signers
    }

    private object PlainCipher : SecretCipher {
        override fun seal(plaintext: ByteArray): ByteArray = plaintext

        override fun open(sealed: ByteArray): ByteArray = sealed
    }

    private companion object {
        const val HOST = "host-a"
        const val OTHER = "host-b"
        const val OTHER_URL = "http://10.0.2.3:8188"
    }
}
