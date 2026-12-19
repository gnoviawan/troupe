package dev.usetroupe.android.core.net.crypto

import java.nio.charset.CharacterCodingException
import java.security.GeneralSecurityException
import java.security.KeyPair
import java.security.interfaces.ECPublicKey
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

// The end-to-end encrypted relay channel, byte-compatible with the host
// (`src-tauri/src/remote/e2ee.rs`), Rune (`apps/rune/crates/client/src/e2ee.rs`) and React
// (`src/renderer/lib/troupe-connect/e2ee-ws.ts`):
//
// 1. The host's first frame is a signed `e2ee_hello` ([E2eeHello]); the client checks the host
//    id and key against its pin and verifies the signature over
//    `troupe-e2ee-v1\n{hostId}\n{channelId}\n{ephemeralSpki}`.
// 2. ECDH between a client ephemeral key and the hello's `ephemeralSpki`; HKDF-SHA256 with salt
//    `channelId` gives `troupe-e2ee-c2h-v1` (client send) and `troupe-e2ee-h2c-v1` (client
//    receive) AES-256-GCM keys.
// 3. The client answers `{"type":"e2ee_client","ephemeralSpki"}`; every later frame both ways is
//    `{"type":"e2ee_msg","seq","ct"}` ([E2eeSession]).

/** Why the E2EE channel refused a frame. Any of these must close the relay socket. */
enum class E2eeFailure {
    UnsupportedHello,
    HostIdMismatch,
    HostKeyMismatch,
    InvalidKey,
    InvalidSignature,
    InvalidFrame,
    OutOfOrder,
    TagMismatch,
    InvalidUtf8,
    SequenceExhausted,

    /** The platform crypto provider failed (key generation, key derivation or encryption). */
    CryptoUnavailable,
}

class E2eeException(val failure: E2eeFailure, message: String) : GeneralSecurityException(message)

/** The host's signed `e2ee_hello` (host `connect_relay.rs:640-649`). */
data class E2eeHello(
    val version: Int,
    val hostId: String,
    val channelId: String,
    val hostPublicSpki: String,
    val ephemeralSpki: String,
    val signature: String,
) {
    /** The host's wire form; only tests play the host. */
    internal fun toJson(): String = buildJsonObject {
        put("type", TYPE)
        put("version", version)
        put("hostId", hostId)
        put("channelId", channelId)
        put("hostPublicSpki", hostPublicSpki)
        put("ephemeralSpki", ephemeralSpki)
        put("signature", signature)
    }.toString()

    companion object {
        const val TYPE = "e2ee_hello"

        /** Throws [E2eeException] for anything but a well-formed `e2ee_hello`. */
        fun parse(json: String): E2eeHello {
            val frame = parseFrame(json)
            if (frame.stringField("type") != TYPE) {
                throw E2eeException(E2eeFailure.UnsupportedHello, "unexpected E2EE handshake frame")
            }
            val version = frame.numberField("version")?.intOrNull
                ?: throw E2eeException(E2eeFailure.InvalidFrame, "invalid E2EE hello version")
            return E2eeHello(
                version = version,
                hostId = frame.requireString("hostId"),
                channelId = frame.requireString("channelId"),
                hostPublicSpki = frame.requireString("hostPublicSpki"),
                ephemeralSpki = frame.requireString("ephemeralSpki"),
                signature = frame.requireString("signature"),
            )
        }
    }
}

/** A finished client handshake: send [clientFrame] as the next text frame, then use [session]. */
class E2eeHandshake(val session: E2eeSession, val clientFrame: String)

object E2eeClient {
    const val VERSION = 1
    const val CLIENT_FRAME_TYPE = "e2ee_client"

    fun helloTranscript(hostId: String, channelId: String, ephemeralSpki: String): String =
        "troupe-e2ee-v1\n$hostId\n$channelId\n$ephemeralSpki"

    fun accept(
        helloJson: String,
        pinnedHostId: String,
        pinnedHostPublicSpki: String,
        ephemeral: KeyPair? = null,
    ): E2eeHandshake = accept(E2eeHello.parse(helloJson), pinnedHostId, pinnedHostPublicSpki, ephemeral)

