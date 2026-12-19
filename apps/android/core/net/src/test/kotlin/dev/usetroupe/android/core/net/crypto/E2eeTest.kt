package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Fixed
import dev.usetroupe.android.core.net.crypto.CryptoVectors.hex
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A host side of the handshake for tests, mirroring `src-tauri/src/remote/e2ee.rs`
 * `HostE2eePending` (and Rune `e2ee_tests.rs` `build_mock_host_hello`).
 */
private class TestRelayHost(
    val hostId: String,
    private val identity: SoftwareDeviceSigner = SoftwareDeviceSigner.generate(),
    private val ephemeral: KeyPair = P256.generateKeyPair(),
) {
    val publicSpki: String get() = identity.publicSpki

    fun hello(channelId: String, ephemeralSpki: String = P256.encodeSpki(ephemeral.public as ECPublicKey)): E2eeHello {
        val signature = identity.sign(E2eeClient.helloTranscript(hostId, channelId, ephemeralSpki).encodeToByteArray())
        return E2eeHello(1, hostId, channelId, identity.publicSpki, ephemeralSpki, Base64Url.encode(signature))
    }

    fun complete(channelId: String, clientFrame: String): E2eeSession {
        val frame = Json.parseToJsonElement(clientFrame).jsonObject
        assertEquals("e2ee_client", frame["type"]!!.jsonPrimitive.content)
        val peer = P256.parseSpki(frame["ephemeralSpki"]!!.jsonPrimitive.content)
        return E2eeSession.derive(P256.ecdh(ephemeral.private, peer), channelId, E2eeSession.Role.Host)
    }
}

class E2eeTest {
    private fun assertFailure(expected: E2eeFailure, block: () -> Unit) {
        val error = assertThrows(E2eeException::class.java) { block() }
        assertEquals(expected, error.failure)
    }

    private fun fixedClient(): E2eeHandshake = E2eeClient.accept(
        Fixed.hello(),
        Fixed.HOST_ID,
        Fixed.HOST_SPKI,
        CryptoVectors.keyPair(Fixed.CLIENT_EPHEMERAL_D, Fixed.CLIENT_EPHEMERAL_SPKI),
    )

    @Test
    fun fixed_vector_ecdh_and_hkdf_keys_match_the_reference() {
        val client = CryptoVectors.keyPair(Fixed.CLIENT_EPHEMERAL_D, Fixed.CLIENT_EPHEMERAL_SPKI)
        val host = CryptoVectors.keyPair(Fixed.HOST_EPHEMERAL_D, Fixed.HOST_EPHEMERAL_SPKI)
        val shared = P256.ecdh(client.private, host.public as ECPublicKey)
        assertEquals(Fixed.SHARED_SECRET, hex(shared))
        assertEquals("ECDH is symmetric", Fixed.SHARED_SECRET, hex(P256.ecdh(host.private, client.public as ECPublicKey)))
        val prk = Hkdf.extract(Fixed.CHANNEL_ID.encodeToByteArray(), shared)
        assertEquals(Fixed.C2H_KEY, hex(Hkdf.expand(prk, "troupe-e2ee-c2h-v1".encodeToByteArray(), 32)))
        assertEquals(Fixed.H2C_KEY, hex(Hkdf.expand(prk, "troupe-e2ee-h2c-v1".encodeToByteArray(), 32)))
    }

    @Test
    fun fixed_vector_nonces_are_direction_then_big_endian_seq() {
        assertEquals("010000000000000000000000", hex(E2eeSession.nonce(1, 0)))
        assertEquals("020000000000000000000001", hex(E2eeSession.nonce(2, 1)))
        assertEquals("010000000102030405060708", hex(E2eeSession.nonce(1, 0x0102030405060708)))
        assertEquals("020000007fffffffffffffff", hex(E2eeSession.nonce(2, Long.MAX_VALUE)))
    }

