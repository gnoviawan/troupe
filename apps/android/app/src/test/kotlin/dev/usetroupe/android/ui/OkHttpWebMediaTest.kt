package dev.usetroupe.android.ui

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.asResponseBody
import okio.Buffer
import okio.ForwardingSource
import okio.buffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class OkHttpWebMediaTest {
    private val asked = CompletableDeferred<Unit>()
    private val answer = CountDownLatch(1)
    private val closed = CountDownLatch(1)

    /** A site that answers with [code] and "late" once [answer] lets it. */
    private fun web(code: Int = 200) = OkHttpWebMedia {
        OkHttpClient.Builder().addInterceptor { chain ->
            asked.complete(Unit)
            check(answer.await(10, TimeUnit.SECONDS)) { "nobody let the answer go" }
            val body = object : ForwardingSource(Buffer().writeUtf8("late")) {
                override fun close() = closed.countDown()
            }
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(code).message("").body(body.buffer().asResponseBody("image/png".toMediaType(), 4)).build()
        }.build()
    }

    @Test
    fun `an answer that comes after the reader left is closed`() = runBlocking {
        var read = false
        val reader = launch(Dispatchers.Default) { web().read(PICTURE, 1024) { it.source.readUtf8().also { read = true } } }
        asked.await()
        reader.cancel()
        answer.countDown()
        reader.join()
        assertTrue("the body is closed", closed.await(5, TimeUnit.SECONDS))
        assertFalse("nobody reads it", read)
    }

    @Test
    fun `a body is lent and then closed`() = runBlocking {
        answer.countDown()
        val words = web().read(PICTURE, 1024) {
            assertEquals("open while it is read", 1, closed.count)
            "${it.mime} ${it.length} ${it.source.readUtf8()}"
        }
        assertEquals("image/png 4 late", words)
        assertEquals(0, closed.count)
    }

    @Test
    fun `an answer that is no success is closed unread`() = runBlocking {
        answer.countDown()
        assertNull(web(code = 404).read(PICTURE, 1024) { it.source.readUtf8() })
        assertEquals(0, closed.count)
    }

    private companion object {
        const val PICTURE = "https://pictures.example/chart.png"
    }
}
