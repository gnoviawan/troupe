package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Fixed
import dev.usetroupe.android.core.net.crypto.CryptoVectors.Rust
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class P256Test {
    @Test
    fun host_pairing_tests_pairing_url_uses_literal_fingerprint_and_replaces_share_fragment() {
        assertEquals(Rust.PUBLIC_SPKI_FINGERPRINT, HostFingerprint.of(Rust.PUBLIC_SPKI))
    }

    @Test
    fun rune_device_relay_link_tests_reads_the_relay_fields_of_a_matching_link() {
        assertTrue(HostFingerprint.matches(Rust.PUBLIC_SPKI, "XNJS-wzokyQ2-vjM0QQJgQ"))
    }

    @Test
    fun rune_device_relay_link_tests_refuses_a_key_that_fails_the_fingerprint() {
        assertFalse(HostFingerprint.matches(Rust.PUBLIC_SPKI, "AAAAAAAAAAAAAAAAAAAAAA"))
        assertFalse(HostFingerprint.matches(Rust.OTHER_SPKI, Rust.PUBLIC_SPKI_FINGERPRINT))
        assertFalse(HostFingerprint.matches("not base64!", Rust.PUBLIC_SPKI_FINGERPRINT), "not base64url")
    }

    @Test
    fun a_fingerprint_matches_only_its_exact_canonical_encoding() {
        val cases = listOf(
            "padded" to "${Rust.PUBLIC_SPKI_FINGERPRINT}==",
            "truncated" to Rust.PUBLIC_SPKI_FINGERPRINT.dropLast(2),
            "full digest" to Base64Url.encode(sha256(Base64Url.decode(Rust.PUBLIC_SPKI))),
            "standard alphabet" to Rust.PUBLIC_SPKI_FINGERPRINT.replace('-', '+'),
            "empty" to "",
        )
        for ((name, fingerprint) in cases) {
            assertFalse(HostFingerprint.matches(Rust.PUBLIC_SPKI, fingerprint), name)
        }
    }

    @Test
    fun rune_device_tests_a_mismatched_pairing_fingerprint_is_refused_before_signing() {
        assertFalse(HostFingerprint.matches(Rust.PUBLIC_SPKI, "wrong"))
    }

    @Test
    fun spki_round_trips_the_rust_and_fixed_keys_byte_for_byte() {
        for (spki in listOf(Rust.PUBLIC_SPKI, Rust.OTHER_SPKI, Fixed.HOST_SPKI, Fixed.HOST_EPHEMERAL_SPKI, Fixed.CLIENT_EPHEMERAL_SPKI)) {
            assertEquals(spki, P256.encodeSpki(P256.parseSpki(spki)))
        }
    }

    @Test
    fun spki_of_a_generated_key_round_trips_through_the_platform() {
        repeat(8) {
            val key = P256.generateKeyPair().publicKey
            val spki = P256.encodeSpki(key)
            assertEquals(P256.SPKI_LENGTH, Base64Url.decode(spki).size)
            assertEquals(spki, P256.encodeSpki(P256.parseSpki(spki)))
        }
    }

    @Test
    fun spki_of_a_fixed_private_scalar_is_the_reference_public_key() {
        val signer = SoftwareDeviceSigner(CryptoVectors.keyPair(Fixed.DEVICE_D, Fixed.DEVICE_SPKI))
        assertEquals(Fixed.DEVICE_SPKI, signer.publicSpki)
    }

    @Test
    fun negative_parse_refuses_malformed_keys() {
        val der = Base64Url.decode(Rust.PUBLIC_SPKI)
        val offCurve = der.copyOf().also { it[90] = (it[90].toInt() xor 1).toByte() }
        val compressed = der.copyOf().also { it[26] = 0x02 }
        val wrongOid = der.copyOf().also { it[20] = 0x08 }
        val cases = listOf(
            "padded" to "${Rust.PUBLIC_SPKI}==",
            "standard alphabet" to Rust.PUBLIC_SPKI.replace('_', '/').replace('-', '+'),
            "short" to Base64Url.encode(der.copyOf(90)),
            "off curve" to Base64Url.encode(offCurve),
            "compressed marker" to Base64Url.encode(compressed),
            "wrong curve oid" to Base64Url.encode(wrongOid),
            "empty" to "",
        )
        for ((name, spki) in cases) {
            assertFailsWith<InvalidKeyException>(name) { P256.parseSpki(spki) }
        }
    }

    @Test
    fun base64url_is_strict_unpadded_url_safe() {
        assertEquals("AAEC_f7_", Base64Url.encode(byteArrayOf(0, 1, 2, -3, -2, -1)))
        assertContentEquals(byteArrayOf(0, 1, 2, -3, -2, -1), Base64Url.decode("AAEC_f7_"))
        assertEquals("", Base64Url.encode(ByteArray(0)))
        assertNull(Base64Url.decodeOrNull("AA=="), "padding")
        assertNull(Base64Url.decodeOrNull("AAEC/f7/"), "standard alphabet")
        assertNull(Base64Url.decodeOrNull("AB"), "non-canonical trailing bits")
        assertNull(Base64Url.decodeOrNull("A"), "impossible length")
        assertFailsWith<IllegalArgumentException> { Base64Url.decode("A") }
    }
}