    @Test
    fun fixed_vector_client_handshake_and_frames_are_byte_identical() {
        val handshake = fixedClient()
        assertEquals("""{"type":"e2ee_client","ephemeralSpki":"${Fixed.CLIENT_EPHEMERAL_SPKI}"}""", handshake.clientFrame)

        val session = handshake.session
        assertEquals(Fixed.wire(0, Fixed.CLIENT_CT_0), session.seal(Fixed.CLIENT_PLAINTEXT_0))
        assertEquals(Fixed.wire(1, Fixed.CLIENT_CT_1), session.seal(Fixed.CLIENT_PLAINTEXT_1))

        assertEquals(Fixed.HOST_PLAINTEXT_0, session.open(Fixed.wire(0, Fixed.HOST_CT_0)))
        val binary = session.open(Fixed.wire(1, Fixed.HOST_CT_1))
        assertEquals(Fixed.HOST_PLAINTEXT_1, binary)
        assertEquals(RelayPlaintext.Binary(byteArrayOf(0, 1, 2, -3, -2, -1)), RelayFraming.decode(binary))
    }

    @Test
    fun fixed_vector_the_hello_parses_from_and_serializes_to_the_host_wire_shape() {
        val json = """{"type":"e2ee_hello","version":1,"hostId":"host-rune","channelId":"chan-42",""" +
            """"hostPublicSpki":"${Fixed.HOST_SPKI}","ephemeralSpki":"${Fixed.HOST_EPHEMERAL_SPKI}",""" +
            """"signature":"${Fixed.HELLO_SIGNATURE}"}"""
        assertEquals(Fixed.hello(), E2eeHello.parse(json))
        assertEquals(json, Fixed.hello().toJson())
        val handshake = E2eeClient.accept(json, Fixed.HOST_ID, Fixed.HOST_SPKI)
        assertTrue(handshake.clientFrame.startsWith("""{"type":"e2ee_client","ephemeralSpki":"MFkw"""))
    }

    @Test
    fun rune_e2ee_tests_rune_e2ee_round_trips_ciphertext_rejects_mitm_and_signs_dpop() {
        val host = TestRelayHost("host-rune")
        val hello = host.hello("chan-42")
        val handshake = E2eeClient.accept(hello, "host-rune", host.publicSpki)
        val client = handshake.session
        val hostSession = host.complete("chan-42", handshake.clientFrame)

        val secret = """{"type":"projects.ensure_repo","ephemeralCloneToken":"ghs_secret_123"}"""
        val wire = client.seal(secret)
        assertFalse(wire.contains("ghs_secret_123"))
        assertFalse(wire.contains("projects.ensure_repo"))
        assertEquals(secret, hostSession.open(wire))

        val hostWire = hostSession.seal("""{"id":"1","ok":true}""")
        assertEquals("""{"id":"1","ok":true}""", client.open(hostWire))
        assertFailure(E2eeFailure.OutOfOrder) { client.open(hostWire) }

        // MITM key mismatch rejected.
        val other = TestRelayHost("host-other")
        assertFailure(E2eeFailure.HostKeyMismatch) { E2eeClient.accept(hello, "host-rune", other.publicSpki) }
    }

    @Test
    fun host_e2ee_tests_e2ee_channel_round_trips_ciphertext_rejects_mitm_and_rejects_replays() {
        val host = TestRelayHost("host-id")
        val evil = TestRelayHost("host-id")
        val hello = host.hello("chan-42")

        // MITM key mismatch must fail before deriving keys.
        assertFailure(E2eeFailure.HostKeyMismatch) { E2eeClient.accept(hello, "host-id", evil.publicSpki) }

        // A tampered transcript field with the matching pinned key must fail the signature check.
        val tampered = hello.copy(channelId = "chan-tampered")
        assertFailure(E2eeFailure.InvalidSignature) { E2eeClient.accept(tampered, "host-id", host.publicSpki) }

        val handshake = E2eeClient.accept(hello, "host-id", host.publicSpki)
        val client = handshake.session
        val hostSession = host.complete("chan-42", handshake.clientFrame)

        val secretPrompt = """{"type":"prompt","text":"super-secret-company-api-architecture"}"""
        val wireFrame = client.seal(secretPrompt)
        assertFalse("plaintext leaked in relay frame: $wireFrame", wireFrame.contains("super-secret-company-api-architecture"))
        assertEquals(secretPrompt, hostSession.open(wireFrame))

        // Replaying the exact same frame fails the monotonic sequence check.
        assertFailure(E2eeFailure.OutOfOrder) { hostSession.open(wireFrame) }

        // Host to client uses a separate key and sequence space.
        val hostEvent = """{"type":"event","event":"acp:delta","payload":{"text":"hello encrypted"}}"""
        val hostWire = hostSession.seal(hostEvent)
        assertFalse(hostWire.contains("hello encrypted"))
        assertEquals(hostEvent, client.open(hostWire))
    }

