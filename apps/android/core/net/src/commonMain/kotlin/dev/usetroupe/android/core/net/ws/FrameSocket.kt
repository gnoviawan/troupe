package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.crypto.E2eeClient
import dev.usetroupe.android.core.net.crypto.E2eeException
import dev.usetroupe.android.core.net.crypto.E2eeSession
import dev.usetroupe.android.core.net.crypto.P256KeyPair
import dev.usetroupe.android.core.net.crypto.RelayFraming
import dev.usetroupe.android.core.net.crypto.RelayPlaintext
import dev.usetroupe.android.core.net.log.ConnectionLog
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized

/** One open text-frame socket. Implementations are thread-safe. */
interface FrameSocket {
    /** Queues [text]; false when the socket is closing or closed. */
    fun send(text: String): Boolean

    fun close(code: Int, reason: String)
}

/**
 * Socket callbacks. Exactly one of [onClosed] / [onFailure] ends a socket; callers ignore
 * anything after it.
 */
interface SocketListener {
    /** The channel can carry `/ws` frames (for a relay, after the E2EE handshake). */
    fun onOpen()

    fun onText(text: String)

    fun onClosed(code: Int, reason: String)

    fun onFailure(reason: DisconnectReason)
}

/**
 * Opens text-frame WebSockets: the platform transport behind every route. [OkHttpSocketFactory]
 * on Android, [NsUrlSessionSocketFactory] on iOS, an in-memory host in tests.
 */
fun interface SocketFactory {
    fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket
}

/**
 * Opens [target] through [factory]: a relay target inside the E2EE channel pinned to [pin], a
 * direct target as is. [listener] sees `onOpen` only once the channel can carry frames.
 */
fun openRouteSocket(
    factory: SocketFactory,
    target: RouteTarget.Socket,
    pin: HostPin,
    listener: SocketListener,
    relayEphemeral: () -> P256KeyPair? = { null },
): FrameSocket =
    if (target.relay) {
        RelayChannel.open(factory, target.url, target.headers, pin, listener, relayEphemeral)
    } else {
        factory.open(target.url, target.headers, listener)
    }

/**
 * Why a socket ended without a close frame: an upgrade the server answered with a status other
 * than 101 (and its `Retry-After` seconds), or a transport error described by [message].
 */
internal fun upgradeFailure(status: Int?, retryAfterHeader: String?, message: String): DisconnectReason =
    if (status != null && status != 101) {
        DisconnectReason.HttpRefused(status, retryAfterHeader?.trim()?.toLongOrNull()?.let { it * 1_000 })
    } else {
        DisconnectReason.Transport(message)
    }

/**
 * The client half of the relay's E2EE channel around a raw socket (connect-relay §4.2): the
 * first host frame is the signed `e2ee_hello`, checked against [pin]; the client answers
 * `e2ee_client`, then every frame both ways is sealed. Any [E2eeException] closes the socket
 * (C1 report follow-up). Upstream sees plain `/ws` text, so the rest of the client does not
 * know which route it runs on.
 */
internal class RelayChannel(
    private val pin: HostPin,
    private val upstream: SocketListener,
    private val ephemeral: () -> P256KeyPair? = { null },
) : SocketListener, FrameSocket {
    private val lock = SynchronizedObject()
    private var raw: FrameSocket? = null
    private var session: E2eeSession? = null
    private var ended = false

    fun attach(socket: FrameSocket) {
        synchronized(lock) { raw = socket }
    }

    override fun onOpen() {
        ConnectionLog.record(pin.hostId, "relay upgrade accepted (101); waiting for e2ee_hello")
    }

    override fun onText(text: String) {
        val plaintext: String? = try {
            synchronized(lock) {
                if (ended) return
                val current = session
                if (current == null) {
                    val handshake = E2eeClient.accept(text, pin.hostId, pin.hostPublicSpki, ephemeral())
                    session = handshake.session
                    val sent = raw?.send(handshake.clientFrame) ?: false
                    ConnectionLog.record(pin.hostId, "e2ee_hello verified against the pinned key; e2ee_client ${if (sent) "sent" else "NOT sent"}")
                    null
                } else {
                    when (val decoded = RelayFraming.decode(current.open(text))) {
                        is RelayPlaintext.Text -> decoded.text
                        is RelayPlaintext.Binary -> return
                    }
                }
            }
        } catch (e: E2eeException) {
            fail(e)
            return
        }
        if (plaintext == null) upstream.onOpen() else upstream.onText(plaintext)
    }

    override fun onClosed(code: Int, reason: String) {
        if (markEnded()) upstream.onClosed(code, reason)
    }

    override fun onFailure(reason: DisconnectReason) {
        if (markEnded()) upstream.onFailure(reason)
    }

    override fun send(text: String): Boolean = synchronized(lock) {
        val current = session ?: return false
        if (ended) return false
        val sealed = try {
            current.seal(text)
        } catch (e: E2eeException) {
            null
        } ?: return false
        raw?.send(sealed) ?: false
    }

    override fun close(code: Int, reason: String) {
        synchronized(lock) { raw }?.close(code, reason)
    }

    private fun fail(error: E2eeException) {
        ConnectionLog.record(pin.hostId, "e2ee refused a frame: ${error.failure}; closing with 1008")
        val socket = synchronized(lock) {
            if (ended) return
            ended = true
            raw
        }
        socket?.close(CLOSE_POLICY_VIOLATION, "e2ee")
        upstream.onFailure(DisconnectReason.E2ee(error.failure))
    }

    private fun markEnded(): Boolean = synchronized(lock) {
        if (ended) false else {
            ended = true
            true
        }
    }

    companion object {
        const val CLOSE_POLICY_VIOLATION = 1008

        /** Opens [url] through [factory] wrapped in the E2EE channel. */
        fun open(
            factory: SocketFactory,
            url: String,
            headers: Map<String, String>,
            pin: HostPin,
            upstream: SocketListener,
            ephemeral: () -> P256KeyPair? = { null },
        ): FrameSocket {
            val channel = RelayChannel(pin, upstream, ephemeral)
            channel.attach(factory.open(url, headers, channel))
            return channel
        }
    }
}
