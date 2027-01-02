package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.net.crypto.Base64Url
import dev.usetroupe.android.core.net.crypto.DeviceSigner
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import platform.CoreFoundation.CFErrorRefVar
import platform.CoreFoundation.CFRelease
import platform.Security.SecKeyCopyPublicKey
import platform.Security.SecKeyCreateDecryptedData
import platform.Security.SecKeyCreateEncryptedData
import platform.Security.SecKeyCreateSignature
import platform.Security.SecKeyRef
import platform.Security.kSecKeyAlgorithmECDSASignatureMessageX962SHA256
import platform.Security.kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM

/**
 * A host's device signing key in the Keychain or Secure Enclave ([KeychainKeys]), the iOS
 * counterpart of `KeystoreDeviceSigner`. The private key never leaves it: the Security
 * framework signs and returns DER, which [EcdsaP1363.fromDer] turns into the 64-byte P1363
 * `r‖s` form the host verifies.
 *
 * Like the Keystore signer, it creates the key on first use and then keeps to that key: once
 * the host is removed and its key deleted, this signer fails rather than mint an orphan key.
 */
class KeychainDeviceSigner(val hostId: String) : DeviceSigner {
    private val tag: String = deviceKeyAlias(hostId)

    private val created: Unit by lazy { CFRelease(KeychainKeys.findOrCreate(tag)) }

    override val publicSpki: String
        get() = withOwnKey { key -> Base64Url.encode(P256.spkiDer(KeychainKeys.publicPoint(key))) }

    override fun sign(message: ByteArray): ByteArray = withOwnKey { key ->
        val data = cfData(message)
        try {
            memScoped {
                val error = alloc<CFErrorRefVar>()
                val der = SecKeyCreateSignature(key, kSecKeyAlgorithmECDSASignatureMessageX962SHA256, data, error.ptr)
                    ?: throw failure("SecKeyCreateSignature", error.value)
                EcdsaP1363.fromDer(takeData(der))
            }
        } finally {
            CFRelease(data)
        }
    }

    /** Where this host's key lives. */
    val storage: KeyStorage?
        get() = KeychainKeys.storage(tag)

    private inline fun <T> withOwnKey(block: (SecKeyRef) -> T): T {
        created
        val key = KeychainKeys.find(tag) ?: throw KeychainException("the device key for $hostId was deleted")
        try {
            return block(key)
        } finally {
            CFRelease(key)
        }
    }

    override fun toString(): String = "KeychainDeviceSigner(hostId=$hostId)"
}

/** [HostKeyManager] over the Keychain: the iOS counterpart of `KeystoreHostKeys`. */
class KeychainHostKeys : HostKeyManager {
    override fun signer(hostId: String): DeviceSigner = KeychainDeviceSigner(hostId)

    override fun delete(hostId: String) {
        KeychainKeys.delete(deviceKeyAlias(hostId))
    }

    override fun contains(hostId: String): Boolean = KeychainKeys.contains(deviceKeyAlias(hostId))
}

/**
 * [SecretCipher] on iOS: ECIES (ephemeral ECDH on P-256, X9.63 KDF with SHA-256, AES-GCM with
 * a variable IV) to a P-256 key under [tag] in the Keychain or Secure Enclave. Unlike Android's
 * AES key, the Secure Enclave cannot hold a symmetric key, and ECIES is the Security
 * framework's sealed-box primitive for an enclave key.
 *
 * The sealed blob is `version(2) ‖ ecies`; the version differs from Android's `1` so a blob is
 * never read by the wrong scheme. [open] throws [KeychainException] on a wrong key or a
 * tampered blob.
 */
class KeychainSecretCipher(private val tag: String = DEFAULT_TAG) : SecretCipher {
    override fun seal(plaintext: ByteArray): ByteArray = withKey(tag) { privateKey ->
        val publicKey = SecKeyCopyPublicKey(privateKey) ?: throw KeychainException("SecKeyCopyPublicKey returned no key")
        val data = cfData(plaintext)
        try {
            memScoped {
                val error = alloc<CFErrorRefVar>()
                val sealed = SecKeyCreateEncryptedData(publicKey, ALGORITHM, data, error.ptr)
                    ?: throw failure("SecKeyCreateEncryptedData", error.value)
                byteArrayOf(VERSION) + takeData(sealed)
            }
        } finally {
            CFRelease(data)
            CFRelease(publicKey)
        }
    }

    override fun open(sealed: ByteArray): ByteArray {
        if (sealed.size <= 1 || sealed[0] != VERSION) throw KeychainException("unsupported sealed secret")
        return withKey(tag) { privateKey ->
            val data = cfData(sealed.copyOfRange(1, sealed.size))
            try {
                memScoped {
                    val error = alloc<CFErrorRefVar>()
                    val plaintext = SecKeyCreateDecryptedData(privateKey, ALGORITHM, data, error.ptr)
                        ?: throw failure("SecKeyCreateDecryptedData", error.value)
                    takeData(plaintext)
                }
            } finally {
                CFRelease(data)
            }
        }
    }

    /** Where the sealing key lives. */
    val storage: KeyStorage?
        get() = KeychainKeys.storage(tag)

    companion object {
        /** Shared by the Connect session and every host credential, like Android's alias. */
        const val DEFAULT_TAG = "troupe.secrets.v1"

        private const val VERSION: Byte = 2
        private val ALGORITHM = kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM
    }
}

/** Runs [block] with the private key under [tag] (created on first use) and releases it after. */
private inline fun <T> withKey(tag: String, block: (SecKeyRef) -> T): T {
    val key = KeychainKeys.findOrCreate(tag)
    try {
        return block(key)
    } finally {
        CFRelease(key)
    }
}
