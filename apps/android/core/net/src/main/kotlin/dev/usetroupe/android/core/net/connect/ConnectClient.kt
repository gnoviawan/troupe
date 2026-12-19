package dev.usetroupe.android.core.net.connect

import java.io.IOException
import java.time.Duration
import java.util.Base64
import java.util.UUID
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.Serializable
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/**
 * Client for the Troupe Connect control plane: browser-poll sign-in, account, fleet,
 * enrollment grants and logout.
 *
 * Wire shapes come from the Worker (`infra/connect/src/app.ts`, `oauth.ts`, `types.ts`) and
 * from the React client (`src/renderer/lib/troupe-connect/client.ts`).
 *
 * The session token is never stored here and never logged: the caller saves it (storage unit)
 * and passes it to each authenticated call. Request headers are not included in any message
 * this client produces.
 */
class ConnectClient(
    connectUrl: String = DEFAULT_CONNECT_URL,
    private val httpClient: OkHttpClient = defaultHttpClient(),
    private val json: Json = defaultJson(),
    /** Injectable wall clock, used for the DPoP `iat` claim. */
    private val clock: () -> Long = System::currentTimeMillis,
) {
    /** Connect origin, without a trailing slash. */
    val baseUrl: String = normalizeConnectBaseUrl(connectUrl)

    private val base: HttpUrl = baseUrl.toHttpUrl()

    /** `GET /v1/meta` (`infra/connect/src/app.ts:283-292`). Public. */
    suspend fun meta(): ConnectResult<ConnectMeta> =
        when (val reply = request("GET", urlFor("/v1/meta"))) {
            is ConnectResult.Failure -> reply
            is ConnectResult.Success -> parse(reply.value) { json.decodeFromString<ConnectMeta>(it) }
        }

    /**
     * Starts browser-poll sign-in (`POST /v1/auth/poll`, `infra/connect/src/app.ts:326-328`,
     * `oauth.ts:216-245`). Open [SignInStart.startUrl] in a Custom Tab, then poll with
     * [pollSignIn] every 1.5 s and immediately on `onResume`. The poll lives 10 minutes.
     */
    suspend fun startSignIn(): ConnectResult<SignInStart> {
        val reply =
            when (val result = request("POST", urlFor("/v1/auth/poll"), body = "{}")) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return parse(reply) { body ->
            val created = json.decodeFromString<PollCreatedDto>(body)
            val startUrl =
                base.newBuilder()
                    .addPathSegments("v1/auth/github/start")
                    .addQueryParameter("poll_ticket", created.startTicket)
                    .build()
                    .toString()
            SignInStart(
                pollId = created.pollId,
                pollSecret = created.pollSecret,
                startUrl = startUrl,
                expiresAtMs = created.expiresAtMs,
            )
        }
    }

    /**
     * Claims one poll answer (`GET /v1/auth/poll/{id}`, `infra/connect/src/oauth.ts:594-672`).
     * [PollState.Authenticated] is a one-time claim; a transport or 5xx failure may be retried
     * until the caller's 240 s deadline, as the React loop does (`client.ts:399-476`).
     */
    suspend fun pollSignIn(pollId: String, pollSecret: String): ConnectResult<PollState> {
        val url =
            base.newBuilder()
                .addPathSegments("v1/auth/poll")
                .addPathSegment(pollId)
                .build()
        val reply =
            when (
                val result =
                    request("GET", url, headers = mapOf(POLL_SECRET_HEADER to pollSecret))
            ) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return pollStateFrom(reply)
    }

    /** `GET /v1/me` (`infra/connect/src/app.ts:457-473`). */
    suspend fun me(sessionToken: String): ConnectResult<ConnectAccount> {
        val reply =
            when (val result = request("GET", urlFor("/v1/me"), token = sessionToken)) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return parse(reply) { body ->
            val dto = json.decodeFromString<MeDto>(body)
            ConnectAccount(
                user = dto.user,
                entitlement = dto.entitlement.copy(activeHosts = dto.activeHosts),
                activeHosts = dto.activeHosts,
                issuerPublicSpki = dto.issuerPublicSpki,
            )
        }
    }

    /**
     * `GET /v1/fleet` (`infra/connect/src/app.ts:475-546`). Hosts keep the server's order and
     * each host keeps its route order, relay last.
     */
    suspend fun fleet(sessionToken: String): ConnectResult<ConnectFleet> {
        val reply =
            when (val result = request("GET", urlFor("/v1/fleet"), token = sessionToken)) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return parse(reply) { json.decodeFromString<ConnectFleet>(it) }
    }

    /**
     * Mints a five-minute enrollment grant for [hostId] bound to the device key behind
     * [signer] (`POST /v1/grants`, `infra/connect/src/app.ts:549-594`,
     * `infra/connect/src/crypto.ts:130-173`). Use the grant at once as the `connectGrant`
     * secret in `authenticate`.
     */
    suspend fun createGrant(
        sessionToken: String,
        hostId: String,
        signer: DpopSigner,
    ): ConnectResult<EnrollmentGrant> {
        val dpop =
            try {
                buildDpopProof(signer)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                return ConnectResult.Failure(ConnectError.Protocol("Could not sign the DPoP proof", e))
            }
        val body = buildJsonObject { put("hostId", hostId) }.toString()
        val reply =
            when (
                val result =
                    request(
                        method = "POST",
                        url = urlFor("/v1/grants"),
                        token = sessionToken,
                        body = body,
                        headers = mapOf(DPOP_HEADER to dpop),
                    )
            ) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return parse(reply) { json.decodeFromString<EnrollmentGrant>(it) }
    }

    /** `POST /v1/auth/logout` (`infra/connect/src/app.ts:449-455`). Revokes the session. */
    suspend fun logout(sessionToken: String): ConnectResult<Unit> {
        val reply =
            when (val result = request("POST", urlFor("/v1/auth/logout"), token = sessionToken, body = "{}")) {
                is ConnectResult.Failure -> return result
                is ConnectResult.Success -> result.value
            }
        return if (reply.status in 200..299) {
            ConnectResult.Success(Unit)
        } else {
            ConnectResult.Failure(errorFor(reply))
        }
    }

    /**
     * DPoP claims and signature (`infra/connect/src/crypto.ts:130-173`): the header is
     * `<b64url(claims)>.<b64url(P1363 signature)>` over `troupe-connect-dpop-v1\n<claims>`.
     */
    private suspend fun buildDpopProof(signer: DpopSigner): String {
        val claims =
            buildJsonObject {
                put("jti", UUID.randomUUID().toString())
                put("htm", "POST")
                put("htu", "/v1/grants")
                put("iat", clock())
                put("publicSpki", signer.publicSpki)
            }.toString()
        val encodedClaims = base64Url(claims.toByteArray(Charsets.UTF_8))
        val signature = signer.sign("$DPOP_TRANSCRIPT_PREFIX\n$encodedClaims")
        return "$encodedClaims.$signature"
    }

    private fun pollStateFrom(reply: HttpReply): ConnectResult<PollState> {
        if (reply.status == 410) {
            // Cancelled or aged out: the Worker deletes the poll and answers 410
            // (oauth.ts:626-632), and a failed claim is 410 POLL_SESSION_UNUSABLE (oauth.ts:640-648).
            // A future explicit cancellation/denial code keeps the same status.
            val code = errorBody(reply)?.code
            return ConnectResult.Success(
                if (code == "POLL_DENIED" || code == "POLL_CANCELLED") {
                    PollState.Denied
                } else {
                    PollState.Expired
                }
            )
        }
        if (reply.status !in 200..299) return ConnectResult.Failure(errorFor(reply))
        val dto =
            try {
                json.decodeFromString<PollDto>(reply.body)
            } catch (e: Exception) {
                return ConnectResult.Failure(
                    ConnectError.Protocol("Unexpected sign-in reply from Troupe Connect", e)
                )
            }
        return when (dto.status) {
            "pending" -> ConnectResult.Success(PollState.Pending)
            "authenticated" -> {
                val token = dto.sessionToken
                val issuer = dto.issuerPublicSpki
                val user = dto.user
                val entitlement = dto.entitlement
                if (token == null || issuer == null || user == null || entitlement == null) {
                    ConnectResult.Failure(
                        ConnectError.Protocol("Sign-in completed without a usable session")
                    )
                } else {
                    ConnectResult.Success(
                        PollState.Authenticated(
                            ConnectSession(
                                sessionToken = token,
                                issuerPublicSpki = issuer,
                                user = user,
                                entitlement = entitlement,
                            )
                        )
                    )
                }
            }
            "denied", "cancelled" -> ConnectResult.Success(PollState.Denied)
            "failed" ->
                when (dto.code) {
                    "POLL_EXPIRED", "POLL_SESSION_UNUSABLE" -> ConnectResult.Success(PollState.Expired)
                    "POLL_DENIED", "POLL_CANCELLED" -> ConnectResult.Success(PollState.Denied)
                    else ->
                        ConnectResult.Failure(
                            ConnectError.Protocol(
                                "Sign-in failed in the browser (code ${dto.code ?: "unknown"})"
                            )
                        )
                }
            else ->
                ConnectResult.Failure(
                    ConnectError.Protocol("Unexpected sign-in status from Troupe Connect")
                )
        }
    }

    private suspend fun request(
        method: String,
        url: HttpUrl,
        token: String? = null,
        body: String? = null,
        headers: Map<String, String> = emptyMap(),
    ): ConnectResult<HttpReply> {
        val builder = Request.Builder().url(url)
        builder.method(method, body?.toRequestBody(JSON_MEDIA_TYPE))
        if (token != null) builder.header(AUTHORIZATION_HEADER, "Bearer $token")
        for ((name, value) in headers) builder.header(name, value)
        return execute(builder.build())
    }

    /**
     * Runs the call off the caller's thread and turns every transport failure into a typed
     * [ConnectError.Network]. Cancellation cancels the OkHttp call.
     */
    private suspend fun execute(request: Request): ConnectResult<HttpReply> =
        suspendCancellableCoroutine { continuation ->
            val call = httpClient.newCall(request)
            continuation.invokeOnCancellation { call.cancel() }
            call.enqueue(
                object : Callback {
                    override fun onFailure(call: Call, e: IOException) {
                        continuation.resume(ConnectResult.Failure(ConnectError.Network(e)))
                    }

                    override fun onResponse(call: Call, response: Response) {
                        val result =
                            try {
                                response.use {
                                    ConnectResult.Success(
                                        HttpReply(
                                            status = it.code,
                                            body = it.body.string(),
                                            retryAfterHeader = it.headers[RETRY_AFTER_HEADER],
                                        )
                                    )
                                }
                            } catch (e: IOException) {
                                ConnectResult.Failure(ConnectError.Network(e))
                            }
                        continuation.resume(result)
                    }
                }
            )
        }

    private fun <T> parse(reply: HttpReply, decode: (String) -> T): ConnectResult<T> {
        if (reply.status !in 200..299) return ConnectResult.Failure(errorFor(reply))
        return try {
            ConnectResult.Success(decode(reply.body))
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            ConnectResult.Failure(ConnectError.Protocol("Unexpected reply from Troupe Connect", e))
        }
    }

    private fun errorFor(reply: HttpReply): ConnectError {
        val error = errorBody(reply)
        val code = error?.code?.takeIf { it.isNotBlank() } ?: "CONNECT_ERROR"
        val detail = error?.error
        return when (reply.status) {
            401 -> ConnectError.Unauthorized(code, detail)
            403 -> ConnectError.Forbidden(code, detail)
            404 -> ConnectError.NotFound(code, detail)
            429 -> ConnectError.RateLimited(reply.retryAfterSeconds)
            in 500..599 -> ConnectError.ServerError(reply.status, detail)
            else -> ConnectError.Refused(reply.status, code, detail)
        }
    }

    private fun errorBody(reply: HttpReply): ErrorDto? =
        try {
            json.decodeFromString<ErrorDto>(reply.body)
        } catch (e: Exception) {
            null
        }

    private fun urlFor(path: String): HttpUrl =
        base.newBuilder().addPathSegments(path.removePrefix("/")).build()

    private class HttpReply(
        val status: Int,
        val body: String,
        val retryAfterHeader: String?,
    ) {
        val retryAfterSeconds: Long? get() = retryAfterHeader?.trim()?.toLongOrNull()
    }

    @Serializable
    private data class PollCreatedDto(
        val pollId: String,
        val pollSecret: String,
        val startTicket: String,
        val expiresAtMs: Long,
    )

    @Serializable
    private data class PollDto(
        val status: String,
        val sessionToken: String? = null,
        val issuerPublicSpki: String? = null,
        val user: ConnectUser? = null,
        val entitlement: ConnectEntitlement? = null,
        val code: String? = null,
        val error: String? = null,
    )

    @Serializable
    private data class MeDto(
        val user: ConnectUser,
        val entitlement: ConnectEntitlement,
        val activeHosts: Int = 0,
        val issuerPublicSpki: String,
    )

    @Serializable
    private data class ErrorDto(val error: String? = null, val code: String? = null)

    private companion object {
        const val AUTHORIZATION_HEADER = "Authorization"
        const val POLL_SECRET_HEADER = "X-Troupe-Poll-Secret"
        const val DPOP_HEADER = "X-Troupe-Dpop"
        const val RETRY_AFTER_HEADER = "Retry-After"
        const val DPOP_TRANSCRIPT_PREFIX = "troupe-connect-dpop-v1"
    }
}

private val JSON_MEDIA_TYPE: MediaType = "application/json".toMediaType()

private fun defaultHttpClient(): OkHttpClient =
    OkHttpClient.Builder()
        .connectTimeout(Duration.ofSeconds(10))
        .readTimeout(Duration.ofSeconds(20))
        .callTimeout(Duration.ofSeconds(25))
        .build()

private fun defaultJson(): Json =
    Json {
        ignoreUnknownKeys = true
        explicitNulls = false
        encodeDefaults = true
    }

private fun base64Url(bytes: ByteArray): String =
    Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
