package dev.usetroupe.android.ui

import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URI
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the phone hears at its own address while somebody signs in to a connector. */
class LoopbackCallbackTest {
    private val port = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { it.localPort }
    private val redirect = "http://127.0.0.1:$port/oauth/callback"

    private suspend fun get(target: String): Int = withContext(Dispatchers.IO) {
        (URI("http://127.0.0.1:$port$target").toURL().openConnection() as HttpURLConnection).run {
            connectTimeout = 2_000
            readTimeout = 5_000
            responseCode.also { disconnect() }
        }
    }

    @Test
    fun onlyTheRedirectWithTheRightStateIsTheAnswer() = runBlocking {
        val listening = CompletableDeferred<Unit>()
        val answer = async { LoopbackCallback(10.seconds).receive(redirect, "s 1") { listening.complete(Unit) } }
        withTimeout(5_000) { listening.await() }
        assertEquals(404, get("/favicon.ico"))
        assertEquals(404, get("/oauth/callback?code=stolen&state=other"))
        assertEquals(200, get("/oauth/callback?code=c-1&state=s%201"))
        assertEquals("$redirect?code=c-1&state=s%201", withTimeout(5_000) { answer.await() })
    }

    @Test
    fun itsPageGoesBackToTheAppWithoutTheAnswer() = runBlocking {
        val listening = CompletableDeferred<Unit>()
        val answer = async { LoopbackCallback(10.seconds, "app.example://signed-in").receive(redirect, "s-1") { listening.complete(Unit) } }
        withTimeout(5_000) { listening.await() }
        val page = withContext(Dispatchers.IO) { URI("$redirect?code=c-1&state=s-1").toURL().readText() }
        answer.await()
        assertTrue(page, "<script>location.replace(\"app.example://signed-in\")</script>" in page)
        assertTrue(page, "href=\"app.example://signed-in\">Go back to Troupe</a>" in page)
        assertFalse(page, "c-1" in page || "s-1" in page)
    }

    @Test
    fun itGivesUpWhenNobodyComes() = runBlocking {
        assertNull(LoopbackCallback(300.milliseconds).receive(redirect, "s-1") {})
    }

    /** Another app that connects and sends a request one byte at a time, without an end. */
    private suspend fun drip() = withContext(Dispatchers.IO) {
        try {
            Socket("127.0.0.1", port).use { socket ->
                while (isActive) {
                    socket.getOutputStream().write('G'.code)
                    delay(50)
                }
            }
        } catch (_: IOException) {
            // The listener hung up.
        }
    }

    @Test
    fun aRequestWithoutAnEndDoesNotKeepTheBrowserWaiting() = runBlocking {
        val listening = CompletableDeferred<Unit>()
        val answer = async { LoopbackCallback(20.seconds).receive(redirect, "s-1") { listening.complete(Unit) } }
        withTimeout(5_000) { listening.await() }
        val other = launch { drip() }
        try {
            delay(200)
            assertEquals(200, get("/oauth/callback?code=c-1&state=s-1"))
            assertEquals("$redirect?code=c-1&state=s-1", answer.await())
        } finally {
            other.cancelAndJoin()
        }
    }

    @Test
    fun aRequestWithoutAnEndOutlivesNeitherTheDeadlineNorACancel() = runBlocking {
        suspend fun endsWhileDripped(patience: Duration, end: (Job) -> Unit): Boolean {
            val listening = CompletableDeferred<Unit>()
            val answer = async { LoopbackCallback(patience).receive(redirect, "s-1") { listening.complete(Unit) } }
            withTimeout(5_000) { listening.await() }
            val other = launch { drip() }
            return try {
                delay(200)
                end(answer)
                withTimeoutOrNull(4_000) { answer.join() } != null
            } finally {
                other.cancelAndJoin()
                answer.cancelAndJoin()
            }
        }
        assertTrue("the deadline", endsWhileDripped(500.milliseconds) {})
        assertTrue("a cancel", endsWhileDripped(60.seconds) { it.cancel() })
    }

    @Test
    fun aPortThatIsTakenOrAnotherAddressNeverOpensTheBrowser() = runBlocking {
        var opened = false
        ServerSocket(port, 1, InetAddress.getByName("127.0.0.1")).use {
            assertNull(LoopbackCallback(300.milliseconds).receive(redirect, "s-1") { opened = true })
        }
        assertNull(LoopbackCallback(300.milliseconds).receive("http://example.com:8080/oauth/callback", "s-1") { opened = true })
        assertFalse(opened)
    }
}
