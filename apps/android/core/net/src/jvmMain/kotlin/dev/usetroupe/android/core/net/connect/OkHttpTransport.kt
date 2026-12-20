package dev.usetroupe.android.core.net.connect

import java.io.IOException
import java.time.Duration
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/** [HttpTransport] over OkHttp. Runs the call off the caller's thread; cancellation cancels the call. */
class OkHttpTransport(private val client: OkHttpClient = defaultHttpClient()) : HttpTransport {
    override suspend fun execute(request: HttpRequest): HttpOutcome {
        val builder = Request.Builder().url(request.url)
        builder.method(request.method, request.body?.toRequestBody(JSON_MEDIA_TYPE))
        for ((name, value) in request.headers) builder.header(name, value)
        return execute(builder.build())
    }

    private suspend fun execute(request: Request): HttpOutcome =
        suspendCancellableCoroutine { continuation ->
            val call = client.newCall(request)
            continuation.invokeOnCancellation { call.cancel() }
            call.enqueue(
                object : Callback {
                    override fun onFailure(call: Call, e: IOException) {
                        continuation.resume(HttpOutcome.Failed(e))
                    }

                    override fun onResponse(call: Call, response: Response) {
                        val outcome =
                            try {
                                response.use {
                                    HttpOutcome.Reply(
                                        status = it.code,
                                        body = it.body.string(),
                                        retryAfterHeader = it.headers[RETRY_AFTER_HEADER],
                                    )
                                }
                            } catch (e: IOException) {
                                HttpOutcome.Failed(e)
                            }
                        continuation.resume(outcome)
                    }
                }
            )
        }

    private companion object {
        const val RETRY_AFTER_HEADER = "Retry-After"
        val JSON_MEDIA_TYPE: MediaType = "application/json".toMediaType()
    }
}

private fun defaultHttpClient(): OkHttpClient =
    OkHttpClient.Builder()
        .connectTimeout(Duration.ofSeconds(10))
        .readTimeout(Duration.ofSeconds(20))
        .callTimeout(Duration.ofSeconds(25))
        .build()
