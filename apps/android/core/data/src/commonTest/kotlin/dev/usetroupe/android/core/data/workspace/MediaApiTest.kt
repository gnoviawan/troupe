package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlinx.coroutines.test.runTest

/** `GET /fs/raw` as `src-tauri/src/web/fs_api/media_raw.rs` answers it through `http.invoke`. */
class MediaApiTest {
    private var reply: WsResult<HttpInvokeReply> = WsResult.Failed(RequestFailure.NotConnected)
    private val sent = mutableListOf<HttpInvokeRequest>()
    private val api = MediaApi(
        WorkspaceHttp {
            sent += it
            reply
        },
    )

    /** The first bytes of a PNG: they are no text, so an answer read as text would change them. */
    private val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0xFF.toByte())

    private fun answers(status: Int, body: ByteArray, headers: Map<String, String> = emptyMap()) {
        reply = WsResult.Ok(HttpInvokeReply(status, headers, Base64.encode(body)))
    }

    private fun refuses(status: Int, json: String) = answers(status, json.encodeToByteArray())

    @Test
    fun `a window names the path and the bytes and says how big the file is`() = runTest {
        answers(206, png, mapOf("content-range" to "bytes 512-522/90000", "content-type" to "image/png"))

        val window = assertIs<MediaRead.Window>(api.window("/work/alpha/sales chart.png", 512, 11))

        assertEquals("GET /fs/raw?path=%2Fwork%2Falpha%2Fsales%20chart.png&offset=512&length=11", sent.single().let { "${it.method} ${it.path}" })
        assertContentEquals(png, window.bytes)
        assertEquals(512L to 90_000L, window.offset to window.size)
    }

    @Test
    fun `a small file comes whole`() = runTest {
        answers(200, png)
        val window = assertIs<MediaRead.Window>(api.window("/work/a.png", 0, 512 * 1024))
        assertContentEquals(png, window.bytes)
        assertEquals(0L to 11L, window.offset to window.size)
    }

    @Test
    fun `a file that got shorter answers its new size`() = runTest {
        answers(416, ByteArray(0), mapOf("content-range" to "bytes */40"))
        val window = assertIs<MediaRead.Window>(api.window("/work/a.png", 4_000, 4_096))
        assertEquals(0 to 40L, window.bytes.size to window.size)
    }

    @Test
    fun `each failure is told apart`() = runTest {
        refuses(404, """{"success":false,"error":"file not found","code":"NOT_FOUND"}""")
        assertEquals(MediaRead.NotFound, api.window("/work/a.png", 0, 1))

        refuses(413, """{"success":false,"error":"file too large","code":"FILE_TOO_LARGE","size":30000000,"limit":26214400}""")
        assertEquals(MediaRead.TooLarge(30_000_000, 26_214_400), api.window("/work/a.png", 0, 1))

        refuses(415, """{"success":false,"error":"unsupported","code":"UNSUPPORTED_MEDIA"}""")
        assertEquals(MediaRead.Refused("UNSUPPORTED_MEDIA"), api.window("/work/a.txt", 0, 1))

        refuses(500, """{"success":false,"error":"failed to read file","code":"READ_ERROR"}""")
        assertEquals(MediaRead.Locked, api.window("/work/a.png", 0, 1))

        refuses(502, "<html>bad gateway</html>")
        assertEquals(MediaRead.Refused("HTTP_502"), api.window("/work/a.png", 0, 1))
    }

    @Test
    fun `no answer can be asked again and a refusal cannot`() = runTest {
        assertEquals(MediaRead.Unreachable, api.window("/work/a.png", 0, 1))

        reply = WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_TIMED_OUT"), "too slow"))
        assertEquals(MediaRead.Unreachable, api.window("/work/a.png", 0, 1))

        reply = WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_INVALID"), "not a request"))
        assertEquals(MediaRead.Refused("HTTP_INVOKE_INVALID"), api.window("/work/a.png", 0, 1))
    }

    /** v0.7.0 has no `http.invoke` (`ws/dispatch.rs`), a later one refuses the route or sends the whole file at once. */
    @Test
    fun `a computer older than the phone is told apart`() = runTest {
        listOf("not_implemented", "HTTP_INVOKE_ROUTE_REFUSED", "HTTP_INVOKE_TOO_LARGE").forEach { code ->
            reply = WsResult.Err(WsError(WsErrorCode(code), "`http.invoke` is not implemented by this server"))
            assertEquals(MediaRead.TooOld, api.window("/work/a.png", 0, 1), code)
        }
    }
}
