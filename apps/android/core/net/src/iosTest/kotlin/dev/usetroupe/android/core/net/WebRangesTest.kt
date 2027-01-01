@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlinx.cinterop.*
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import platform.posix.*

class WebRangesTest {
    private val asked = mutableListOf<String>()
    private val servers = mutableListOf<Int>()

    /** A server on this Mac that answers everyone with [head] and [body], and its address. */
    private fun server(name: String, head: String, body: ByteArray = ByteArray(0)): String {
        val (server, port) = listenAnywhere()
        servers += server
        CoroutineScope(Dispatchers.IO).launch {
            while (true) {
                val visitor = accept(server, null, null)
                if (visitor < 0) return@launch
                val said = ByteArray(8_192)
                val count = said.usePinned { recv(visitor, it.addressOf(0), said.size.convert(), 0) }.toInt()
                asked += "$name " + said.decodeToString(0, count.coerceAtLeast(0)).lines().filter { it.startsWith("Range") }.joinToString()
                val answer = "HTTP/1.1 $head\r\nConnection: close\r\n\r\n".encodeToByteArray() + body
                answer.usePinned { send(visitor, it.addressOf(0), answer.size.convert(), 0) }
                close(visitor)
            }
        }
        return "http://127.0.0.1:$port/film.mp4"
    }

    private fun listenAnywhere(): Pair<Int, Int> = memScoped {
        val server = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP)
        val address = alloc<sockaddr_in>()
        address.sin_len = sizeOf<sockaddr_in>().convert()
        address.sin_family = AF_INET.convert()
        address.sin_addr.s_addr = 0x0100007fu
        check(bind(server, address.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) == 0 && listen(server, 4) == 0) { "errno $errno" }
        val size = alloc<socklen_tVar>().apply { value = sizeOf<sockaddr_in>().convert() }
        getsockname(server, address.ptr.reinterpret(), size.ptr)
        val port = address.sin_port.toInt()
        server to (((port and 0xff) shl 8) or (port shr 8))
    }

    @AfterTest
    fun stop() = servers.forEach { close(it) }

    private fun read(url: String, offset: Long, most: Int): WebRange = runBlocking {
        val ranges = WebRanges(url)
        try {
            withTimeout(30_000) { ranges.read(offset, most) }
        } finally {
            ranges.close()
        }
    }

    @Test
    fun aPartComesWithTheSizeOfTheWhole() {
        val film = server("film", "206 Partial Content\r\nContent-Type: video/mp4\r\nContent-Length: 4\r\nContent-Range: bytes 100-103/5000", byteArrayOf(1, 2, 3, 4))
        val part = assertIs<WebRange.Part>(read(film, 100, 4))
        assertContentEquals(byteArrayOf(1, 2, 3, 4), part.bytes)
        assertEquals(5_000L to "video/mp4", part.size to part.mime)
        assertEquals(listOf("film Range: bytes=100-103"), asked)
    }

    /** The app may speak plain http to computers at home, and a stranger's address must not lead there. */
    @Test
    fun aRedirectOutOfHttpsIsNotFollowed() {
        val home = server("home", "206 Partial Content\r\nContent-Length: 1\r\nContent-Range: bytes 0-0/1", byteArrayOf(1))
        val stranger = server("stranger", "302 Found\r\nLocation: $home\r\nContent-Length: 0")
        assertEquals(WebRange.None, read(stranger, 0, 10))
        assertEquals(listOf("stranger Range: bytes=0-9"), asked)
    }

    @Test
    fun aServerWithoutPartsSaysSo() {
        assertEquals(WebRange.OnlyWhole, read(server("film", "200 OK\r\nContent-Length: 3", byteArrayOf(1, 2, 3)), 0, 10))
        assertEquals(WebRange.None, read(server("film", "404 Not Found\r\nContent-Length: 0"), 0, 10))
    }

    @Test
    fun aConnectionThatFailsIsNoAnswer() {
        val (nobody, port) = listenAnywhere()
        close(nobody)
        assertEquals(WebRange.NoAnswer, read("http://127.0.0.1:$port/film.mp4", 0, 10))
        val broken = server("film", "206 Partial Content\r\nContent-Length: 4\r\nContent-Range: bytes 0-3/5000", byteArrayOf(1, 2))
        assertEquals(WebRange.NoAnswer, read(broken, 0, 4))
    }

    @Test
    fun anotherPartThanAskedForIsNone() {
        val other = server("film", "206 Partial Content\r\nContent-Length: 4\r\nContent-Range: bytes 0-3/5000", byteArrayOf(1, 2, 3, 4))
        assertEquals(WebRange.None, read(other, 100, 4))
        val more = server("film", "206 Partial Content\r\nContent-Length: 4\r\nContent-Range: bytes 0-3/5000", byteArrayOf(1, 2, 3, 4))
        assertEquals(WebRange.None, read(more, 0, 2))
        assertNull(contentRange("bytes 0-3/*"))
        assertNull(contentRange("bytes 5-3/10"))
        assertNull(contentRange("bytes 0-10/10"))
        assertNull(contentRange(null))
    }
}
