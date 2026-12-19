package dev.usetroupe.android.core.net.crypto

import java.security.GeneralSecurityException
import java.security.Signature
import java.security.SignatureException
import java.security.interfaces.ECPublicKey

/**
 * ECDSA P-256 / SHA-256 signatures in the fixed-width IEEE P1363 form Troupe sends: 64 bytes,
 * `r || s`, each left-padded to 32 bytes (ring `ECDSA_P256_SHA256_FIXED`, host
 * `challenge.rs` `valid_signature`). `java.security.Signature` and the Android Keystore speak
 * DER (`SEQUENCE { INTEGER r, INTEGER s }`), so these convert at that boundary.
 */
object EcdsaP1363 {
    const val SIGNATURE_LENGTH = 64
    const val ALGORITHM = "SHA256withECDSA"
    private const val HALF = 32
    private const val SEQUENCE: Byte = 0x30
    private const val INTEGER: Byte = 0x02

    /** A DER ECDSA signature as 64-byte `r || s`. Throws [SignatureException] on malformed DER. */
    fun fromDer(der: ByteArray): ByteArray {
        if (der.size < 2 || der[0] != SEQUENCE) malformed()
        val bodyLength = der[1].toInt() and 0xff
        if (bodyLength >= 0x80 || bodyLength != der.size - 2) malformed()
        val raw = ByteArray(SIGNATURE_LENGTH)
        var at = 2
        for (half in 0..1) {
            if (at + 2 > der.size || der[at] != INTEGER) malformed()
            val length = der[at + 1].toInt() and 0xff
            at += 2
            if (length == 0 || length >= 0x80 || at + length > der.size) malformed()
            if ((der[at].toInt() and 0x80) != 0) malformed()
            var start = at
            var count = length
            if (der[start] == 0.toByte() && count > 1) {
                start += 1
                count -= 1
            }
            if (count > HALF) malformed()
            der.copyInto(raw, half * HALF + HALF - count, start, start + count)
            at += length
        }
        if (at != der.size) malformed()
        return raw
    }

    /** A 64-byte `r || s` signature as minimal DER. Throws [SignatureException] on a wrong length. */
    fun toDer(raw: ByteArray): ByteArray {
        if (raw.size != SIGNATURE_LENGTH) throw SignatureException("expected a 64-byte P1363 signature")
        val r = derInteger(raw, 0)
        val s = derInteger(raw, HALF)
        return byteArrayOf(SEQUENCE, (r.size + s.size).toByte()) + r + s
    }

    /**
     * Verifies a 64-byte P1363 [signature] over [message]; false for any malformed input and for
     * any provider failure (unknown algorithm, unusable key), so a refusal never escapes as an
     * exception.
     */
    fun verify(publicKey: ECPublicKey, message: ByteArray, signature: ByteArray): Boolean {
        if (signature.size != SIGNATURE_LENGTH) return false
        return try {
            Signature.getInstance(ALGORITHM).run {
                initVerify(publicKey)
                update(message)
                verify(toDer(signature))
            }
        } catch (_: GeneralSecurityException) {
            false
        }
    }

    private fun derInteger(raw: ByteArray, offset: Int): ByteArray {
        var start = offset
        while (start < offset + HALF - 1 && raw[start] == 0.toByte()) start += 1
        val magnitude = raw.copyOfRange(start, offset + HALF)
        val body = if ((magnitude[0].toInt() and 0x80) != 0) byteArrayOf(0) + magnitude else magnitude
        return byteArrayOf(INTEGER, body.size.toByte()) + body
    }

    private fun malformed(): Nothing = throw SignatureException("malformed DER ECDSA signature")
}