    /**
     * Verifies [hello] against the pinned host and derives the session. [ephemeral] is a seam
     * for deterministic tests; production callers pass null for a fresh key per channel. Unlike
     * Rune, an empty pin is refused: Android always knows the host key (fleet, saved host or
     * pairing link). Every failure, including the platform provider's, is an [E2eeException].
     */
    fun accept(
        hello: E2eeHello,
        pinnedHostId: String,
        pinnedHostPublicSpki: String,
        ephemeral: KeyPair? = null,
    ): E2eeHandshake {
        if (hello.version != VERSION) {
            throw E2eeException(E2eeFailure.UnsupportedHello, "unsupported E2EE hello version")
        }
        if (hello.hostId != pinnedHostId) {
            throw E2eeException(E2eeFailure.HostIdMismatch, "relay host id mismatch")
        }
        if (pinnedHostPublicSpki.isEmpty() || hello.hostPublicSpki != pinnedHostPublicSpki) {
            throw E2eeException(E2eeFailure.HostKeyMismatch, "relay host public key mismatch")
        }
        val hostKey = parseKey(pinnedHostPublicSpki)
        val signature = Base64Url.decodeOrNull(hello.signature)
            ?.takeIf { it.size == EcdsaP1363.SIGNATURE_LENGTH }
            ?: throw E2eeException(E2eeFailure.InvalidSignature, "invalid E2EE hello signature")
        val transcript = helloTranscript(hello.hostId, hello.channelId, hello.ephemeralSpki)
        if (!EcdsaP1363.verify(hostKey, transcript.encodeToByteArray(), signature)) {
            throw E2eeException(E2eeFailure.InvalidSignature, "relay host E2EE signature verification failed")
        }
        val peer = parseKey(hello.ephemeralSpki)
        val keys = ephemeral
            ?: guard(E2eeFailure.CryptoUnavailable, "P-256 key generation failed") { P256.generateKeyPair() }
        val shared = guard(E2eeFailure.InvalidKey, "P-256 ECDH key agreement failed") { P256.ecdh(keys.private, peer) }
        val clientSpki = guard(E2eeFailure.InvalidKey, "client ephemeral key is not P-256") {
            P256.encodeSpki(keys.public as ECPublicKey)
        }
        val session = guard(E2eeFailure.CryptoUnavailable, "E2EE key derivation failed") {
            E2eeSession.derive(shared, hello.channelId, E2eeSession.Role.Client)
        }
        val clientFrame = buildJsonObject {
            put("type", CLIENT_FRAME_TYPE)
            put("ephemeralSpki", clientSpki)
        }.toString()
        return E2eeHandshake(session, clientFrame)
    }

    private fun parseKey(spki: String): ECPublicKey = try {
        P256.parseSpki(spki)
    } catch (_: GeneralSecurityException) {
        throw E2eeException(E2eeFailure.InvalidKey, "invalid P-256 SPKI in E2EE hello")
    }
}

/**
 * Directional AES-256-GCM over the relay. The nonce is `[direction, 0, 0, 0, seq as u64 BE]`
 * with direction 1 client to host and 2 host to client; AAD is empty; each direction's `seq`
 * starts at 0 and must arrive strictly in order. A frame that fails authentication does not
 * advance the receive counter; one that authenticates but is not UTF-8 does, as in Rust
 * (`e2ee.rs` `open`). The caller closes the socket on any [E2eeException].
 */
