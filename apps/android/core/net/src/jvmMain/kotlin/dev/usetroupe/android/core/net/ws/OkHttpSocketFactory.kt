package dev.usetroupe.android.core.net.ws

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener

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
            listener.onFailure(upgradeFailure(response?.code, response?.header("Retry-After"), t.message ?: t.javaClass.simpleName))
        }
    }
}
