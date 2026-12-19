package dev.usetroupe.android.core.net.crypto

/**
 * One decrypted relay frame. The E2EE channel carries only text, so a binary `/ws` frame
 * travels as `__bin__:<b64url>` in both directions (host `connect_relay.rs:718`, React
 * `e2ee-ws.ts:338-339, 392-394`).
 */
sealed interface RelayPlaintext {
    data class Text(val text: String) : RelayPlaintext

    class Binary(val bytes: ByteArray) : RelayPlaintext {
        override fun equals(other: Any?): Boolean = other is Binary && other.bytes.contentEquals(bytes)

        override fun hashCode(): Int = bytes.contentHashCode()

        override fun toString(): String = "Binary(${bytes.size} bytes)"
    }
}

object RelayFraming {
    const val BINARY_PREFIX = "__bin__:"

    /** The plaintext to [E2eeSession.seal] for a binary frame. */
    fun encodeBinary(bytes: ByteArray): String = BINARY_PREFIX + Base64Url.encode(bytes)

    /** Splits an [E2eeSession.open] result into text or binary. */
    fun decode(plaintext: String): RelayPlaintext {
        if (!plaintext.startsWith(BINARY_PREFIX)) return RelayPlaintext.Text(plaintext)
        val bytes = Base64Url.decodeOrNull(plaintext.substring(BINARY_PREFIX.length))
            ?: throw E2eeException(E2eeFailure.InvalidFrame, "invalid base64url binary relay frame")
        return RelayPlaintext.Binary(bytes)
    }
}