    @Test
    fun negative_a_tampered_tag_or_ciphertext_is_refused_and_the_next_frame_still_opens() {
        val session = fixedClient().session
        val ct = Base64Url.decode(Fixed.HOST_CT_0)
        val badTag = ct.copyOf().also { it[it.size - 1] = (it[it.size - 1].toInt() xor 0x01).toByte() }
        val badBody = ct.copyOf().also { it[0] = (it[0].toInt() xor 0x80).toByte() }
        assertFailure(E2eeFailure.TagMismatch) { session.open(Fixed.wire(0, Base64Url.encode(badTag))) }
        assertFailure(E2eeFailure.TagMismatch) { session.open(Fixed.wire(0, Base64Url.encode(badBody))) }
        assertFailure(E2eeFailure.TagMismatch) { session.open(Fixed.wire(0, Base64Url.encode(ct.copyOf(15)))) }
        assertEquals("a refused frame does not advance seq", Fixed.HOST_PLAINTEXT_0, session.open(Fixed.wire(0, Fixed.HOST_CT_0)))
    }

    @Test
    fun negative_a_gap_a_replay_or_a_relabelled_seq_is_refused() {
        val session = fixedClient().session
        assertFailure(E2eeFailure.OutOfOrder) { session.open(Fixed.wire(1, Fixed.HOST_CT_1)) }
        assertFailure(E2eeFailure.TagMismatch) { session.open(Fixed.wire(0, Fixed.HOST_CT_1)) }
        assertEquals(Fixed.HOST_PLAINTEXT_0, session.open(Fixed.wire(0, Fixed.HOST_CT_0)))
        assertFailure(E2eeFailure.OutOfOrder) { session.open(Fixed.wire(0, Fixed.HOST_CT_0)) }
        assertEquals(Fixed.HOST_PLAINTEXT_1, session.open(Fixed.wire(1, Fixed.HOST_CT_1)))
    }

    @Test
    fun negative_the_client_cannot_open_its_own_direction() {
        val session = fixedClient().session
        assertFailure(E2eeFailure.TagMismatch) { session.open(Fixed.wire(0, Fixed.CLIENT_CT_0)) }
    }

    @Test
    fun negative_malformed_message_frames_are_refused() {
        val session = fixedClient().session
        val cases = listOf(
            "not json",
            "[]",
            """{"type":"e2ee_hello","seq":0,"ct":"${Fixed.HOST_CT_0}"}""",
            """{"type":"e2ee_msg","seq":"0","ct":"${Fixed.HOST_CT_0}"}""",
            """{"type":"e2ee_msg","seq":-1,"ct":"${Fixed.HOST_CT_0}"}""",
            """{"type":"e2ee_msg","seq":0.5,"ct":"${Fixed.HOST_CT_0}"}""",
            """{"type":"e2ee_msg","seq":0}""",
            """{"type":"e2ee_msg","seq":0,"ct":"${Fixed.HOST_CT_0}=="}""",
        )
        for (frame in cases) {
            assertFailure(E2eeFailure.InvalidFrame) { session.open(frame) }
        }
        assertEquals(Fixed.HOST_PLAINTEXT_0, session.open(Fixed.wire(0, Fixed.HOST_CT_0)))
    }

