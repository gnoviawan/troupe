package dev.usetroupe.android.ui

import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URI
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** What the phone hears at its own address while somebody signs in to a connector. */
class LoopbackCallbackTest {
    private val port = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { it.localPort }
    private val redirect = "http://127.0.0.1:$port/oauth/callback"

    private suspend fun get(target: String): Int = withContext(Dispatchers.IO) {
        (URI("http://127.0.0.1:$port$target").toURL().openConnection() as HttpURLConnection).run {
            connectTimeout = 2_000
            readTimeout = 2_000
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
    fun itGivesUpWhenNobodyComes() = runBlocking {
        assertNull(LoopbackCallback(300.milliseconds).receive(redirect, "s-1") {})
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
