package dev.usetroupe.android.ui

import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URLDecoder
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.TimeSource
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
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
 * nothing but the redirect's path with the right state.
 */
internal class LoopbackCallback(private val patience: Duration = 5.minutes) : SignInCallback {
    override suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String? = withContext(Dispatchers.IO) {
        val at = runCatching { URI(redirectUri) }.getOrNull()?.takeIf { it.host == LOOPBACK && it.port > 0 } ?: return@withContext null
        val server = try {
            ServerSocket(at.port, BACKLOG, InetAddress.getByName(LOOPBACK))
        } catch (_: IOException) {
            return@withContext null
        }
        server.use {
            it.soTimeout = STEP_MS
            listening()
            val until = TimeSource.Monotonic.markNow() + patience
            while (currentCoroutineContext().isActive && until.hasNotPassedNow()) {
                val target = try {
                    it.accept().use { browser -> browser.answer(at.path, state) }
                } catch (_: SocketTimeoutException) {
                    null
                } catch (_: IOException) {
                    null
                }
                if (target != null) return@withContext "http://$LOOPBACK:${at.port}$target"
            }
            null
        }
    }

    /** Answers one request; the target of its first line when it is the redirect. */
    private fun Socket.answer(path: String, state: String): String? {
        soTimeout = STEP_MS
        val line = getInputStream().bufferedReader(Charsets.ISO_8859_1).readLine()?.take(MAX_LINE).orEmpty()
        val target = line.split(' ').takeIf { it.size == 3 && it[0] == "GET" }?.get(1)
            ?.takeIf { it.substringBefore('?') == path && queryOf(it.substringAfter('?', ""), "state") == state }
        val body = if (target == null) "Not found" else DONE
        val head = "HTTP/1.1 ${if (target == null) "404 Not Found" else "200 OK"}\r\nContent-Type: text/html; charset=utf-8\r\n" +
            "Content-Length: ${body.toByteArray().size}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        getOutputStream().apply {
            write((head + body).toByteArray())
            flush()
        }
        return target
    }

    private companion object {
        const val LOOPBACK = "127.0.0.1"
        const val BACKLOG = 4

        /** How long one wait blocks its thread before it looks whether anybody still wants the answer. */
        const val STEP_MS = 250
        const val MAX_LINE = 16 * 1024
        const val DONE = "<!doctype html><meta name=viewport content=\"width=device-width\"><title>Signed in</title>" +
            "<body style=\"font:16px system-ui;padding:48px 24px\">You can close this page and go back to Troupe."
    }
}

/** The value of [name] in a query string, decoded. */
internal fun queryOf(query: String, name: String): String? = query.split('&')
    .firstOrNull { it.substringBefore('=') == name }
    ?.let { runCatching { URLDecoder.decode(it.substringAfter('=', ""), "UTF-8") }.getOrNull() }
