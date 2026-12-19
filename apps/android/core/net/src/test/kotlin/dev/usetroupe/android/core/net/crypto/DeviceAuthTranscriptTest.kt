package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Rust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** Records what it is asked to sign; its key is whatever SPKI the test names. */
private class RecordingSigner(override val publicSpki: String) : DeviceSigner {
    val signed = mutableListOf<String>()

    override fun sign(message: ByteArray): ByteArray {
        signed += message.decodeToString()
        return ByteArray(EcdsaP1363.SIGNATURE_LENGTH)
    }
}

class DeviceAuthTranscriptTest {
    private val wsChallenge = DeviceChallenge(2, "host", AuthCarrier.Ws, "nonce", Rust.PUBLIC_SPKI)
    private val httpChallenge = DeviceChallenge(2, "host", AuthCarrier.Http, "nonce")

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
        val changed = DeviceChallenge(2, "host", AuthCarrier.Ws, "nonce", Rust.OTHER_SPKI)
        assertThrows(HostKeyChangedException::class.java) {
            DeviceAuthTranscript.sign(signer, changed, "token", pinnedHostPublicSpki = Rust.PUBLIC_SPKI)
        }
    }

    @Test
    fun rune_device_tests_secrets_are_redacted_from_debug_output() {
        val signer = SoftwareDeviceSigner.generate()
        assertTrue(signer.toString().contains("<redacted>"))
        val challenge = DeviceChallenge(2, "host", AuthCarrier.Ws, "secret-nonce-value")
        assertFalse(challenge.toString().contains("secret-nonce-value"))
    }

    @Test
    fun an_http_challenge_names_no_key_and_signs_under_a_host_pin() {
        val signer = RecordingSigner(Rust.PUBLIC_SPKI)
        DeviceAuthTranscript.sign(signer, httpChallenge, "credential", pinnedHostPublicSpki = Rust.OTHER_SPKI)
        assertEquals(listOf(Rust.HTTP_TRANSCRIPT), signer.signed)
    }

    @Test
    fun a_named_key_that_differs_from_the_pin_is_refused_on_every_carrier() {
        for (carrier in AuthCarrier.entries) {
            val signer = RecordingSigner(Rust.PUBLIC_SPKI)
            val challenge = DeviceChallenge(2, "host", carrier, "nonce", Rust.OTHER_SPKI)
            assertThrows(carrier.wire, HostKeyChangedException::class.java) {
                DeviceAuthTranscript.sign(signer, challenge, "credential", pinnedHostPublicSpki = Rust.PUBLIC_SPKI)
            }
            assertEquals(emptyList<String>(), signer.signed)
        }
    }

    @Test
    fun a_pairing_pin_with_no_stored_key_signs_the_host_the_link_names() {
        val signer = RecordingSigner(Rust.PUBLIC_SPKI)
        val pin = PairingPin("host", Rust.PUBLIC_SPKI_FINGERPRINT)
        DeviceAuthTranscript.sign(signer, wsChallenge, "credential", pairingPin = pin)
        assertEquals(listOf(Rust.WS_TRANSCRIPT), signer.signed)
    }

    @Test
    fun rune_device_tests_a_mismatched_pairing_fingerprint_is_refused_before_signing() {
        val pin = PairingPin("host", Rust.PUBLIC_SPKI_FINGERPRINT)
        val cases = mapOf(
            "another host key" to DeviceChallenge(2, "host", AuthCarrier.Ws, "nonce", Rust.OTHER_SPKI),
            "another host id" to DeviceChallenge(2, "other-host", AuthCarrier.Ws, "nonce", Rust.PUBLIC_SPKI),
            "no key in the challenge" to DeviceChallenge(2, "host", AuthCarrier.Ws, "nonce"),
            "an http challenge" to httpChallenge,
            "a key that is not base64url" to DeviceChallenge(2, "host", AuthCarrier.Ws, "nonce", "not base64!"),
        )
        for ((name, challenge) in cases) {
            val signer = RecordingSigner(Rust.PUBLIC_SPKI)
            assertThrows(name, PairingMismatchException::class.java) {
                DeviceAuthTranscript.sign(signer, challenge, "pairing-code", pairingPin = pin)
            }
            assertEquals(name, emptyList<String>(), signer.signed)
        }
    }

    @Test
    fun a_pairing_mismatch_is_a_host_key_change() {
        val error = assertThrows(HostKeyChangedException::class.java) {
            DeviceAuthTranscript.sign(
                RecordingSigner(Rust.PUBLIC_SPKI),
                wsChallenge,
                "pairing-code",
                pairingPin = PairingPin("host", "AAAAAAAAAAAAAAAAAAAAAA"),
            )
        }
        assertTrue(error is PairingMismatchException)
    }

    @Test
    fun only_version_two_challenges_are_signed() {
        for (version in listOf(0, 1, 3)) {
            val signer = RecordingSigner(Rust.PUBLIC_SPKI)
            val challenge = DeviceChallenge(version, "host", AuthCarrier.Ws, "nonce", Rust.PUBLIC_SPKI)
            val error = assertThrows(UnsupportedChallengeVersionException::class.java) {
                DeviceAuthTranscript.sign(signer, challenge, "credential")
            }
            assertEquals(version, error.version)
            assertEquals(emptyList<String>(), signer.signed)
        }
    }

    @Test
    fun the_terminal_carrier_signs_the_v2_transcript_with_its_own_carrier_line() {
        val challenge = DeviceChallenge(2, "host", AuthCarrier.TerminalWs, "nonce", Rust.PUBLIC_SPKI)
        val expected = Rust.WS_TRANSCRIPT.replace("\nws\n", "\nterminal/ws\n")
        assertTrue(expected.startsWith("troupe-auth-v2\nhost\nterminal/ws\nnonce\n"))
        assertEquals(expected, DeviceAuthTranscript.build(challenge, "credential", Rust.PUBLIC_SPKI))
    }

    @Test
    fun carriers_parse_from_the_host_wire_names_only() {
        assertEquals(AuthCarrier.Ws, AuthCarrier.fromWire("ws"))
        assertEquals(AuthCarrier.TerminalWs, AuthCarrier.fromWire("terminal/ws"))
        assertEquals(AuthCarrier.Http, AuthCarrier.fromWire("http"))
        for (unknown in listOf("WS", "terminal", "https", "")) assertNull(unknown, AuthCarrier.fromWire(unknown))
    }
}
