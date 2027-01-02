package dev.usetroupe.android.core.net.crypto

import dev.whyoleg.cryptography.CryptographyProvider
import dev.whyoleg.cryptography.DelicateCryptographyApi
import dev.whyoleg.cryptography.algorithms.AES
import dev.whyoleg.cryptography.algorithms.EC
import dev.whyoleg.cryptography.algorithms.ECDH
import dev.whyoleg.cryptography.algorithms.ECDSA
import dev.whyoleg.cryptography.algorithms.HMAC
import dev.whyoleg.cryptography.algorithms.SHA256
import dev.whyoleg.cryptography.providers.cryptokit.CryptoKit
import kotlin.coroutines.cancellation.CancellationException

internal actual val platformCrypto: P256Crypto get() = CryptoKitP256Crypto

/**
 * [P256Crypto] over Apple CryptoKit, through the cryptography-kotlin CryptoKit provider, so the
 * Kotlin/Native test binary runs the golden vectors with no Swift in this repository. Keys
 * travel as SEC1 bytes and are decoded per call, because CryptoKit types signing and
 * key-agreement keys apart. Provider failures surface as [GeneralSecurityException].
 */
internal object CryptoKitP256Crypto : P256Crypto {
    private val provider = CryptographyProvider.CryptoKit
    private val ecdsa = provider.get(ECDSA)
    private val ecdh = provider.get(ECDH)
    private val curve = EC.Curve.P256

    override fun generateKeyPair(): P256KeyPair = guarded {
        val pair = ecdh.keyPairGenerator(curve).generateKeyBlocking()
        P256KeyPair(
            RawPrivateKey(pair.privateKey.encodeToByteArrayBlocking(EC.PrivateKey.Format.RAW)),
            RawPublicKey(pair.publicKey.encodeToByteArrayBlocking(EC.PublicKey.Format.RAW)),
        )
    }

    override fun keyPair(d: ByteArray, point: ByteArray): P256KeyPair {
        val derived = guarded {
            ecdh.privateKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PrivateKey.Format.RAW, d)
                .getPublicKeyBlocking()
                .encodeToByteArrayBlocking(EC.PublicKey.Format.RAW)
        }
        if (!derived.contentEquals(point)) throw InvalidKeyException("public point does not match the private scalar")
        return P256KeyPair(RawPrivateKey(d.copyOf()), RawPublicKey(derived))
    }

    override fun publicKey(point: ByteArray): P256PublicKey {
        if (point.size != P256.POINT_LENGTH || point[0] != P256.UNCOMPRESSED_POINT.toByte()) {
            throw InvalidKeyException("expected an uncompressed P-256 point")
        }
        try {
            ecdh.publicKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PublicKey.Format.RAW, point)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            throw InvalidKeyException("point is not on P-256")
        }
        return RawPublicKey(point.copyOf())
    }

    override fun sign(privateKey: P256PrivateKey, message: ByteArray): ByteArray = guarded {
        ecdsa.privateKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PrivateKey.Format.RAW, raw(privateKey))
            .signatureGenerator(SHA256, ECDSA.SignatureFormat.RAW)
            .generateSignatureBlocking(message)
    }

    override fun verify(publicKey: P256PublicKey, message: ByteArray, signature: ByteArray): Boolean = try {
        ecdsa.publicKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PublicKey.Format.RAW, publicKey.point)
            .signatureVerifier(SHA256, ECDSA.SignatureFormat.RAW)
            .tryVerifySignatureBlocking(message, signature)
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        false
    }

    override fun ecdh(privateKey: P256PrivateKey, peer: P256PublicKey): ByteArray = guarded {
        val peerKey = ecdh.publicKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PublicKey.Format.RAW, peer.point)
        ecdh.privateKeyDecoder(curve).decodeFromByteArrayBlocking(EC.PrivateKey.Format.RAW, raw(privateKey))
            .sharedSecretGenerator()
            .generateSharedSecretToByteArrayBlocking(peerKey)
    }

    override fun sha256(data: ByteArray): ByteArray = guarded { provider.get(SHA256).hasher().hashBlocking(data) }

    override fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray = guarded {
        provider.get(HMAC).keyDecoder(SHA256).decodeFromByteArrayBlocking(HMAC.Key.Format.RAW, key)
            .signatureGenerator()
            .generateSignatureBlocking(data)
    }

    @OptIn(DelicateCryptographyApi::class)
    override fun aesGcmSeal(key: ByteArray, nonce: ByteArray, plaintext: ByteArray): ByteArray = guarded {
        aesGcm(key).encryptWithIvBlocking(nonce, plaintext, null)
    }

    @OptIn(DelicateCryptographyApi::class)
    override fun aesGcmOpen(key: ByteArray, nonce: ByteArray, sealed: ByteArray): ByteArray = guarded {
        aesGcm(key).decryptWithIvBlocking(nonce, sealed, null)
    }

    private fun aesGcm(key: ByteArray) =
        provider.get(AES.GCM).keyDecoder().decodeFromByteArrayBlocking(AES.Key.Format.RAW, key).cipher()

    private fun raw(key: P256PrivateKey): ByteArray =
        (key as? RawPrivateKey ?: throw InvalidKeyException("not a CryptoKit private key")).d

    /** Runs one provider step, turning its failure (an [IllegalStateException] from CryptoKit) into [GeneralSecurityException]. */
    private inline fun <T> guarded(step: () -> T): T = try {
        step()
    } catch (e: CancellationException) {
        throw e
    } catch (e: GeneralSecurityException) {
        throw e
    } catch (e: Exception) {
        throw GeneralSecurityException(e.message ?: "CryptoKit operation failed")
    }
}

private class RawPrivateKey(val d: ByteArray) : P256PrivateKey {
    override fun toString(): String = "RawPrivateKey(<redacted>)"
}

/** Owns its bytes; [point] hands out a copy, as the JCA key does. */
private class RawPublicKey(private val bytes: ByteArray) : P256PublicKey {
    override val point: ByteArray get() = bytes.copyOf()
}
