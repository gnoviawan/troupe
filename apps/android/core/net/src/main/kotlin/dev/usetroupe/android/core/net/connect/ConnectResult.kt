package dev.usetroupe.android.core.net.connect

/**
 * Outcome of one Connect API call.
 *
 * Expected failures are values, not exceptions: an HTTP refusal, a rate limit, a dropped
 * connection or an unparseable reply all come back as [Failure] carrying a [ConnectError], so
 * callers never catch `IOException` or `SerializationException` for normal operation. The only
 * exception that leaves the client is [kotlinx.coroutines.CancellationException].
 */
sealed interface ConnectResult<out T> {
    data class Success<T>(val value: T) : ConnectResult<T>

    data class Failure(val error: ConnectError) : ConnectResult<Nothing>
}

/**
 * The Worker's error `code`s mapped to a typed failure (`infra/connect/src/app.ts`,
 * `infra/connect/src/oauth.ts`, `infra/connect/src/worker.ts`). Messages never contain the
 * session token, the poll secret or a connect grant.
 */
sealed class ConnectError(message: String, cause: Throwable? = null) : Exception(message, cause) {
    /**
     * HTTP 401. The `tcs_` session is missing, invalid or expired (`UNAUTHORIZED`), or a DPoP
     * proof was refused (`DPOP_INVALID`, `DPOP_REPLAY`). The caller must sign in again.
     */
    class Unauthorized(val code: String, val serverMessage: String?) :
        ConnectError(describeError(serverMessage, "Troupe Connect rejected the session", code))

    /** HTTP 403. The account may not act on the resource (`FORBIDDEN`, `E2EE_ONLY`). */
    class Forbidden(val code: String, val serverMessage: String?) :
        ConnectError(describeError(serverMessage, "Troupe Connect refused this account", code))

    /** HTTP 404. The host is not on this account (`HOST_NOT_FOUND`). */
    class NotFound(val code: String, val serverMessage: String?) :
        ConnectError(describeError(serverMessage, "Troupe Connect did not find the resource", code))

    /**
     * HTTP 429 with the Worker's `Retry-After` seconds (default 30 on the relay edge,
     * `infra/connect/src/worker.ts:311-320`). [retryAfterSeconds] is null when the header is
     * absent or not an integer.
     */
    class RateLimited(val retryAfterSeconds: Long?) :
        ConnectError(
            if (retryAfterSeconds != null) {
                "Troupe Connect is rate limited; retry after ${retryAfterSeconds}s"
            } else {
                "Troupe Connect is rate limited"
            }
        )

    /** Any other 4xx refusal (`INVALID_REQUEST`, `DPOP_REQUIRED`, ...). */
    class Refused(val status: Int, val code: String, val serverMessage: String?) :
        ConnectError(describeError(serverMessage, "Troupe Connect refused the request", code))

    /** HTTP 5xx. Retryable with backoff. */
    class ServerError(val status: Int, val serverMessage: String?) :
        ConnectError(
            "Troupe Connect failed with HTTP $status" +
                (serverMessage?.takeIf { it.isNotBlank() }?.let { ": $it" } ?: "")
        )

    /** No HTTP reply: DNS, TLS, timeout, reset. Retryable with backoff. */
    class Network(cause: Throwable) : ConnectError("Could not reach Troupe Connect", cause)

    /** A 2xx reply this client could not parse, or a DPoP proof that could not be signed. */
    class Protocol(reason: String, cause: Throwable? = null) : ConnectError(reason, cause)
}

private fun describeError(serverMessage: String?, fallback: String, code: String): String {
    val detail = serverMessage?.takeIf { it.isNotBlank() } ?: fallback
    return "$detail (code $code)"
}
