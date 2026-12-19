package dev.usetroupe.android.core.net.crypto

import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** HKDF-SHA256 (RFC 5869). */
internal object Hkdf {
    private const val ALGORITHM = "HmacSHA256"
    private const val HASH_LENGTH = 32

    /** An empty [salt] means HashLen zero bytes, which JCA needs spelled out. */
    fun extract(salt: ByteArray, ikm: ByteArray): ByteArray =
        mac(if (salt.isEmpty()) ByteArray(HASH_LENGTH) else salt).doFinal(ikm)

    fun expand(prk: ByteArray, info: ByteArray, length: Int): ByteArray {
        require(length in 0..255 * HASH_LENGTH) { "HKDF output too long" }
        val mac = mac(prk)
        val out = ByteArray(length)
        var block = ByteArray(0)
        var written = 0
        var counter = 1
        while (written < length) {
            mac.update(block)
            mac.update(info)
            mac.update(counter.toByte())
            block = mac.doFinal()
            val take = minOf(block.size, length - written)
            block.copyInto(out, written, 0, take)
            written += take
            counter += 1
        }
        return out
    }

    private fun mac(key: ByteArray): Mac = Mac.getInstance(ALGORITHM).apply { init(SecretKeySpec(key, ALGORITHM)) }
}
