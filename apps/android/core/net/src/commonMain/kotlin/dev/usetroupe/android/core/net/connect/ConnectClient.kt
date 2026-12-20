package dev.usetroupe.android.core.net.connect

import dev.usetroupe.android.core.net.WebUrl
import dev.usetroupe.android.core.net.crypto.ConnectDpop
import dev.usetroupe.android.core.net.crypto.DeviceSigner
import dev.usetroupe.android.core.net.epochMillis
import dev.usetroupe.android.core.net.ioDispatcher
import dev.usetroupe.android.core.net.parseWebUrl
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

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
    private val http: HttpTransport,
    private val json: Json = defaultJson(),
    /** Injectable wall clock, used for the DPoP `iat` claim. */
    private val clock: () -> Long = ::epochMillis,
) {
    /** Connect origin, without a trailing slash. */
    val baseUrl: String = normalizeConnectBaseUrl(connectUrl)

    private val base: WebUrl = parseWebUrl(baseUrl) ?: throw IllegalArgumentException("Connect URL is not an http(s) URL")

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
                base.withPath(listOf("v1", "auth", "github", "start"), listOf("poll_ticket" to created.startTicket))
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
        val url = base.withPath(listOf("v1", "auth", "poll", pollId))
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
     *
     * The proof comes from `core.net.crypto.ConnectDpop`, so the wire bytes match every other
     * Troupe client. Signing runs on the IO dispatcher: an Android Keystore key signs off the
     * caller's thread.
     */
    suspend fun createGrant(
        sessionToken: String,
        hostId: String,
        signer: DeviceSigner,
    ): ConnectResult<EnrollmentGrant> {
        val dpop =
            try {
                withContext(ioDispatcher) {
                    ConnectDpop.header(signer, method = "POST", urlOrPath = GRANT_PATH, timestampMs = clock())
                }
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
                        url = urlFor(GRANT_PATH),
                        token = sessionToken,
                        body = body,
                        headers = mapOf(ConnectDpop.HEADER to dpop),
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
        url: WebUrl,
        token: String? = null,
        body: String? = null,
        headers: Map<String, String> = emptyMap(),
    ): ConnectResult<HttpReply> {
        val allHeaders = LinkedHashMap<String, String>()
        if (token != null) allHeaders[AUTHORIZATION_HEADER] = "Bearer $token"
        allHeaders.putAll(headers)
        return when (val outcome = http.execute(HttpRequest(method, url.toString(), allHeaders, body))) {
            is HttpOutcome.Reply -> ConnectResult.Success(HttpReply(outcome.status, outcome.body, outcome.retryAfterHeader))
            is HttpOutcome.Failed -> ConnectResult.Failure(ConnectError.Network(outcome.cause))
        }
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

    private fun urlFor(path: String): WebUrl = base.withPath(path.removePrefix("/").split('/'))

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
        const val RETRY_AFTER_HEADER = "Retry-After"
        const val GRANT_PATH = "/v1/grants"
    }
}

private fun defaultJson(): Json =
    Json {
        ignoreUnknownKeys = true
        explicitNulls = false
        encodeDefaults = true
    }
