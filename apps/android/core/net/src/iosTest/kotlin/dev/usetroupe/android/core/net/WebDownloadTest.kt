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

class WebDownloadTest {
    private val most = 1_000_000L
    private val page = ByteArray(64 * 1024) { 'x'.code.toByte() }

    /** Asks a server on this Mac, which sends [head] and then [bytes] bytes, and gives how many it could send. */
    private fun asked(head: String, bytes: Long, then: (WebFile?) -> Unit): Long = runBlocking {
        withTimeout(60_000) {
            coroutineScope {
                val server = listenAnywhere()
                val sent = async(Dispatchers.IO) { answerOne(server, "HTTP/1.1 $head\r\nConnection: close\r\n\r\n", bytes) }
                then(downloadFile("http://127.0.0.1:${portOf(server)}/", most))
                sent.await().also { close(server) }
            }
        }
    }

    private fun answerOne(server: Int, head: String, bytes: Long): Long {
        val visitor = accept(server, null, null)
        try {
            memScoped {
                val on = alloc<IntVar>().apply { value = 1 }
                setsockopt(visitor, SOL_SOCKET, SO_NOSIGPIPE, on.ptr, sizeOf<IntVar>().convert())
            }
            page.copyOf().usePinned { recv(visitor, it.addressOf(0), page.size.convert(), 0) }
            head.encodeToByteArray().usePinned { send(visitor, it.addressOf(0), head.length.convert(), 0) }
            var sent = 0L
            page.usePinned { while (sent < bytes) sent += send(visitor, it.addressOf(0), minOf(bytes - sent, page.size.toLong()).convert(), 0).also { now -> if (now <= 0) return sent } }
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
    fun aFileJustOverTheLimitAndAnErrorAreNone() {
        val before = kept()
        asked("200 OK\r\nContent-Length: ${most + 1}", most + 1) { assertNull(it) }
        asked("404 Not Found\r\nContent-Length: 9", 9) { assertNull(it) }
        assertEquals(before, kept())
    }
}
