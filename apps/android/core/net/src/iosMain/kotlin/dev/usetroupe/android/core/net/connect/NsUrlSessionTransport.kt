package dev.usetroupe.android.core.net.connect

import dev.usetroupe.android.core.net.privateSessionConfiguration
import dev.usetroupe.android.core.net.toByteArray
import dev.usetroupe.android.core.net.toNSData
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine
import platform.Foundation.*

/** [HttpTransport] over `NSURLSession`, with the Android client's timeouts. Cancellation cancels the task. */
class NsUrlSessionTransport(private val session: NSURLSession = defaultSession()) : HttpTransport {
    override suspend fun execute(request: HttpRequest): HttpOutcome = suspendCancellableCoroutine { continuation ->
        val url = NSURL.URLWithString(request.url)
        if (url == null) {
            continuation.resume(HttpOutcome.Failed(IllegalArgumentException("invalid request URL")))
            return@suspendCancellableCoroutine
        }
        val nsRequest = NSMutableURLRequest.requestWithURL(url)
        nsRequest.HTTPMethod = request.method
        request.body?.let { body ->
            nsRequest.HTTPBody = body.encodeToByteArray().toNSData()
            nsRequest.setValue("application/json; charset=utf-8", forHTTPHeaderField = "Content-Type")
        }
        for ((name, value) in request.headers) nsRequest.setValue(value, forHTTPHeaderField = name)
        val task = session.dataTaskWithRequest(nsRequest) { data, response, error ->
            val reply = response as? NSHTTPURLResponse
            val outcome = when {
                error != null -> HttpOutcome.Failed(NsUrlSessionException(error.code, error.localizedDescription))
                reply == null -> HttpOutcome.Failed(NsUrlSessionException(0, "not an HTTP response"))
                else -> HttpOutcome.Reply(
                    status = reply.statusCode.toInt(),
                    body = data?.toByteArray()?.decodeToString().orEmpty(),
                    retryAfterHeader = reply.valueForHTTPHeaderField("Retry-After"),
                )
            }
            continuation.resume(outcome)
        }
        continuation.invokeOnCancellation { task.cancel() }
        task.resume()
    }
}

/** An `NSURLErrorDomain` failure: no HTTP reply. */
class NsUrlSessionException(val code: Long, message: String) : Exception(message)

private fun defaultSession(): NSURLSession {
    val configuration = privateSessionConfiguration()
    configuration.timeoutIntervalForRequest = 20.0
    configuration.timeoutIntervalForResource = 25.0
    return NSURLSession.sessionWithConfiguration(configuration)
}
