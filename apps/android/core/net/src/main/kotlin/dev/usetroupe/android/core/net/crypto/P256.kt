package dev.usetroupe.android.core.net.crypto

import java.math.BigInteger
import java.security.InvalidKeyException
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.interfaces.ECPublicKey
import java.security.spec.ECFieldFp
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import javax.crypto.KeyAgreement

/**
 * P-256 public keys as Troupe encodes them: the 91-byte SubjectPublicKeyInfo DER (a fixed
 * 26-byte prefix, then the 65-byte uncompressed point), as unpadded base64url.
 *
 * Sources: Rune `apps/rune/crates/client/src/device.rs:18-21` and `e2ee.rs:29-33, 77-92`;
 * host `src-tauri/src/web/auth/challenge.rs` `valid_spki`.
 */
object P256 {
    const val SPKI_LENGTH = 91
    private const val COORDINATE_LENGTH = 32
    private const val UNCOMPRESSED_POINT = 0x04

    private val SPKI_PREFIX = hexBytes("3059301306072a8648ce3d020106082a8648ce3d030107034200")
    private val POINT_OFFSET = SPKI_PREFIX.size

    /** The curve parameters, read from a platform-generated key so every provider agrees. */
    val params: ECParameterSpec by lazy { (generateKeyPair().public as ECPublicKey).params }

    fun generateKeyPair(): KeyPair =
        KeyPairGenerator.getInstance("EC")
            .apply { initialize(ECGenParameterSpec("secp256r1")) }
            .generateKeyPair()

    /** [key] as unpadded base64url SPKI DER. */
    fun encodeSpki(key: ECPublicKey): String = Base64Url.encode(spkiDer(key))

    /** [key] as the 91-byte SPKI DER, built from its point rather than the provider's encoding. */
    fun spkiDer(key: ECPublicKey): ByteArray {
        require(key.params.order == params.order) { "not a P-256 key" }
        val der = SPKI_PREFIX.copyOf(SPKI_LENGTH)
        der[POINT_OFFSET] = UNCOMPRESSED_POINT.toByte()
        fixedWidth(key.w.affineX).copyInto(der, POINT_OFFSET + 1)
        fixedWidth(key.w.affineY).copyInto(der, POINT_OFFSET + 1 + COORDINATE_LENGTH)
        return der
    }

    /**
     * Parses unpadded base64url SPKI DER into a P-256 public key. Refuses anything but the
     * 91-byte uncompressed form, and a point that is not on the curve.
     */
    fun parseSpki(spki: String): ECPublicKey {
        val der = Base64Url.decodeOrNull(spki) ?: throw InvalidKeyException("invalid base64url SPKI")
        val prefixMatches = der.size == SPKI_LENGTH &&
            der.copyOfRange(0, POINT_OFFSET).contentEquals(SPKI_PREFIX) &&
            der[POINT_OFFSET] == UNCOMPRESSED_POINT.toByte()
        if (!prefixMatches) throw InvalidKeyException("expected 91-byte P-256 SubjectPublicKeyInfo")
        val xStart = POINT_OFFSET + 1
        val yStart = xStart + COORDINATE_LENGTH
        val x = BigInteger(1, der.copyOfRange(xStart, yStart))
        val y = BigInteger(1, der.copyOfRange(yStart, SPKI_LENGTH))
        if (!onCurve(x, y)) throw InvalidKeyException("point is not on P-256")
        return KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(ECPoint(x, y), params)) as ECPublicKey
    }

    /** ECDH: the 32-byte x coordinate of the shared point. */
    internal fun ecdh(privateKey: PrivateKey, peer: ECPublicKey): ByteArray =
        KeyAgreement.getInstance("ECDH").run {
            init(privateKey)
            doPhase(peer, true)
            generateSecret()
        }

    private fun onCurve(x: BigInteger, y: BigInteger): Boolean {
        val curve = params.curve
        val p = (curve.field as ECFieldFp).p
        if (x.signum() < 0 || x >= p || y.signum() < 0 || y >= p) return false
        val left = y.multiply(y).mod(p)
        val right = x.multiply(x).multiply(x).add(curve.a.multiply(x)).add(curve.b).mod(p)
        return left == right
    }

    private fun fixedWidth(value: BigInteger): ByteArray {
        val bytes = value.toByteArray()
        return when {
            bytes.size == COORDINATE_LENGTH -> bytes
            bytes.size > COORDINATE_LENGTH -> bytes.copyOfRange(bytes.size - COORDINATE_LENGTH, bytes.size)
            else -> ByteArray(COORDINATE_LENGTH - bytes.size) + bytes
        }
    }
}

/**
 * The host key fingerprint in pairing links: `b64url(SHA-256(SPKI DER)[0..16])`.
 *
 * Sources: Rune `device.rs` `host_fingerprint`, host `src-tauri/src/web/auth/pairing.rs`
 * `pairing_url`, React `src/renderer/lib/device-credential.ts` `hostFingerprint`.
 */
object HostFingerprint {
    private const val LENGTH = 16

    /** Throws [InvalidKeyException] when [spki] is not base64url. */
    fun of(spki: String): String {
        val der = Base64Url.decodeOrNull(spki) ?: throw InvalidKeyException("invalid base64url SPKI")
        return Base64Url.encode(digest(der))
    }

    /**
     * Whether [spki] is the key a pairing link's `key=` [fingerprint] names. Compares the
     * truncated digests in constant time; strict base64url makes that equal to comparing the
     * encoded strings.
     */
    fun matches(spki: String, fingerprint: String): Boolean {
        val der = Base64Url.decodeOrNull(spki) ?: return false
        val expected = Base64Url.decodeOrNull(fingerprint) ?: return false
        return MessageDigest.isEqual(digest(der), expected)
    }

    private fun digest(der: ByteArray): ByteArray = sha256(der).copyOf(LENGTH)
}

internal fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

internal fun hexBytes(hex: String): ByteArray {
    require(hex.length % 2 == 0) { "odd-length hex" }
    return ByteArray(hex.length / 2) { index -> hex.substring(index * 2, index * 2 + 2).toInt(16).toByte() }
}
