package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.platform.parseUri
import dev.usetroupe.android.platform.ioDispatcher
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeMark
import kotlin.time.TimeSource
import kotlinx.cinterop.IntVar
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.alloc
import kotlinx.cinterop.convert
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.sizeOf
import kotlinx.cinterop.usePinned
import kotlinx.cinterop.value
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import okio.IOException
import platform.posix.AF_INET
import platform.posix.IPPROTO_TCP
import platform.posix.POLLIN
import platform.posix.SOCK_STREAM
import platform.posix.SOL_SOCKET
import platform.posix.SO_NOSIGPIPE
import platform.posix.SO_REUSEADDR
import platform.posix.accept
import platform.posix.bind
import platform.posix.close
import platform.posix.listen
import platform.posix.poll
import platform.posix.pollfd
import platform.posix.recv
import platform.posix.send
import platform.posix.setsockopt
import platform.posix.sockaddr_in
import platform.posix.socket

/**
 * A listener on this phone's own 127.0.0.1, for as long as a sign-in lives on the computer
 * (`src-tauri/src/web/mcp_oauth_api.rs`: 5 minutes, one use). Other apps can reach it, so it takes
 * nothing but the redirect's path with the right state. Its page goes on to [backToApp], which ends the
 * sign-in page that lies over the app.
 */
internal class LoopbackCallback(
    private val patience: Duration = 5.minutes,
    private val backToApp: String = SIGNED_IN,
) : SignInCallback {
    override suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String? = withContext(ioDispatcher) {
        val at = parseUri(redirectUri)?.takeIf { it.host == LOOPBACK && it.port > 0 } ?: return@withContext null
        val server = listenAt(at.port) ?: return@withContext null
        try {
            listening()
            val end = TimeSource.Monotonic.markNow() + patience
            var refused = 0
            while (end.hasNotPassedNow()) {
                ensureActive()
                if (!server.hasNews(LOOK_AGAIN_MS)) continue
                val visitor = accept(server, null, null)
                if (visitor < 0) {
                    // One visitor can be gone again. A socket that iOS took away while the app slept refuses all.
                    if (++refused == MOST_REFUSED) throw IOException("nobody can be let in")
                    delay(LOOK_AGAIN_MS.milliseconds)
                    continue
                }
                refused = 0
                val target = try {
                    answer(visitor, at.rawPath, state)
                } finally {
                    close(visitor)
                }
                if (target != null) return@withContext "http://$LOOPBACK:${at.port}$target"
            }
            null
        } finally {
            close(server)
        }
    }

    /** Null when another app has the port. */
    private fun listenAt(port: Int): Int? = memScoped {
        val server = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP)
        if (server < 0) return null
        server.turnOn(SO_REUSEADDR)
        val address = alloc<sockaddr_in>()
        address.sin_len = sizeOf<sockaddr_in>().convert()
        address.sin_family = AF_INET.convert()
        // Both go over the wire with the big end first.
        address.sin_port = (((port and 0xff) shl 8) or (port shr 8)).convert()
        address.sin_addr.s_addr = 0x0100007fu
        if (bind(server, address.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) == 0 && listen(server, BACKLOG) == 0) return server
        close(server)
        null
    }

    private fun Int.turnOn(option: Int) = memScoped {
        val on = alloc<IntVar>()
        on.value = 1
        setsockopt(this@turnOn, SOL_SOCKET, option, on.ptr, sizeOf<IntVar>().convert())
    }

    /** There is something to read, or someone to let in, within [ms]. */
    private fun Int.hasNews(ms: Int): Boolean = memScoped {
        val watched = alloc<pollfd>()
        watched.fd = this@hasNews
        watched.events = POLLIN.convert()
        poll(watched.ptr, 1u, ms) > 0
    }

    /** Answers one request; the target of its first line when it is the redirect. */
    private fun answer(visitor: Int, path: String, state: String): String? {
        // The visitor may be gone before the answer, which would end the app.
        visitor.turnOn(SO_NOSIGPIPE)
        val target = firstLine(visitor, TimeSource.Monotonic.markNow() + REQUEST).split(' ').takeIf { it.size == 3 && it[0] == "GET" }?.get(1)
            ?.takeIf { it.substringBefore('?') == path && queryOf(it.substringAfter('?', ""), "state") == state }
        val body = if (target == null) "Not found" else donePage()
        val head = "HTTP/1.1 ${if (target == null) "404 Not Found" else "200 OK"}\r\nContent-Type: text/html; charset=utf-8\r\n" +
            "Content-Length: ${body.encodeToByteArray().size}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
        val answer = (head + body).encodeToByteArray()
        answer.usePinned { send(visitor, it.addressOf(0), answer.size.convert(), 0) }
        return target
    }

    /** The first line, of at most [MAX_LINE] bytes and before [end] however slowly they come; empty when there is none. */
    private fun firstLine(visitor: Int, end: TimeMark): String {
        val bytes = ByteArray(MAX_LINE)
        var size = 0
        while (size < MAX_LINE) {
            val left = (-end.elapsedNow()).inWholeMilliseconds.toInt()
            if (left <= 0 || !visitor.hasNews(left)) return ""
            val read = bytes.usePinned { recv(visitor, it.addressOf(size), (MAX_LINE - size).convert(), 0) }.toInt()
            if (read <= 0) return ""
            size += read
            val line = bytes.indexOf('\n'.code.toByte())
            if (line >= 0) return bytes.decodeToString(0, line).trimEnd('\r')
        }
        return ""
    }

    private fun donePage() = "<!doctype html><meta name=viewport content=\"width=device-width\"><title>Troupe</title>" +
        "<body style=\"font:16px system-ui;padding:48px 24px\"><p>Troupe has the answer. You can close this page.</p>" +
        "<a style=\"display:inline-block;padding:16px 0\" href=\"$backToApp\">Go back to Troupe</a>" +
        "<script>location.replace(\"$backToApp\")</script>"

    private companion object {
        const val LOOPBACK = "127.0.0.1"
        const val BACKLOG = 4

        /** How long a cancel waits. */
        const val LOOK_AGAIN_MS = 250
        const val MOST_REFUSED = 5

        /** What one request may take. The browser is on this phone, and waits in line behind any other app that connects. */
        val REQUEST = 1.seconds
        const val MAX_LINE = 16 * 1024
    }
}

/** Where a sign-in in the browser ends. */
internal const val SIGNED_IN = "troupe://signed-in"
