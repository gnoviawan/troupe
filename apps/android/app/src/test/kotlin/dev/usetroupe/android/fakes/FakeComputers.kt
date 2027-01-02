package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.session.ForegroundSignal
import dev.usetroupe.android.core.data.session.HostConnectionFactory
import dev.usetroupe.android.core.data.session.HostDirectory
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.JournaledCommand
import dev.usetroupe.android.core.data.session.NetworkMonitor
import dev.usetroupe.android.core.data.session.SessionStore
import dev.usetroupe.android.core.data.session.StoredCursor
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.FrameSocket
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.core.net.ws.SocketListener
import kotlin.random.Random
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * A real [HostSessionManager] to computers that sign the phone in and answer nothing else, on the
 * test's clock. The frames are those of `SessionFakes.kt` in `:core:data`.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class FakeComputers(private val test: TestScope, vararg ids: String) {
    private inner class Socket(val hostId: String, val listener: SocketListener) : FrameSocket {
        var open = true

        fun push(frame: String) = later { listener.onText(frame) }

        fun later(event: () -> Unit) {
            test.launch { if (open) event() }
        }

        override fun send(text: String): Boolean {
            if (!open) return false
            val frame = TroupeJson.parseToJsonElement(text).jsonObject
            val id = frame["id"]?.jsonPrimitive?.content ?: return true
            when (frame["type"]?.jsonPrimitive?.content) {
                "authenticate" -> push(
                    """{"id":"$id","ok":true,"payload":{"version":2,"host":{"id":"$hostId","displayName":"$hostId",""" +
                        """"publicSpki":"${key.publicSpki}","generation":1},"device":{"id":"device","approval":"approved",""" +
                        """"access":"full-control"},"capabilities":{"write":true,"hostLocal":false},"protocolVersion":7}}""",
                )
                "ping" -> push("""{"id":"$id","ok":true,"payload":{}}""")
                else -> push("""{"id":"$id","ok":false,"err":{"code":"UNSUPPORTED","message":"not here"}}""")
            }
            return true
        }

        override fun close(code: Int, reason: String) {
            open = false
        }
    }

    private val key = SoftwareDeviceSigner.generate()
    private val reachable = ids.toMutableSet()
    private val sockets = mutableListOf<Socket>()
    private val dispatcher = StandardTestDispatcher(test.testScheduler)

    /** Whether the app is on screen. */
    val onScreen = MutableStateFlow(true)

    val manager = HostSessionManager(
        directory = object : HostDirectory {
            override suspend fun host(hostId: String): SavedHost =
                Fixtures.host(hostId, hostId, relay = false).copy(pinnedPublicSpki = key.publicSpki)

            override suspend fun recordLastGoodRoute(hostId: String, networkKey: String, routeUrl: String) = Unit
        },
        credentials = object : HostCredentialStore {
            override suspend fun credential(hostId: String) = HostCredential(DeviceId("device"), "credential")

            override suspend fun saveCredential(hostId: String, credential: HostCredential) = Unit

            override suspend fun clearTrust(hostId: String, reason: RefusalReason) = Unit
        },
        store = NoStore,
        connections = HostConnectionFactory { pin, route, credentials, enrollment ->
            HostConnection(
                pin = pin,
                route = route,
                identity = DeviceIdentity(key, DeviceId("install"), "client", name = "Phone"),
                credentials = credentials,
                enrollment = enrollment,
                sockets = SocketFactory { _, _, listener -> connect(pin.hostId, listener) },
                dispatcher = dispatcher,
                clock = { test.testScheduler.currentTime },
                random = Random(7),
            )
        },
        foreground = object : ForegroundSignal {
            override val foreground = onScreen
        },
        networks = object : NetworkMonitor {
            override val network = MutableStateFlow<String?>("wifi")
        },
        dispatcher = dispatcher,
        clock = { test.testScheduler.currentTime },
    )

    private fun connect(hostId: String, listener: SocketListener): FrameSocket {
        val socket = Socket(hostId, listener)
        if (hostId !in reachable) {
            socket.later { listener.onFailure(DisconnectReason.Transport("unreachable")) }
            return socket
        }
        sockets += socket
        socket.later(listener::onOpen)
        socket.push("""{"sid":null,"seq":0,"type":"auth_required","payload":{}}""")
        socket.push(
            """{"sid":null,"seq":0,"type":"authChallenge","payload":{"version":2,"hostId":"$hostId",""" +
                """"publicSpki":"${key.publicSpki}","nonce":"bm9uY2Utbm9uY2Utbm9uY2Utbm9uY2Utbm9uY2U","expiresAt":30000,"carrier":"ws"}}""",
        )
        return socket
    }

    /** [hostId] is gone: its sockets break and no new one opens. */
    fun cutOff(hostId: String) {
        reachable -= hostId
        sockets.filter { it.open && it.hostId == hostId }.forEach {
            it.later {
                it.open = false
                it.listener.onClosed(1006, "")
            }
        }
    }

    private object NoStore : SessionStore {
        override suspend fun cursor(hostId: String, sessionId: String): StoredCursor? = null

        override suspend fun saveCursor(cursor: StoredCursor) = Unit

        override suspend fun deleteCursor(hostId: String, sessionId: String) = Unit

        override suspend fun journal(hostId: String): List<JournaledCommand> = emptyList()

        override suspend fun addCommand(command: JournaledCommand) = Unit

        override suspend fun removeCommand(hostId: String, commandId: String) = Unit

        override suspend fun pruneCommands(beforeMs: Long) = Unit

        override suspend fun clearJournal(hostId: String) = Unit
    }
}
