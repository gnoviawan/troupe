package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsMethods
import kotlin.io.encoding.Base64

/**
 * The host's workspace HTTP routes (files, git and search under `/fs/`, `/git/` and `/search/`) for this phone, sent as
 * `http.invoke` inside the `/ws` connection the app already holds (`ws/http_bridge.rs`).
 *
 * The same path serves every route the phone uses. On the encrypted Connect relay a plaintext
 * request would be refused at the edge, and on a direct or tunnel route the socket is already
 * signed in as this device, so there is one sign-in and one transport. The host replays the
 * request through its own router as the socket's device (`src-tauri/src/web/ws/http_invoke.rs`),
 * so the route guards and the command ledger run as they do for a direct request.
 */
class WorkspaceHttp(private val send: suspend (HttpInvokeRequest) -> WsResult<HttpInvokeReply>) {
    suspend fun get(route: String, query: List<Pair<String, String?>> = emptyList()): HttpOutcome =
        call(HttpInvokeRequest(method = "GET", path = route + queryString(query), headers = ACCEPT_JSON))

    /** A `GET` whose answer is a file's bytes, which text would break. */
    suspend fun getBytes(route: String, query: List<Pair<String, String?>> = emptyList()): BytesOutcome =
        callBytes(HttpInvokeRequest(method = "GET", path = route + queryString(query)))

    /**
     * A JSON `POST`. [commandId] goes out as `X-Command-Id`, so the host's ledger answers a resend
     * of the same write with the first answer instead of running it twice
     * (`src/renderer/lib/ipc/http.ts` ledgered writes).
     */
    suspend fun post(route: String, json: String, commandId: String? = null): HttpOutcome {
        val headers = buildMap {
            putAll(ACCEPT_JSON)
            put("content-type", "application/json")
            if (commandId != null) put("x-command-id", commandId)
        }
        return call(
            HttpInvokeRequest(
                method = "POST",
                path = route,
                headers = headers,
                bodyB64 = Base64.encode(json.encodeToByteArray()),
            ),
        )
    }

    private suspend fun call(request: HttpInvokeRequest): HttpOutcome = when (val outcome = callBytes(request)) {
        is BytesOutcome.Response -> HttpOutcome.Response(outcome.status, outcome.headers, outcome.body.decodeToString())
        is BytesOutcome.Refused -> HttpOutcome.Refused(outcome.code, outcome.message)
        is BytesOutcome.Unreachable -> HttpOutcome.Unreachable(outcome.failure)
    }

    private suspend fun callBytes(request: HttpInvokeRequest): BytesOutcome = when (val result = send(request)) {
        is WsResult.Ok -> runCatching { Base64.decode(result.value.bodyB64) }.getOrNull()
            ?.let { BytesOutcome.Response(result.value.status, result.value.headers, it) }
            ?: BytesOutcome.Unreachable(RequestFailure.Malformed)
        is WsResult.Err -> BytesOutcome.Refused(result.error.code.value, result.error.message)
        is WsResult.Failed -> BytesOutcome.Unreachable(result.failure)
    }

    companion object {
        private val ACCEPT_JSON = mapOf("accept" to "application/json")

        /** Over this connection's `/ws`, on whichever route it holds. */
        fun over(connection: HostConnection): WorkspaceHttp =
            WorkspaceHttp { connection.request(WsMethods.HttpInvoke, it) }

        /** `?a=1&b=2` with each value percent-encoded as `encodeURIComponent` does; null values are left out. */
        fun queryString(query: List<Pair<String, String?>>): String {
            val parts = query.mapNotNull { (key, value) -> value?.let { "${encode(key)}=${encode(it)}" } }
            return if (parts.isEmpty()) "" else parts.joinToString("&", prefix = "?")
        }

        private const val UNRESERVED = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.!~*'()"
        private const val HEX = "0123456789ABCDEF"

        fun encode(value: String): String = buildString {
            for (byte in value.encodeToByteArray()) {
                val c = byte.toInt() and 0xFF
                if (c < 0x80 && UNRESERVED.indexOf(c.toChar()) >= 0) {
                    append(c.toChar())
                } else {
                    append('%').append(HEX[c shr 4]).append(HEX[c and 0x0F])
                }
            }
        }
    }
}

/** What one workspace request came back with. */
sealed interface HttpOutcome {
    /** The route answered; [body] is its text (the routes answer JSON). */
    data class Response(val status: Int, val headers: Map<String, String>, val body: String) : HttpOutcome

    /** The host refused the bridged request before a route ran (`HTTP_INVOKE_*`, `DEVICE_REVOKED`). */
    data class Refused(val code: String, val message: String) : HttpOutcome

    /** No answer reached the phone. */
    data class Unreachable(val failure: RequestFailure) : HttpOutcome
}

/** [HttpOutcome] with the answer's bytes as they came. */
sealed interface BytesOutcome {
    class Response(val status: Int, val headers: Map<String, String>, val body: ByteArray) : BytesOutcome

    data class Refused(val code: String, val message: String) : BytesOutcome

    data class Unreachable(val failure: RequestFailure) : BytesOutcome
}
