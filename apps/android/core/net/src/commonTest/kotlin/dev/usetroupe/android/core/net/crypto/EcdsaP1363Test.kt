package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Rust
import dev.usetroupe.android.core.net.crypto.CryptoVectors.hex
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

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
            assertContentEquals(raw, EcdsaP1363.fromDer(EcdsaP1363.toDer(raw)))
        }
    }

    @Test
    fun platform_signatures_verify_many_times() {
        val signer = SoftwareDeviceSigner.generate()
        val key = P256.parseSpki(signer.publicSpki)
        val message = "troupe".encodeToByteArray()
        repeat(64) {
            val raw = signer.sign(message)
            assertEquals(64, raw.size)
            assertContentEquals(raw, EcdsaP1363.fromDer(EcdsaP1363.toDer(raw)))
            assertTrue(EcdsaP1363.verify(key, message, raw))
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
            assertFailsWith<SignatureException>(name) { EcdsaP1363.fromDer(der) }
        }
        assertFailsWith<SignatureException> { EcdsaP1363.toDer(ByteArray(63)) }
    }

    @Test
    fun negative_verify_is_false_for_wrong_lengths_and_zero_signatures() {
        val key = P256.parseSpki(Rust.PUBLIC_SPKI)
        val message = Rust.WS_TRANSCRIPT.encodeToByteArray()
        assertFalse(EcdsaP1363.verify(key, message, Base64Url.decode(Rust.WS_SIGNATURE).copyOf(63)))
        assertFalse(EcdsaP1363.verify(key, message, ByteArray(64)))
    }
}
