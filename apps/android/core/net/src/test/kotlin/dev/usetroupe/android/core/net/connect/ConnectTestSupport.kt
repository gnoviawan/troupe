package dev.usetroupe.android.core.net.connect

import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import org.junit.After
import org.junit.Before

internal const val FIXED_NOW_MS = 1_700_000_000_000L

internal fun <T> ConnectResult<T>.successOrFail(): T =
    when (this) {
        is ConnectResult.Success -> value
        is ConnectResult.Failure ->
            throw AssertionError(
                "expected success, got ${error::class.simpleName}: ${error.message}"
            )
    }

internal fun <T> ConnectResult<T>.errorOrFail(): ConnectError =
    when (this) {
        is ConnectResult.Success -> throw AssertionError("expected a failure, got $value")
        is ConnectResult.Failure -> error
    }

/** Records the transcript it is asked to sign, so tests can assert the DPoP input. */
internal class RecordingSigner(
    override val publicSpki: String = "device-spki",
    private val signature: String = "raw-signature-b64url",
) : DpopSigner {
    var signingInput: String? = null
        private set

    override suspend fun sign(signingInput: String): String {
        this.signingInput = signingInput
        return signature
    }
}

/** MockWebServer lifecycle plus the request/response helpers every Connect test needs. */
abstract class ConnectMockServerTest {
    protected lateinit var server: MockWebServer

    @Before
    fun startMockServer() {
        server = MockWebServer()
        server.start()
    }

    @After
    fun stopMockServer() {
        server.close()
    }

    protected fun client(clock: () -> Long = { FIXED_NOW_MS }): ConnectClient =
        ConnectClient(connectUrl = server.url("/").toString(), clock = clock)

    protected fun enqueue(
        code: Int,
        body: String,
        headers: Map<String, String> = emptyMap(),
    ) {
        val builder =
            MockResponse.Builder()
                .code(code)
                .setHeader("Content-Type", "application/json")
                .body(body)
        for ((name, value) in headers) builder.setHeader(name, value)
        server.enqueue(builder.build())
    }

    protected fun takeRequest(): RecordedRequest = server.takeRequest()
}

/** The request body as UTF-8; fails the test rather than the cast when there is none. */
internal fun RecordedRequest.bodyText(): String = checkNotNull(body) { "request has no body" }.utf8()