    @Test
    fun negative_wrong_host_id_key_version_or_signature_is_refused() {
        val hello = Fixed.hello()
        assertFailure(E2eeFailure.HostIdMismatch) { E2eeClient.accept(hello, "another-host", Fixed.HOST_SPKI) }
        assertFailure(E2eeFailure.HostKeyMismatch) { E2eeClient.accept(hello, Fixed.HOST_ID, CryptoVectors.Rust.PUBLIC_SPKI) }
        assertFailure(E2eeFailure.HostKeyMismatch) { E2eeClient.accept(hello, Fixed.HOST_ID, "") }
        assertFailure(E2eeFailure.UnsupportedHello) { E2eeClient.accept(hello.copy(version = 2), Fixed.HOST_ID, Fixed.HOST_SPKI) }

        val signature = Base64Url.decode(Fixed.HELLO_SIGNATURE)
        val flipped = signature.copyOf().also { it[10] = (it[10].toInt() xor 0x01).toByte() }
        assertFailure(E2eeFailure.InvalidSignature) {
            E2eeClient.accept(hello.copy(signature = Base64Url.encode(flipped)), Fixed.HOST_ID, Fixed.HOST_SPKI)
        }
        assertFailure(E2eeFailure.InvalidSignature) {
            E2eeClient.accept(hello.copy(signature = Base64Url.encode(signature.copyOf(63))), Fixed.HOST_ID, Fixed.HOST_SPKI)
        }
        assertFailure(E2eeFailure.InvalidSignature) {
            E2eeClient.accept(hello.copy(ephemeralSpki = Fixed.CLIENT_EPHEMERAL_SPKI), Fixed.HOST_ID, Fixed.HOST_SPKI)
        }
    }

    @Test
    fun negative_a_signed_ephemeral_key_off_the_curve_is_refused() {
        val host = TestRelayHost("host-id")
        val der = Base64Url.decode(Fixed.HOST_EPHEMERAL_SPKI)
        der[90] = (der[90].toInt() xor 0x01).toByte()
        val hello = host.hello("chan-1", ephemeralSpki = Base64Url.encode(der))
        assertFailure(E2eeFailure.InvalidKey) { E2eeClient.accept(hello, "host-id", host.publicSpki) }
    }

    @Test
    fun negative_a_hello_that_is_not_a_hello_is_refused() {
        assertFailure(E2eeFailure.UnsupportedHello) { E2eeHello.parse("""{"type":"e2ee_msg","seq":0,"ct":""}""") }
        assertFailure(E2eeFailure.InvalidFrame) { E2eeHello.parse("""{"type":"e2ee_hello","version":1}""") }
        assertFailure(E2eeFailure.InvalidFrame) { E2eeHello.parse("""{"type":"e2ee_hello","version":"1"}""") }
        assertFailure(E2eeFailure.InvalidFrame) { E2eeHello.parse("{") }
    }

    @Test
    fun a_channel_carries_text_binary_and_non_ascii_in_order_both_ways() {
        val host = TestRelayHost("host-id")
        val handshake = E2eeClient.accept(host.hello("chan-9"), "host-id", host.publicSpki)
        val client = handshake.session
        val hostSession = host.complete("chan-9", handshake.clientFrame)
        val bytes = ByteArray(300) { it.toByte() }
        val texts = listOf("", "héllo ✓ 🚀", RelayFraming.encodeBinary(bytes), """{"id":"x"}""")
        for (text in texts) assertEquals(text, hostSession.open(client.seal(text)))
        for (text in texts) assertEquals(text, client.open(hostSession.seal(text)))
        val decoded = RelayFraming.decode(client.open(hostSession.seal(RelayFraming.encodeBinary(bytes))))
        assertArrayEquals(bytes, (decoded as RelayPlaintext.Binary).bytes)
    }

    @Test
    fun negative_a_client_ephemeral_key_on_another_curve_is_an_e2ee_failure() {
        val p384 = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp384r1")) }.generateKeyPair()
        assertFailure(E2eeFailure.InvalidKey) { E2eeClient.accept(Fixed.hello(), Fixed.HOST_ID, Fixed.HOST_SPKI, p384) }
    }

    @Test
    fun a_fresh_ephemeral_key_is_generated_when_none_is_given() {
        val first = E2eeClient.accept(Fixed.hello(), Fixed.HOST_ID, Fixed.HOST_SPKI).clientFrame
        val second = E2eeClient.accept(Fixed.hello(), Fixed.HOST_ID, Fixed.HOST_SPKI).clientFrame
        assertNotEquals(first, second)
    }

    @Test
    fun the_session_never_prints_keys() {
        assertEquals("E2eeSession(<redacted>)", fixedClient().session.toString())
    }
}
