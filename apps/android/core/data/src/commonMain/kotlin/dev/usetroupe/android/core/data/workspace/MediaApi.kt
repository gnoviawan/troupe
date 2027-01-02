package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.BytesOutcome
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull

/** What one read of a picture or video on the computer came back with. */
sealed interface MediaRead {
    /** [bytes] from [offset] of a file of [size]; empty when the file ends before [offset]. */
    class Window(val bytes: ByteArray, val offset: Long, val size: Long) : MediaRead

    data object NotFound : MediaRead

    /** The computer sends no file above [limit]; both are null when it did not say. */
    data class TooLarge(val size: Long?, val limit: Long?) : MediaRead

    /** No picture or video, or the computer may not read it. Asking again gives the same answer. */
    data class Refused(val code: String) : MediaRead

    /** Another program has it open: on Windows a file that is still being written cannot be read. */
    data object Locked : MediaRead

    /** The computer's Troupe is older than this way of reading a file. */
    data object TooOld : MediaRead

    /** No answer. Asking again can help. */
    data object Unreachable : MediaRead
}

/**
 * `GET /fs/raw?path=&offset=&length=` over `http.invoke` (`src-tauri/src/web/fs_api/media_raw.rs`):
 * the bytes of a picture or video on the computer, on every route this phone reaches it by. One
 * answer holds at most 3 MiB (`HTTP_INVOKE_MAX_RESPONSE_BYTES`), so a file comes in windows. Paths
 * are absolute, and the host refuses one with a `..` in it.
 */
class MediaApi(private val http: WorkspaceHttp) {
    suspend fun window(path: String, offset: Long, length: Int): MediaRead {
        val query = listOf("path" to path, "offset" to offset.toString(), "length" to length.toString())
        return when (val outcome = http.getBytes("/fs/raw", query)) {
            is BytesOutcome.Unreachable -> MediaRead.Unreachable
            is BytesOutcome.Refused -> when {
                outcome.code in PASSING -> MediaRead.Unreachable
                isTooOld(outcome.code) || outcome.code == ANSWER_TOO_LARGE -> MediaRead.TooOld
                else -> MediaRead.Refused(outcome.code)
            }
            is BytesOutcome.Response -> read(outcome, offset)
        }
    }

    private fun read(answer: BytesOutcome.Response, offset: Long): MediaRead {
        // `bytes 0-99/1234`, and `bytes */1234` past the end.
        val size = answer.header("content-range")?.substringAfterLast('/')?.toLongOrNull()
        return when (answer.status) {
            // A window that covers the whole file is answered as the file itself.
            200 -> MediaRead.Window(answer.body, 0, answer.body.size.toLong())
            206 -> if (size == null) MediaRead.Refused(WorkspaceCodes.MALFORMED) else MediaRead.Window(answer.body, offset, size)
            416 -> MediaRead.Window(ByteArray(0), offset, size ?: 0)
            else -> failure(answer)
        }
    }

    private fun failure(answer: BytesOutcome.Response): MediaRead {
        val body = runCatching { IpcClient.JSON.parseToJsonElement(answer.body.decodeToString()) as? JsonObject }.getOrNull()
        return when (val code = (body?.get("code") as? JsonPrimitive)?.contentOrNull ?: "HTTP_${answer.status}") {
            "NOT_FOUND" -> MediaRead.NotFound
            "FILE_TOO_LARGE" -> MediaRead.TooLarge(body?.long("size"), body?.long("limit"))
            "READ_ERROR" -> MediaRead.Locked
            else -> MediaRead.Refused(code)
        }
    }

    private fun BytesOutcome.Response.header(name: String): String? =
        headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value

    private fun JsonObject.long(key: String): Long? = (this[key] as? JsonPrimitive)?.longOrNull

    private companion object {
        /**
         * A window always fits an answer, so this is a computer that sent the whole file: it bridges
         * requests (#2813) and does not know windows yet (#3068).
         */
        const val ANSWER_TOO_LARGE = "HTTP_INVOKE_TOO_LARGE"

        /** `src-tauri/src/web/router/http_bridge.rs`: the computer was busy or starting, not unwilling. */
        val PASSING = setOf("HTTP_INVOKE_TIMED_OUT", "HTTP_INVOKE_UNAVAILABLE", "HTTP_INVOKE_FAILED")
    }
}
