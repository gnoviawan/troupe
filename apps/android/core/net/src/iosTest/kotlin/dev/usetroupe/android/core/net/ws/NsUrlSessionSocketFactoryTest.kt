package dev.usetroupe.android.core.net.ws

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

class NsUrlSessionSocketFactoryTest {
    @Test
    fun an_unparseable_url_fails_asynchronously_without_opening() = runBlocking {
        val ended = CompletableDeferred<DisconnectReason>()
        val listener = object : SocketListener {
            override fun onOpen() {
                ended.completeExceptionally(AssertionError("opened"))
            }

            override fun onText(text: String) = Unit

            override fun onClosed(code: Int, reason: String) {
                ended.completeExceptionally(AssertionError("closed with $code"))
            }

            override fun onFailure(reason: DisconnectReason) {
                ended.complete(reason)
            }
        }
        val socket = NsUrlSessionSocketFactory().open("", emptyMap(), listener)
        assertEquals(DisconnectReason.Transport("invalid socket URL"), withTimeout(10_000) { ended.await() })
        assertFalse(socket.send("{}"), "an ended socket refuses frames")
    }
}
