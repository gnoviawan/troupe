package dev.usetroupe.android.core.net.crypto

import java.util.Base64

/**
 * Unpadded base64url: the encoding of every key, signature, digest and ciphertext Troupe puts
 * on the wire (Rune `base64::URL_SAFE_NO_PAD`, `apps/rune/crates/client/src/e2ee.rs:11`).
 */
object Base64Url {
    private val encoder = Base64.getUrlEncoder().withoutPadding()
    private val decoder = Base64.getUrlDecoder()

    fun encode(bytes: ByteArray): String = encoder.encodeToString(bytes)

    /**
     * Strict decode, as the Rust engine: no padding, no standard-alphabet characters and no
     * non-canonical trailing bits. Throws [IllegalArgumentException]; the message never echoes
     * the input, which may be a secret.
     */
    fun decode(text: String): ByteArray =
        decodeOrNull(text) ?: throw IllegalArgumentException("invalid base64url")

    fun decodeOrNull(text: String): ByteArray? {
        val bytes = try {
            decoder.decode(text)
        } catch (_: IllegalArgumentException) {
            return null
        }
        return bytes.takeIf { encode(it) == text }
    }
}
