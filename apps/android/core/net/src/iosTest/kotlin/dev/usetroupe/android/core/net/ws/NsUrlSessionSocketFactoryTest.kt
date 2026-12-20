package dev.usetroupe.android.core.net.ws

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

class NsUrlSessionSocketFactoryTest {
    @Test
    fun an_unusable_url_fails_asynchronously_without_opening() = runBlocking {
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
        // Foundation accepts "" as a URL and the task then fails as unsupported, so the failure
        // arrives through the session delegate; the message is Foundation's own.
        val reason = withTimeout(10_000) { ended.await() }
        assertIs<DisconnectReason.Transport>(reason, "no HTTP status, so a transport failure: $reason")
        assertFalse(socket.send("{}"), "an ended socket refuses frames")
    }
}
