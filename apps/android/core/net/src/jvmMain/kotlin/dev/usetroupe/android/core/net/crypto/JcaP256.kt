package dev.usetroupe.android.core.net.crypto

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECFieldFp
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPrivateKeySpec
import java.security.spec.ECPublicKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

internal actual val platformCrypto: P256Crypto get() = JcaP256Crypto

/** JCA-typed P-256 helpers for code that holds `java.security` keys, such as the Android Keystore signer. */
object JcaP256 {
    /** The JCA name of ECDSA P-256 / SHA-256; JCA signs and verifies DER ([EcdsaP1363] converts). */
    const val ECDSA_ALGORITHM = "SHA256withECDSA"

    /** The curve parameters, read from a platform-generated key so every provider agrees. */
    val params: ECParameterSpec by lazy { (generateKeyPair().public as ECPublicKey).params }

    fun generateKeyPair(): KeyPair =
        KeyPairGenerator.getInstance("EC")
            .apply { initialize(ECGenParameterSpec("secp256r1")) }
            .generateKeyPair()

    /** [key] as unpadded base64url SPKI DER. */
    fun encodeSpki(key: ECPublicKey): String = Base64Url.encode(P256.spkiDer(point(key)))

    /** [key] as the 65-byte uncompressed point, built from its coordinates rather than the provider's encoding. */
    fun point(key: ECPublicKey): ByteArray {
        require(key.params.order == params.order) { "not a P-256 key" }
        val point = ByteArray(P256.POINT_LENGTH)
        point[0] = P256.UNCOMPRESSED_POINT.toByte()
        fixedWidth(key.w.affineX).copyInto(point, 1)
        fixedWidth(key.w.affineY).copyInto(point, 1 + P256.COORDINATE_LENGTH)
        return point
    }

    /** The public key at a 65-byte uncompressed [point]; [InvalidKeyException] unless it is on P-256. */
    fun publicKey(point: ByteArray): ECPublicKey {
        if (point.size != P256.POINT_LENGTH || point[0] != P256.UNCOMPRESSED_POINT.toByte()) {
            throw InvalidKeyException("expected an uncompressed P-256 point")
        }
        val x = BigInteger(1, point.copyOfRange(1, 1 + P256.COORDINATE_LENGTH))
        val y = BigInteger(1, point.copyOfRange(1 + P256.COORDINATE_LENGTH, P256.POINT_LENGTH))
        if (!onCurve(x, y)) throw InvalidKeyException("point is not on P-256")
        return KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(ECPoint(x, y), params)) as ECPublicKey
    }

    /** A JCA key pair as the [P256Crypto] seam's types. */
    fun wrap(keyPair: KeyPair): P256KeyPair =
        P256KeyPair(JcaPrivateKey(keyPair.private), JcaPublicKey(keyPair.public as ECPublicKey))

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
            bytes.size == P256.COORDINATE_LENGTH -> bytes
            bytes.size > P256.COORDINATE_LENGTH -> bytes.copyOfRange(bytes.size - P256.COORDINATE_LENGTH, bytes.size)
            else -> ByteArray(P256.COORDINATE_LENGTH - bytes.size) + bytes
        }
    }
}

internal class JcaPrivateKey(val key: PrivateKey) : P256PrivateKey {
    override fun toString(): String = "JcaPrivateKey(<redacted>)"
}

internal class JcaPublicKey(val key: ECPublicKey) : P256PublicKey {
    override val point: ByteArray get() = JcaP256.point(key)
}

/** [P256Crypto] over the default JCA providers. */
internal object JcaP256Crypto : P256Crypto {
    private const val HMAC = "HmacSHA256"
    private const val TAG_BITS = 128

    override fun generateKeyPair(): P256KeyPair = JcaP256.wrap(JcaP256.generateKeyPair())

    override fun keyPair(d: ByteArray, point: ByteArray): P256KeyPair {
        val privateKey = KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(1, d), JcaP256.params))
        return P256KeyPair(JcaPrivateKey(privateKey), JcaPublicKey(JcaP256.publicKey(point)))
    }

    override fun publicKey(point: ByteArray): P256PublicKey = JcaPublicKey(JcaP256.publicKey(point))

    override fun sign(privateKey: P256PrivateKey, message: ByteArray): ByteArray {
        val der = Signature.getInstance(JcaP256.ECDSA_ALGORITHM).run {
            initSign(jca(privateKey))
            update(message)
            sign()
        }
        return EcdsaP1363.fromDer(der)
    }

    /** False for any provider failure (unknown algorithm, unusable key), so a refusal never escapes. */
    override fun verify(publicKey: P256PublicKey, message: ByteArray, signature: ByteArray): Boolean = try {
        Signature.getInstance(JcaP256.ECDSA_ALGORITHM).run {
            initVerify(jca(publicKey))
            update(message)
            verify(EcdsaP1363.toDer(signature))
        }
    } catch (_: GeneralSecurityException) {
        false
    }

    override fun ecdh(privateKey: P256PrivateKey, peer: P256PublicKey): ByteArray =
        KeyAgreement.getInstance("ECDH").run {
            init(jca(privateKey))
            doPhase(jca(peer), true)
            generateSecret()
        }

    override fun sha256(data: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(data)

    override fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray =
        Mac.getInstance(HMAC).apply { init(SecretKeySpec(key, HMAC)) }.doFinal(data)

    override fun aesGcmSeal(key: ByteArray, nonce: ByteArray, plaintext: ByteArray): ByteArray =
        gcm(Cipher.ENCRYPT_MODE, key, nonce).doFinal(plaintext)

    override fun aesGcmOpen(key: ByteArray, nonce: ByteArray, sealed: ByteArray): ByteArray =
        gcm(Cipher.DECRYPT_MODE, key, nonce).doFinal(sealed)

    private fun gcm(mode: Int, key: ByteArray, nonce: ByteArray): Cipher =
        Cipher.getInstance("AES/GCM/NoPadding").apply { init(mode, SecretKeySpec(key, "AES"), GCMParameterSpec(TAG_BITS, nonce)) }

    private fun jca(key: P256PrivateKey): PrivateKey =
        (key as? JcaPrivateKey ?: throw InvalidKeyException("not a JCA private key")).key

    private fun jca(key: P256PublicKey): ECPublicKey =
        (key as? JcaPublicKey)?.key ?: JcaP256.publicKey(key.point)
}
