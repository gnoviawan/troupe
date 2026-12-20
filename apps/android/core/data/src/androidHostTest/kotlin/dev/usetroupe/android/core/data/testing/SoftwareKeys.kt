package dev.usetroupe.android.core.data.testing

import dev.usetroupe.android.core.data.crypto.KeyPairProvider
import dev.usetroupe.android.core.data.crypto.SecretKeyProvider
import dev.usetroupe.android.core.net.crypto.JcaP256
import java.security.KeyPair
import javax.crypto.SecretKey
import javax.crypto.spec.SecretKeySpec

/**
 * A [KeyPairProvider] over software JCA keys: the seam that lets the Keystore signer run on a
 * plain JVM. Keys are generated with the same `secp256r1` curve the device uses.
 */
class SoftwareKeyPairs : KeyPairProvider {
    private val keys = mutableMapOf<String, KeyPair>()

    override fun getOrCreate(alias: String): KeyPair =
        keys.getOrPut(alias) { JcaP256.generateKeyPair() }

    override fun delete(alias: String) {
        keys.remove(alias)
    }

    override fun contains(alias: String): Boolean = keys.containsKey(alias)

    /** How many keys are held, for assertions about create-or-load. */
    val size: Int get() = keys.size
}

/** A [SecretKeyProvider] over one random in-memory AES-256 key, for the cipher round trips. */
class SoftwareSecretKeys : SecretKeyProvider {
    private val key: SecretKey = SecretKeySpec(ByteArray(32) { (it * 7 + 11).toByte() }, "AES")

    override fun secretKey(): SecretKey = key
}

/** A second key with different bytes, so a store written with one cannot be read with the other. */
class OtherSoftwareSecretKeys : SecretKeyProvider {
    private val key: SecretKey = SecretKeySpec(ByteArray(32) { (it * 13 + 3).toByte() }, "AES")

    override fun secretKey(): SecretKey = key
}
