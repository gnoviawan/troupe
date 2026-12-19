package dev.usetroupe.android.core.net.crypto

import java.security.KeyPair
import java.security.Signature
import java.security.interfaces.ECPublicKey

/**
 * A device's per-host P-256 signing key. The Android Keystore implementation lives in
 * `:core:data`; [SoftwareDeviceSigner] serves tests and any software-held key.
 */
interface DeviceSigner {
    /** The public key as unpadded base64url SPKI DER (91 bytes, 122 characters). */
    val publicSpki: String

    /** ECDSA P-256 / SHA-256 over [message], as a 64-byte IEEE P1363 `r || s` signature. */
    fun sign(message: ByteArray): ByteArray
}

/** [DeviceSigner.sign] as unpadded base64url, refusing a signer that broke the 64-byte contract. */
fun DeviceSigner.signBase64Url(message: ByteArray): String {
    val signature = sign(message)
    check(signature.size == EcdsaP1363.SIGNATURE_LENGTH) { "device signer returned ${signature.size} bytes" }
    return Base64Url.encode(signature)
}

/** A [DeviceSigner] over a software key pair; signs through JCA DER and converts to P1363. */
class SoftwareDeviceSigner(private val keyPair: KeyPair) : DeviceSigner {
    override val publicSpki: String = P256.encodeSpki(keyPair.public as ECPublicKey)

    override fun sign(message: ByteArray): ByteArray {
        val der = Signature.getInstance(EcdsaP1363.ALGORITHM).run {
            initSign(keyPair.private)
            update(message)
            sign()
        }
        return EcdsaP1363.fromDer(der)
    }

    override fun toString(): String = "SoftwareDeviceSigner(publicSpki=$publicSpki, privateKey=<redacted>)"

    companion object {
        fun generate(): SoftwareDeviceSigner = SoftwareDeviceSigner(P256.generateKeyPair())
    }
}
