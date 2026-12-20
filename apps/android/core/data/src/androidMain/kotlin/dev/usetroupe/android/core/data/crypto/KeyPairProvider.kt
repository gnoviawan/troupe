package dev.usetroupe.android.core.data.crypto

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.spec.ECGenParameterSpec

/**
 * Where a host's device signing key lives.
 *
 * The app uses [AndroidKeystoreKeyPairs]: the private key is generated inside the Android
 * Keystore, is non-exportable, and survives process death. Tests use a software provider so
 * the seam runs on a plain JVM (see `SoftwareKeyPairs` in the test sources).
 *
 * The seam exists because `KeyPairGenerator.getInstance("EC", "AndroidKeyStore")` only works
 * on a device or emulator; nothing in this module may require one to be tested.
 */
interface KeyPairProvider {
    /** The P-256 key pair stored under [alias], generated on first use. */
    fun getOrCreate(alias: String): KeyPair

    /** Removes [alias]; a later [getOrCreate] mints a fresh key. */
    fun delete(alias: String)

    fun contains(alias: String): Boolean
}

/**
 * P-256 signing keys in the Android Keystore (`AndroidKeyStore` provider, spec §6.2).
 *
 * The keys are `PURPOSE_SIGN` + `DIGEST_SHA256` with no user authentication: a background
 * reconnect must be able to sign without the screen on (§1.2). StrongBox is not requested;
 * the TEE-backed default is what every device with a Keystore gets, and StrongBox enrolment
 * fails often enough to be a follow-up rather than a load-bearing choice.
 */
class AndroidKeystoreKeyPairs : KeyPairProvider {
    private val lock = Any()
    private val keyStore: KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    override fun getOrCreate(alias: String): KeyPair = synchronized(lock) {
        existing(alias) ?: generate(alias)
    }

    override fun delete(alias: String) {
        synchronized(lock) { keyStore.deleteEntry(alias) }
    }

    override fun contains(alias: String): Boolean = synchronized(lock) { keyStore.containsAlias(alias) }

    private fun existing(alias: String): KeyPair? {
        val entry = keyStore.getEntry(alias, null) as? KeyStore.PrivateKeyEntry ?: return null
        return KeyPair(entry.certificate.publicKey, entry.privateKey)
    }

    private fun generate(alias: String): KeyPair {
        val spec =
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec(CURVE))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .setUserAuthenticationRequired(false)
                .build()
        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER)
        generator.initialize(spec)
        return generator.generateKeyPair()
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val CURVE = "secp256r1"
    }
}
