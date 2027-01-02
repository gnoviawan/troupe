package dev.usetroupe.android.core.net.crypto

/**
 * The platform crypto primitives Troupe's protocol runs on: JCA on the JVM and Android,
 * CryptoKit on iOS. Every byte format around them (SPKI framing, P1363 conversion,
 * transcripts, nonces, HKDF) is common code, so both platforms produce the same bytes and
 * pass the same golden vectors.
 * Internal: callers use the protocol types ([P256], [EcdsaP1363], [E2eeSession]), never raw
 * primitives such as AES-GCM with a caller-chosen nonce.
 */
internal interface P256Crypto {
    /** A fresh random P-256 key pair. */
    fun generateKeyPair(): P256KeyPair

    /**
     * The key pair for a known private scalar [d] (32 bytes, big-endian) whose public point is
     * [point]. Golden vectors and deterministic tests only; an implementation may derive the
     * point from [d] instead of trusting [point].
     */
    fun keyPair(d: ByteArray, point: ByteArray): P256KeyPair

    /**
     * The public key at [point], a 65-byte uncompressed SEC1 point (`04 || x || y`).
     * Throws [InvalidKeyException] unless the point lies on P-256.
     */
    fun publicKey(point: ByteArray): P256PublicKey

    /** ECDSA P-256 / SHA-256 over [message], as a 64-byte IEEE P1363 `r || s` signature. */
    fun sign(privateKey: P256PrivateKey, message: ByteArray): ByteArray

    /**
     * Whether the 64-byte P1363 [signature] over [message] verifies under [publicKey]. False for
     * any refusal, never an exception.
     */
    fun verify(publicKey: P256PublicKey, message: ByteArray, signature: ByteArray): Boolean

    /** ECDH: the 32-byte x coordinate of the shared point. Throws [GeneralSecurityException]. */
    fun ecdh(privateKey: P256PrivateKey, peer: P256PublicKey): ByteArray

    fun sha256(data: ByteArray): ByteArray

    fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray

    /** AES-256-GCM with a 12-byte [nonce], empty AAD and a 128-bit tag: ciphertext then tag. */
    fun aesGcmSeal(key: ByteArray, nonce: ByteArray, plaintext: ByteArray): ByteArray

    /** The inverse of [aesGcmSeal]. Throws [GeneralSecurityException] when the tag does not verify. */
    fun aesGcmOpen(key: ByteArray, nonce: ByteArray, sealed: ByteArray): ByteArray
}

/** A P-256 private key held by the platform crypto. */
interface P256PrivateKey

/** A P-256 public key known to lie on the curve. */
interface P256PublicKey {
    /** The 65-byte uncompressed SEC1 point. */
    val point: ByteArray
}

class P256KeyPair(val privateKey: P256PrivateKey, val publicKey: P256PublicKey) {
    override fun toString(): String = "P256KeyPair(privateKey=<redacted>)"
}

/** This platform's [P256Crypto]. */
internal expect val platformCrypto: P256Crypto
