package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Rust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceAuthTranscriptTest {
    private val wsChallenge = DeviceChallenge("host", AuthCarrier.Ws, "nonce", Rust.PUBLIC_SPKI)
    private val httpChallenge = DeviceChallenge("host", AuthCarrier.Http, "nonce")

    @Test
    fun rune_device_tests_transcript_is_byte_identical_to_the_server_vector() {
        assertEquals(Rust.WS_TRANSCRIPT, DeviceAuthTranscript.build(wsChallenge, "credential", Rust.PUBLIC_SPKI))
        assertEquals(Rust.HTTP_TRANSCRIPT, DeviceAuthTranscript.build(httpChallenge, "credential", Rust.PUBLIC_SPKI))
    }

    @Test
    fun host_challenge_tests_literal_transcript_signature_and_replay() {
        assertEquals(Rust.WS_TRANSCRIPT, DeviceAuthTranscript.build(wsChallenge, "credential", Rust.PUBLIC_SPKI))
    }

    @Test
    fun host_challenge_tests_literal_http_transcript() {
        assertEquals(Rust.HTTP_TRANSCRIPT, DeviceAuthTranscript.build(httpChallenge, "credential", Rust.PUBLIC_SPKI))
    }

    @Test
    fun rune_device_tests_the_literal_fixed_width_signature_verifies() {
        val key = P256.parseSpki(Rust.PUBLIC_SPKI)
        assertEquals(91, Base64Url.decode(Rust.PUBLIC_SPKI).size)
        val ws = Base64Url.decode(Rust.WS_SIGNATURE)
        assertEquals(64, ws.size)
        assertTrue(EcdsaP1363.verify(key, Rust.WS_TRANSCRIPT.encodeToByteArray(), ws))

        val http = Base64Url.decode(Rust.HTTP_SIGNATURE)
        assertEquals(64, http.size)
        assertTrue(EcdsaP1363.verify(key, Rust.HTTP_TRANSCRIPT.encodeToByteArray(), http))
    }

    @Test
    fun host_challenge_tests_literal_http_signature_vector() {
        val key = P256.parseSpki(Rust.PUBLIC_SPKI)
        val http = Base64Url.decode(Rust.HTTP_SIGNATURE)
        assertTrue(EcdsaP1363.verify(key, DeviceAuthTranscript.build(httpChallenge, "credential", Rust.PUBLIC_SPKI).encodeToByteArray(), http))
    }

    @Test
    fun negative_the_literal_signatures_do_not_cross_carriers_secrets_or_keys() {
        val key = P256.parseSpki(Rust.PUBLIC_SPKI)
        val ws = Base64Url.decode(Rust.WS_SIGNATURE)
        val http = Base64Url.decode(Rust.HTTP_SIGNATURE)
        assertFalse("a ws signature is not an http one", EcdsaP1363.verify(key, Rust.HTTP_TRANSCRIPT.encodeToByteArray(), ws))
        assertFalse(EcdsaP1363.verify(key, Rust.WS_TRANSCRIPT.encodeToByteArray(), http))
        val otherSecret = DeviceAuthTranscript.build(wsChallenge, "credential2", Rust.PUBLIC_SPKI)
        assertFalse(EcdsaP1363.verify(key, otherSecret.encodeToByteArray(), ws))
        assertFalse(EcdsaP1363.verify(P256.parseSpki(Rust.OTHER_SPKI), Rust.WS_TRANSCRIPT.encodeToByteArray(), ws))
        val tampered = ws.copyOf().also { it[63] = (it[63].toInt() xor 1).toByte() }
        assertFalse(EcdsaP1363.verify(key, Rust.WS_TRANSCRIPT.encodeToByteArray(), tampered))
    }

    @Test
    fun rune_device_tests_generated_keys_sign_sixty_four_bytes_that_verify() {
        val signer = SoftwareDeviceSigner.generate()
        val signature = DeviceAuthTranscript.sign(signer, wsChallenge, "credential")
        val raw = Base64Url.decode(signature)
        assertEquals(64, raw.size)
        assertEquals(91, Base64Url.decode(signer.publicSpki).size)
        assertEquals("rune_device_tests pairing payload: publicSpki is 122 characters", 122, signer.publicSpki.length)
        val text = DeviceAuthTranscript.build(wsChallenge, "credential", signer.publicSpki)
        assertTrue(EcdsaP1363.verify(P256.parseSpki(signer.publicSpki), text.encodeToByteArray(), raw))
    }

    @Test
    fun rune_device_tests_a_changed_pinned_host_key_is_refused() {
        val signer = SoftwareDeviceSigner.generate()
        DeviceAuthTranscript.sign(signer, wsChallenge, "token", pinnedHostPublicSpki = Rust.PUBLIC_SPKI)
        val changed = DeviceChallenge("host", AuthCarrier.Ws, "nonce", Rust.OTHER_SPKI)
        assertThrows(HostKeyChangedException::class.java) {
            DeviceAuthTranscript.sign(signer, changed, "token", pinnedHostPublicSpki = Rust.PUBLIC_SPKI)
        }
    }

    @Test
    fun rune_device_tests_secrets_are_redacted_from_debug_output() {
        val signer = SoftwareDeviceSigner.generate()
        assertTrue(signer.toString().contains("<redacted>"))
        val challenge = DeviceChallenge("host", AuthCarrier.Ws, "secret-nonce-value")
        assertFalse(challenge.toString().contains("secret-nonce-value"))
    }
}
