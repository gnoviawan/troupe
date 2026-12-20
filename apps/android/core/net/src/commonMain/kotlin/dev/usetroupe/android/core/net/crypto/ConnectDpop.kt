package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.epochMillis
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * The `X-Troupe-Dpop` proof Connect requires on `POST /v1/grants`:
 * `{b64url(claims JSON)}.{b64url(P1363 signature)}`, the signature over
 * `troupe-connect-dpop-v1\n{b64url(claims JSON)}`.
 *
 * Claims are `{"jti","htm","htu","iat","publicSpki"}` in that order, `iat` in epoch
 * milliseconds. Sources: Rune `apps/rune/crates/client/src/e2ee.rs`
 * `sign_connect_dpop_header`, Worker `infra/connect/src/crypto.ts:138-173`.
 */
object ConnectDpop {
    const val HEADER = "X-Troupe-Dpop"
    const val TRANSCRIPT_PREFIX = "troupe-connect-dpop-v1"

    /** [timestampMs] and [jti] are seams for tests; production callers take the defaults. */
    @OptIn(ExperimentalUuidApi::class)
    fun header(
        signer: DeviceSigner,
        method: String,
        urlOrPath: String,
        timestampMs: Long = epochMillis(),
        jti: String = Uuid.random().toString(),
    ): String {
        val claims = encodeClaims(signer.publicSpki, method, urlOrPath, timestampMs, jti)
        return "$claims.${signer.signBase64Url(transcript(claims).encodeToByteArray())}"
    }

    fun encodeClaims(publicSpki: String, method: String, urlOrPath: String, timestampMs: Long, jti: String): String {
        val claims = buildJsonObject {
            put("jti", jti)
            put("htm", asciiUppercase(method))
            put("htu", normalizeHtu(urlOrPath))
            put("iat", timestampMs)
            put("publicSpki", publicSpki)
        }
        return Base64Url.encode(claims.toString().encodeToByteArray())
    }

    fun transcript(encodedClaims: String): String = "$TRANSCRIPT_PREFIX\n$encodedClaims"

    /** The request path a proof binds: a full URL loses scheme, authority, query and fragment. */
    fun normalizeHtu(urlOrPath: String): String {
        val rest = stripPrefix(urlOrPath, "https://") ?: stripPrefix(urlOrPath, "http://")
        if (rest != null) {
            val tail = rest.substring(indexOrLength(rest, '/', '?', '#'))
            if (!tail.startsWith('/')) return "/"
            return tail.substring(0, indexOrLength(tail, '?', '#'))
        }
        val end = urlOrPath.indexOfAny(charArrayOf('?', '#'))
        return if (end > 0) urlOrPath.substring(0, end) else urlOrPath
    }

    private fun stripPrefix(value: String, prefix: String): String? =
        if (value.startsWith(prefix)) value.substring(prefix.length) else null

    private fun indexOrLength(value: String, vararg chars: Char): Int =
        value.indexOfAny(chars).let { if (it < 0) value.length else it }

    private fun asciiUppercase(value: String): String =
        buildString(value.length) { value.forEach { append(if (it in 'a'..'z') it - ('a' - 'A') else it) } }
}
