package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Rust
import dev.usetroupe.android.core.net.crypto.CryptoVectors.hex
import java.security.Signature
import java.security.SignatureException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class EcdsaP1363Test {
    /** DER and P1363 pairs from OpenSSL's encoder, covering every padding case. */
    private val vectors = listOf(
        // r = 1 (31 bytes of left padding); s has its high bit set (DER sign byte).
        "30260201010221008000000000000000000000000000000000000000000000000000000000000007" to
            "00000000000000000000000000000000000000000000000000000000000000018000000000000000000000000000000000000000000000000000000000000007",
        // r is 31 bytes with its high bit set (sign byte, then one byte of left padding).
        "3045022000ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff022100ffffffff00000000000000000000000000000000000000000000000000000000" to
            "00ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff00000000000000000000000000000000000000000000000000000000",
        // r is a full 32 bytes without a sign byte; s needs one.
        "304502207f000000000000000000000000000000000000000000000000000000000000050221008000000000000000000000000000000000000000000000000000000000000009" to
            "7f000000000000000000000000000000000000000000000000000000000000058000000000000000000000000000000000000000000000000000000000000009",
        // r is 26 bytes and s is one byte.
        "301f021a0100000000000000000000000000000000000000000000000003020111" to
            "00000000000001000000000000000000000000000000000000000000000000030000000000000000000000000000000000000000000000000000000000000011",
    )

    @Test
    fun der_and_p1363_convert_both_ways_with_left_padding() {
        for ((der, raw) in vectors) {
            assertEquals(raw, hex(EcdsaP1363.fromDer(hexBytes(der))))
            assertEquals(der, hex(EcdsaP1363.toDer(hexBytes(raw))))
        }
    }

    @Test
    fun the_rust_literal_signatures_survive_a_der_round_trip() {
        for (signature in listOf(Rust.WS_SIGNATURE, Rust.HTTP_SIGNATURE)) {
            val raw = Base64Url.decode(signature)
            assertArrayEquals(raw, EcdsaP1363.fromDer(EcdsaP1363.toDer(raw)))
        }
    }

    @Test
    fun jca_der_signatures_convert_and_verify_many_times() {
        val keyPair = P256.generateKeyPair()
        val message = "troupe".encodeToByteArray()
        repeat(64) {
            val der = Signature.getInstance(EcdsaP1363.ALGORITHM).run {
                initSign(keyPair.private)
                update(message)
                sign()
            }
            val raw = EcdsaP1363.fromDer(der)
            assertEquals(64, raw.size)
            assertArrayEquals(der, EcdsaP1363.toDer(raw))
            assertTrue(EcdsaP1363.verify(keyPair.public as java.security.interfaces.ECPublicKey, message, raw))
        }
    }

    @Test
    fun negative_malformed_der_is_refused() {
        val good = hexBytes(vectors[0].first)
        val cases = listOf(
            "empty" to ByteArray(0),
            "not a sequence" to good.copyOf().also { it[0] = 0x31 },
            "length mismatch" to good.copyOf(good.size - 1),
            "trailing byte" to good + byteArrayOf(0),
            "negative integer" to hexBytes("3006020180020101"),
            "integer too long" to hexBytes("3027022201" + "00".repeat(33) + "020101"),
            "missing s" to hexBytes("3003020101"),
            "not an integer" to hexBytes("3006030101020101"),
        )
        for ((name, der) in cases) {
            assertThrows(name, SignatureException::class.java) { EcdsaP1363.fromDer(der) }
        }
        assertThrows(SignatureException::class.java) { EcdsaP1363.toDer(ByteArray(63)) }
    }

    @Test
    fun negative_verify_is_false_for_wrong_lengths_and_zero_signatures() {
        val key = P256.parseSpki(Rust.PUBLIC_SPKI)
        val message = Rust.WS_TRANSCRIPT.encodeToByteArray()
        assertFalse(EcdsaP1363.verify(key, message, Base64Url.decode(Rust.WS_SIGNATURE).copyOf(63)))
        assertFalse(EcdsaP1363.verify(key, message, ByteArray(64)))
    }
}
