package dev.usetroupe.android.core.net.connect

/**
 * Sends one HTTP request for [ConnectClient]: [OkHttpTransport] on Android,
 * [NsUrlSessionTransport] on iOS. Cancelling the caller cancels the call.
 */
fun interface HttpTransport {
    suspend fun execute(request: HttpRequest): HttpOutcome
}

/** [body], when set, is sent as `application/json; charset=utf-8`. */
class HttpRequest(
    val method: String,
    val url: String,
    val headers: Map<String, String>,
    val body: String?,
) {
    override fun toString(): String = "HttpRequest($method $url)"
}

/** What came back: a reply of any status, or no reply at all. */
sealed interface HttpOutcome {
    class Reply(val status: Int, val body: String, val retryAfterHeader: String?) : HttpOutcome

    /** DNS, TLS, timeout, reset, or a reply whose body could not be read. */
    class Failed(val cause: Throwable) : HttpOutcome
}
