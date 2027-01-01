@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.cinterop.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.posix.*
import platform.zlib.*

class WebDownloadTest {
    private val most = 1_000_000L
    private val page = ByteArray(64 * 1024) { 'x'.code.toByte() }

    /** Asks a server on this Mac, which sends [head] and then [bytes] bytes, [body] over and over, and gives how many it could send. */
    private fun asked(head: String, bytes: Long, body: ByteArray = page, then: (WebFile?) -> Unit): Long = runBlocking {
        withTimeout(60_000) {
            coroutineScope {
                val server = listenAnywhere()
                val sent = async(Dispatchers.IO) { answerOne(server, "HTTP/1.1 $head\r\nConnection: close\r\n\r\n", body, bytes) }
                then(downloadFile("http://127.0.0.1:${portOf(server)}/", most))
                sent.await().also { close(server) }
            }
        }
    }

    private fun answerOne(server: Int, head: String, body: ByteArray, bytes: Long): Long {
        val visitor = accept(server, null, null)
        try {
            memScoped {
                val on = alloc<IntVar>().apply { value = 1 }
                setsockopt(visitor, SOL_SOCKET, SO_NOSIGPIPE, on.ptr, sizeOf<IntVar>().convert())
            }
            page.copyOf().usePinned { recv(visitor, it.addressOf(0), page.size.convert(), 0) }
            head.encodeToByteArray().usePinned { send(visitor, it.addressOf(0), head.length.convert(), 0) }
            var sent = 0L
            body.usePinned {
                while (sent < bytes) {
                    val from = (sent % body.size).toInt()
                    val now = send(visitor, it.addressOf(from), minOf(bytes - sent, (body.size - from).toLong()).convert(), 0)
                    if (now <= 0) return sent
                    sent += now
                }
            }
            return sent
        } finally {
            close(visitor)
        }
    }

    private fun listenAnywhere(): Int = memScoped {
        val server = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP)
        val address = alloc<sockaddr_in>()
        address.sin_len = sizeOf<sockaddr_in>().convert()
        address.sin_family = AF_INET.convert()
        address.sin_port = 0u
        address.sin_addr.s_addr = 0x0100007fu
        check(bind(server, address.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) == 0 && listen(server, 1) == 0) { "errno $errno" }
        server
    }

    private fun portOf(server: Int): Int = memScoped {
        val address = alloc<sockaddr_in>()
        val size = alloc<socklen_tVar>().apply { value = sizeOf<sockaddr_in>().convert() }
        getsockname(server, address.ptr.reinterpret(), size.ptr)
        val port = address.sin_port.toInt()
        ((port and 0xff) shl 8) or (port shr 8)
    }

    private fun kept() = NSFileManager.defaultManager.contentsOfDirectoryAtPath(NSTemporaryDirectory(), null).orEmpty().map { "$it" }.filter { it.startsWith("web-") }

    @Test
    fun aFileOfTheWebIsThereWithItsTypeAndSize() {
        asked("200 OK\r\nContent-Type: image/png\r\nContent-Length: 500000", 500_000) { got ->
            val file = assertNotNull(got)
            assertEquals("image/png" to 500_000L, file.mime to file.size)
            assertTrue(NSFileManager.defaultManager.removeItemAtPath(file.path, null))
        }
    }

    @Test
    fun aBodyThatDoesNotSayHowLongItIsStopsAtTheLimit() {
        val before = kept()
        val all = 512L * 1024 * 1024
        val sent = asked("200 OK\r\nContent-Type: image/png", all) { assertNull(it) }
        assertTrue(sent < all / 4, "the server could send $sent bytes")
        assertEquals(before, kept())
    }

    @Test
    fun aSmallBodyThatUnpacksPastTheLimitIsNone() {
        val before = kept()
        val small = packed(ByteArray((most / 2).toInt()))
        asked("200 OK\r\nContent-Encoding: gzip\r\nContent-Length: ${small.size}", small.size.toLong(), small) { got ->
            assertEquals(most / 2, assertNotNull(got).size, "the size is that of the file")
            NSFileManager.defaultManager.removeItemAtPath(got.path, null)
        }
        val large = packed(ByteArray((most * 60).toInt()))
        assertTrue(large.size < most / 2, "it has ${large.size} bytes")
        asked("200 OK\r\nContent-Encoding: gzip\r\nContent-Length: ${large.size}", large.size.toLong(), large) { assertNull(it) }
        assertEquals(before, kept())
    }

    private fun packed(bytes: ByteArray): ByteArray = memScoped {
        val out = ByteArray(bytes.size / 100 + 1024)
        val stream = alloc<z_stream>()
        // 16 more than the window: with the head of a gzip file.
        check(deflateInit2_(stream.ptr, 9, Z_DEFLATED, 15 + 16, 8, Z_DEFAULT_STRATEGY, zlibVersion()?.toKString(), sizeOf<z_stream>().convert()) == Z_OK)
        bytes.usePinned { from ->
            out.usePinned { to ->
                stream.next_in = from.addressOf(0).reinterpret()
                stream.avail_in = bytes.size.convert()
                stream.next_out = to.addressOf(0).reinterpret()
                stream.avail_out = out.size.convert()
                check(deflate(stream.ptr, Z_FINISH) == Z_STREAM_END)
            }
        }
        deflateEnd(stream.ptr)
        out.copyOf(stream.total_out.toInt())
    }

    @Test
    fun anAnswerOfManyPartsIsNone() {
        val before = kept()
        val part = "--next\r\nContent-Type: image/png\r\n\r\n${"x".repeat(1000)}\r\n".encodeToByteArray()
        asked("200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=next", part.size * 5L, part) { assertNull(it) }
        assertEquals(before, kept())
    }

    @Test
    fun aFileJustOverTheLimitAndAnErrorAreNone() {
        val before = kept()
        asked("200 OK\r\nContent-Length: ${most + 1}", most + 1) { assertNull(it) }
        asked("404 Not Found\r\nContent-Length: 9", 9) { assertNull(it) }
        assertEquals(before, kept())
    }
}