class E2eeSession private constructor(
    private val sendKey: SecretKeySpec,
    private val receiveKey: SecretKeySpec,
    private val sendDirection: Int,
    private val receiveDirection: Int,
) {
    private var sendSeq = 0L
    private var receiveSeq = 0L

    /** Encrypts one plaintext `/ws` text frame into its `e2ee_msg` wire frame. */
    @Synchronized
    fun seal(plaintext: String): String {
        val seq = sendSeq
        if (seq == Long.MAX_VALUE) throw E2eeException(E2eeFailure.SequenceExhausted, "E2EE sequence exhausted")
        sendSeq = seq + 1
        val ciphertext = guard(E2eeFailure.CryptoUnavailable, "E2EE encryption failed") {
            gcm(Cipher.ENCRYPT_MODE, sendKey, nonce(sendDirection, seq)).doFinal(plaintext.encodeToByteArray())
        }
        return buildJsonObject {
            put("type", MESSAGE_TYPE)
            put("seq", seq)
            put("ct", Base64Url.encode(ciphertext))
        }.toString()
    }

    /** Decrypts one `e2ee_msg` wire frame into its plaintext `/ws` text frame. */
    @Synchronized
    fun open(frameJson: String): String {
        val frame = parseFrame(frameJson)
        if (frame.stringField("type") != MESSAGE_TYPE) {
            throw E2eeException(E2eeFailure.InvalidFrame, "unexpected E2EE frame type")
        }
        // Rust accepts the full u64; a signed Long stops at 2^63 - 1. Reaching that takes 2^63
        // frames, so refusing larger values as malformed changes nothing in practice.
        val seq = frame.numberField("seq")?.longOrNull?.takeIf { it >= 0 }
            ?: throw E2eeException(E2eeFailure.InvalidFrame, "invalid E2EE frame seq")
        val ct = frame.requireString("ct")
        if (seq != receiveSeq) {
            throw E2eeException(E2eeFailure.OutOfOrder, "out-of-order or replayed E2EE frame (expected $receiveSeq, got $seq)")
        }
        val sealed = Base64Url.decodeOrNull(ct)
            ?: throw E2eeException(E2eeFailure.InvalidFrame, "invalid base64url ciphertext")
        // The JDK throws an unchecked ProviderException for input shorter than the tag.
        if (sealed.size < TAG_BITS / 8) {
            throw E2eeException(E2eeFailure.TagMismatch, "E2EE ciphertext is shorter than its tag")
        }
        val plaintext = try {
            gcm(Cipher.DECRYPT_MODE, receiveKey, nonce(receiveDirection, seq)).doFinal(sealed)
        } catch (_: GeneralSecurityException) {
            throw E2eeException(E2eeFailure.TagMismatch, "E2EE authentication tag verification failed")
        }
        receiveSeq = seq + 1
        return try {
            plaintext.decodeToString(throwOnInvalidSequence = true)
        } catch (_: CharacterCodingException) {
            throw E2eeException(E2eeFailure.InvalidUtf8, "decrypted frame is not valid UTF-8")
        }
    }

    override fun toString(): String = "E2eeSession(<redacted>)"

    /** Which side sends with which key. Android is always [Client]; only tests play [Host]. */
    internal enum class Role { Client, Host }

    companion object {
        const val MESSAGE_TYPE = "e2ee_msg"
        internal const val DIRECTION_CLIENT_TO_HOST = 1
        internal const val DIRECTION_HOST_TO_CLIENT = 2
        private const val KEY_LENGTH = 32
        private const val TAG_BITS = 128
        private val C2H_INFO = "troupe-e2ee-c2h-v1".encodeToByteArray()
        private val H2C_INFO = "troupe-e2ee-h2c-v1".encodeToByteArray()

        /** Derives both directions from the ECDH [shared] secret; [role] picks which one sends. */
        internal fun derive(shared: ByteArray, channelId: String, role: Role): E2eeSession {
            val prk = Hkdf.extract(channelId.encodeToByteArray(), shared)
            val c2h = SecretKeySpec(Hkdf.expand(prk, C2H_INFO, KEY_LENGTH), "AES")
            val h2c = SecretKeySpec(Hkdf.expand(prk, H2C_INFO, KEY_LENGTH), "AES")
            return when (role) {
                Role.Client -> E2eeSession(c2h, h2c, DIRECTION_CLIENT_TO_HOST, DIRECTION_HOST_TO_CLIENT)
                Role.Host -> E2eeSession(h2c, c2h, DIRECTION_HOST_TO_CLIENT, DIRECTION_CLIENT_TO_HOST)
            }
        }

        internal fun nonce(direction: Int, seq: Long): ByteArray {
            val nonce = ByteArray(12)
            nonce[0] = direction.toByte()
            for (index in 0 until 8) nonce[4 + index] = (seq ushr (56 - 8 * index)).toByte()
            return nonce
        }

        private fun gcm(mode: Int, key: SecretKeySpec, nonce: ByteArray): Cipher =
            Cipher.getInstance("AES/GCM/NoPadding").apply { init(mode, key, GCMParameterSpec(TAG_BITS, nonce)) }
    }
}

/**
 * Runs one platform crypto step, turning any provider failure into [failure]. The steps it wraps
 * never throw [E2eeException] themselves.
 */
private inline fun <T> guard(failure: E2eeFailure, message: String, step: () -> T): T = try {
    step()
} catch (_: GeneralSecurityException) {
    throw E2eeException(failure, message)
} catch (_: RuntimeException) {
    throw E2eeException(failure, message)
}

private fun parseFrame(json: String): JsonObject {
    val element = try {
        Json.parseToJsonElement(json)
    } catch (_: IllegalArgumentException) {
        null
    }
    return element as? JsonObject ?: throw E2eeException(E2eeFailure.InvalidFrame, "invalid E2EE frame JSON")
}

private fun JsonObject.stringField(name: String): String? =
    (this[name] as? JsonPrimitive)?.takeIf { it.isString }?.content

private fun JsonObject.numberField(name: String): JsonPrimitive? =
    (this[name] as? JsonPrimitive)?.takeUnless { it.isString }

private fun JsonObject.requireString(name: String): String =
    stringField(name) ?: throw E2eeException(E2eeFailure.InvalidFrame, "E2EE frame is missing $name")
