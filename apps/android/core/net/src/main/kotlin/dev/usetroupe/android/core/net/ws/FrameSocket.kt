package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.crypto.E2eeClient
import dev.usetroupe.android.core.net.crypto.E2eeException
import dev.usetroupe.android.core.net.crypto.E2eeSession
import dev.usetroupe.android.core.net.crypto.RelayFraming
import dev.usetroupe.android.core.net.crypto.RelayPlaintext
import dev.usetroupe.android.core.net.log.ConnectionLog
import java.security.KeyPair
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener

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

/** Opens sockets; [OkHttpSocketFactory] in production, an in-memory host in tests. */
fun interface SocketFactory {
    fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket
}

/**
 * OkHttp WebSockets. No `Origin` header is sent: the host refuses a mismatched one and
 * allows a missing one (protocol.md §1.1, `origin.rs:1-13`). Binary frames from the host are
 * not part of the v1 chat protocol and are dropped.
 */
class OkHttpSocketFactory(private val client: OkHttpClient = OkHttpClient()) : SocketFactory {
    override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
        val request = Request.Builder().url(url).apply { headers.forEach { (k, v) -> header(k, v) } }.build()
        val socket = client.newWebSocket(request, Listener(listener))
        return object : FrameSocket {
            override fun send(text: String): Boolean = socket.send(text)

            override fun close(code: Int, reason: String) {
                if (!socket.close(code, reason)) socket.cancel()
            }
        }
    }

    private class Listener(private val listener: SocketListener) : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) = listener.onOpen()

        override fun onMessage(webSocket: WebSocket, text: String) = listener.onText(text)

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(code, null)
            listener.onClosed(code, reason)
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = listener.onClosed(code, reason)

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            val reason = if (response != null && response.code != 101) {
                val retryAfter = response.header("Retry-After")?.trim()?.toLongOrNull()?.let { it * 1_000 }
                DisconnectReason.HttpRefused(response.code, retryAfter)
            } else {
                DisconnectReason.Transport(t.message ?: t.javaClass.simpleName)
            }
            listener.onFailure(reason)
        }
    }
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
    private val ephemeral: () -> KeyPair? = { null },
) : SocketListener, FrameSocket {
    private val lock = Any()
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
            ephemeral: () -> KeyPair? = { null },
        ): FrameSocket {
            val channel = RelayChannel(pin, upstream, ephemeral)
            channel.attach(factory.open(url, headers, channel))
            return channel
        }
    }
}
