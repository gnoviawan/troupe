package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.workspace.MediaApi
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import java.net.URLDecoder
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred

/** `GET /fs/raw` over [files] as `src-tauri/src/web/fs_api/media_raw.rs` answers it. */
class FakeMediaHost {
    val files = ConcurrentHashMap<String, ByteArray>()

    /** The paths and offsets asked for. */
    val asked = CopyOnWriteArrayList<Pair<String, Long>>()

    @Volatile
    var away = false

    /** While it is there, what was asked waits for its answer. */
    @Volatile
    var answers: CompletableDeferred<Unit>? = null

    /** A file of Windows that another program holds open to write. */
    @Volatile
    var locked: String? = null

    /** Whether the next reads, one each, find their file locked; without one it goes by [locked]. */
    val lockedNext = ConcurrentLinkedQueue<Boolean>()

    /** The code an older computer refuses every request with. */
    @Volatile
    var refusal: String? = null
    val refused = AtomicInteger()

    val api = MediaApi(
        WorkspaceHttp { request ->
            val code = refusal
            when {
                away -> WsResult.Failed(RequestFailure.NotConnected)
                code != null -> WsResult.Err(WsError(WsErrorCode(code), "refused")).also { refused.incrementAndGet() }
                else -> WsResult.Ok(answer(request))
            }
        },
    )

    private suspend fun answer(request: HttpInvokeRequest): HttpInvokeReply {
        val query = request.path.substringAfter("/fs/raw?").split('&').associate { it.substringBefore('=') to URLDecoder.decode(it.substringAfter('='), "UTF-8") }
        val path = query.getValue("path")
        val offset = query.getValue("offset").toLong()
        asked += path to offset
        answers?.await()
        if (lockedNext.poll() ?: (path == locked)) return reply(500, """{"success":false,"error":"failed to read file","code":"READ_ERROR"}""".toByteArray())
        val file = files[path] ?: return reply(404, """{"success":false,"error":"file not found","code":"NOT_FOUND"}""".toByteArray())
        val from = offset.coerceAtMost(file.size.toLong()).toInt()
        val part = file.copyOfRange(from, minOf(file.size, from + query.getValue("length").toInt()))
        return when {
            from == 0 && part.size == file.size -> reply(200, part)
            part.isEmpty() -> reply(416, part, "bytes */${file.size}")
            else -> reply(206, part, "bytes $from-${from + part.size - 1}/${file.size}")
        }
    }

    private fun reply(status: Int, body: ByteArray, range: String? = null) =
        HttpInvokeReply(status, range?.let { mapOf("content-range" to it) }.orEmpty(), Base64.getEncoder().encodeToString(body))
}
