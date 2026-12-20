package dev.usetroupe.android.core.net.crypto

/**
 * P-256 public keys as Troupe encodes them: the 91-byte SubjectPublicKeyInfo DER (a fixed
 * 26-byte prefix, then the 65-byte uncompressed point), as unpadded base64url.
 *
 * Sources: Rune `apps/rune/crates/client/src/device.rs:18-21` and `e2ee.rs:29-33, 77-92`;
 * host `src-tauri/src/web/auth/challenge.rs` `valid_spki`.
 */
object P256 {
    const val SPKI_LENGTH = 91

    /** An uncompressed SEC1 point: `04 || x || y`. */
    const val POINT_LENGTH = 65
    internal const val COORDINATE_LENGTH = 32
    internal const val UNCOMPRESSED_POINT = 0x04

    private val SPKI_PREFIX = hexBytes("3059301306072a8648ce3d020106082a8648ce3d030107034200")
    private val POINT_OFFSET = SPKI_PREFIX.size

    fun generateKeyPair(): P256KeyPair = platformCrypto.generateKeyPair()

    /** [key] as unpadded base64url SPKI DER. */
    fun encodeSpki(key: P256PublicKey): String = Base64Url.encode(spkiDer(key.point))

    /** The 91-byte SPKI DER around a 65-byte uncompressed [point]. */
    fun spkiDer(point: ByteArray): ByteArray {
        require(point.size == POINT_LENGTH && point[0] == UNCOMPRESSED_POINT.toByte()) { "not an uncompressed P-256 point" }
        return SPKI_PREFIX + point
    }

    /**
     * Parses unpadded base64url SPKI DER into a P-256 public key. Refuses anything but the
     * 91-byte uncompressed form, and a point that is not on the curve, with [InvalidKeyException].
     */
    fun parseSpki(spki: String): P256PublicKey {
        val der = Base64Url.decodeOrNull(spki) ?: throw InvalidKeyException("invalid base64url SPKI")
        val prefixMatches = der.size == SPKI_LENGTH &&
            der.copyOfRange(0, POINT_OFFSET).contentEquals(SPKI_PREFIX) &&
            der[POINT_OFFSET] == UNCOMPRESSED_POINT.toByte()
        if (!prefixMatches) throw InvalidKeyException("expected 91-byte P-256 SubjectPublicKeyInfo")
        return platformCrypto.publicKey(der.copyOfRange(POINT_OFFSET, SPKI_LENGTH))
    }

    /** ECDH: the 32-byte x coordinate of the shared point. */
    internal fun ecdh(privateKey: P256PrivateKey, peer: P256PublicKey): ByteArray = platformCrypto.ecdh(privateKey, peer)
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
        return constantTimeEquals(digest(der), expected)
    }

    private fun digest(der: ByteArray): ByteArray = sha256(der).copyOf(LENGTH)
}

internal fun sha256(bytes: ByteArray): ByteArray = platformCrypto.sha256(bytes)

/** `MessageDigest.isEqual`: false on a length mismatch, otherwise time independent of the contents. */
internal fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean {
    if (a.size != b.size) return false
    var difference = 0
    for (index in a.indices) difference = difference or (a[index].toInt() xor b[index].toInt())
    return difference == 0
}

internal fun hexBytes(hex: String): ByteArray {
    require(hex.length % 2 == 0) { "odd-length hex" }
    return ByteArray(hex.length / 2) { index -> hex.substring(index * 2, index * 2 + 2).toInt(16).toByte() }
}
