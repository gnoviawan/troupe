package dev.usetroupe.android.ui

import dev.usetroupe.android.BuildConfig
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URI
import java.net.URLDecoder
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Hears the browser come back from a sign-in that ends at an address of this device. */
internal fun interface SignInCallback {
    /**
     * Listens at [redirectUri] and then calls [listening]: open the browser there. Gives the whole
     * address the browser came to with the [state] of this sign-in; null when it could not listen
     * or nobody came.
     */
    suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String?
}

/**
 * A listener on this phone's own 127.0.0.1, for as long as a sign-in lives on the computer
 * (`src-tauri/src/web/mcp_oauth_api.rs`: 5 minutes, one use). Other apps can reach it, so it takes
 * nothing but the redirect's path with the right state. Its page goes on to [backToApp], because only
 * the browser may put the app in front when Android gave the tab a task of its own.
 */
internal class LoopbackCallback(
    private val patience: Duration = 5.minutes,
    private val backToApp: String = BACK_TO_APP,
) : SignInCallback {
    override suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String? = withContext(Dispatchers.IO) {
        val at = runCatching { URI(redirectUri) }.getOrNull()?.takeIf { it.host == LOOPBACK && it.port > 0 } ?: return@withContext null
        val server = try {
            ServerSocket(at.port, BACKLOG, InetAddress.getByName(LOOPBACK))
        } catch (_: IOException) {
            return@withContext null
        }
        coroutineScope {
            // Closing the socket is what ends a wait in accept: at the deadline, and at once when
            // nobody wants the answer any more. Undispatched, so a cancel cannot come before it.
            val deadline = launch(start = CoroutineStart.UNDISPATCHED) { server.use { delay(patience) } }
            try {
                listening()
                server.redirect(at.path, state)?.let { "http://$LOOPBACK:${at.port}$it" }
            } finally {
                deadline.cancel()
            }
        }
    }

    /** Answers requests until the redirect comes; null when the socket closed first. */
    private fun ServerSocket.redirect(path: String, state: String): String? {
        while (!isClosed) {
            val target = try {
                accept().use { it.answer(path, state) }
            } catch (_: IOException) {
                null
            }
            if (target != null) return target
        }
        return null
    }

    /** Answers one request; the target of its first line when it is the redirect. */
    private fun Socket.answer(path: String, state: String): String? {
        val target = firstLine().split(' ').takeIf { it.size == 3 && it[0] == "GET" }?.get(1)
            ?.takeIf { it.substringBefore('?') == path && queryOf(it.substringAfter('?', ""), "state") == state }
        val body = if (target == null) "Not found" else donePage()
        val head = "HTTP/1.1 ${if (target == null) "404 Not Found" else "200 OK"}\r\nContent-Type: text/html; charset=utf-8\r\n" +
            "Content-Length: ${body.toByteArray().size}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
        getOutputStream().apply {
            write((head + body).toByteArray())
            flush()
        }
        return target
    }

    /** The first line, of at most [MAX_LINE] bytes and within [REQUEST] however slowly they come; empty when there is none. */
    private fun Socket.firstLine(): String {
        val until = TimeSource.Monotonic.markNow() + REQUEST
        val bytes = ByteArray(MAX_LINE)
        var size = 0
        while (size < MAX_LINE) {
            // Zero would wait forever.
            soTimeout = (-until.elapsedNow()).inWholeMilliseconds.toInt().also { if (it <= 0) return "" }
            val read = getInputStream().read(bytes, size, MAX_LINE - size)
            if (read < 0) return ""
            size += read
            val end = bytes.indexOf('\n'.code.toByte())
            if (end >= 0) return String(bytes, 0, end, Charsets.ISO_8859_1).trimEnd('\r')
        }
        return ""
    }

    /** The link is for a browser that waits for a tap before it opens an app. */
    private fun donePage() = "<!doctype html><meta name=viewport content=\"width=device-width\"><title>Troupe</title>" +
        "<body style=\"font:16px system-ui;padding:48px 24px\"><p>Troupe has the answer. You can close this page.</p>" +
        "<a style=\"display:inline-block;padding:16px 0\" href=\"$backToApp\">Go back to Troupe</a>" +
        "<script>location.replace(\"$backToApp\")</script>"

    private companion object {
        const val LOOPBACK = "127.0.0.1"
        const val BACKLOG = 4

        /** What one request may take. The browser is on this phone, and waits in line behind any other app that connects. */
        val REQUEST = 1.seconds
        const val MAX_LINE = 16 * 1024
    }
}

/** Opens [dev.usetroupe.android.SignInReturnActivity]. The scheme is the app's own id, so two builds on one phone do not mix. */
internal const val BACK_TO_APP = "${BuildConfig.APPLICATION_ID}://signed-in"

/** The value of [name] in a query string, decoded. */
internal fun queryOf(query: String, name: String): String? = query.split('&')
    .firstOrNull { it.substringBefore('=') == name }
    ?.let { runCatching { URLDecoder.decode(it.substringAfter('=', ""), "UTF-8") }.getOrNull() }
