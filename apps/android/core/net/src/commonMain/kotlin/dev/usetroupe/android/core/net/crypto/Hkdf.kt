package dev.usetroupe.android.core.net.crypto

/** HKDF-SHA256 (RFC 5869) over the platform's HMAC-SHA256. */
internal object Hkdf {
    private const val HASH_LENGTH = 32

    /** An empty [salt] means HashLen zero bytes, spelled out so no platform sees an empty key. */
    fun extract(salt: ByteArray, ikm: ByteArray): ByteArray =
        platformCrypto.hmacSha256(if (salt.isEmpty()) ByteArray(HASH_LENGTH) else salt, ikm)

    fun expand(prk: ByteArray, info: ByteArray, length: Int): ByteArray {
        require(length in 0..255 * HASH_LENGTH) { "HKDF output too long" }
        val out = ByteArray(length)
        var block = ByteArray(0)
        var written = 0
        var counter = 1
        while (written < length) {
            block = platformCrypto.hmacSha256(prk, block + info + counter.toByte())
            val take = minOf(block.size, length - written)
            block.copyInto(out, written, 0, take)
            written += take
            counter += 1
        }
        return out
    }
}
