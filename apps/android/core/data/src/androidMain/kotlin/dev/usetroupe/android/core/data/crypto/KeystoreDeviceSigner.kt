package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.net.crypto.DeviceSigner
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.JcaP256
import java.security.KeyPair
import java.security.Signature
import java.security.interfaces.ECPublicKey

/**
 * A host's device signing key, held in the Android Keystore ([KeyPairProvider]).
 *
 * The public half and a signature are all that ever leaves the Keystore: `Signature` signs
 * inside it and returns DER, which [EcdsaP1363.fromDer] turns into the 64-byte P1363 `r‖s`
 * form the host verifies (`src-tauri/src/web/auth/challenge.rs:340-350`).
 *
 * Signing blocks on the Keystore, so callers sign off the main thread.
 */
class KeystoreDeviceSigner(
    val hostId: String,
    private val keys: KeyPairProvider,
) : DeviceSigner {
    private val alias: String = deviceKeyAlias(hostId)

    private val keyPair: KeyPair by lazy(LazyThreadSafetyMode.SYNCHRONIZED) { keys.getOrCreate(alias) }

    /** Unpadded base64url of the 91-byte SPKI DER, the same string pairing links pin. */
    override val publicSpki: String
        get() = JcaP256.encodeSpki(keyPair.public as ECPublicKey)

    override fun sign(message: ByteArray): ByteArray {
        val der =
            Signature.getInstance(JcaP256.ECDSA_ALGORITHM).run {
                initSign(keyPair.private)
                update(message)
                sign()
            }
        return EcdsaP1363.fromDer(der)
    }

    /** Deletes this host's key from the Keystore. A later signer mints a new one. */
    fun delete() {
        keys.delete(alias)
    }

    /** Safe to print: the public key is public, the private key never leaves the Keystore. */
    override fun toString(): String = "KeystoreDeviceSigner(hostId=$hostId, publicSpki=$publicSpki)"
}

/** [HostKeyManager] over the Android Keystore. */
class KeystoreHostKeys(
    private val keys: KeyPairProvider = AndroidKeystoreKeyPairs(),
) : HostKeyManager {
    override fun signer(hostId: String): DeviceSigner = KeystoreDeviceSigner(hostId, keys)

    override fun delete(hostId: String) {
        keys.delete(deviceKeyAlias(hostId))
    }

    override fun contains(hostId: String): Boolean = keys.contains(deviceKeyAlias(hostId))
}
