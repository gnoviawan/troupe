package dev.usetroupe.android.core.data.crypto

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * AES-256-GCM at-rest encryption for the two secrets this module persists: the Connect
 * session token (DataStore) and one device `credential` per host (Room).
 *
 * Decision (recorded in the unit report): DataStore + a Keystore AES key rather than Jetpack
 * Security. Jetpack Security's `EncryptedSharedPreferences`/`MasterKey` path is in
 * maintenance, and it hides the key lifecycle this module has to control anyway (the same key
 * seals Room columns, which `EncryptedFile` cannot do).
 *
 * The sealed blob is `version(1) ‖ iv(12) ‖ ciphertext+tag`, single key, no AAD. IVs come
 * from the cipher, which is the only supported way to get a random IV out of the Android
 * Keystore.
 */
interface SecretCipher {
    fun seal(plaintext: ByteArray): ByteArray

    /** Throws [javax.crypto.AEADBadTagException] and friends on a wrong key or tampered blob. */
    fun open(sealed: ByteArray): ByteArray
}

/** The key source behind [AesGcmSecretCipher]: the Android Keystore in the app, a plain key in tests. */
fun interface SecretKeyProvider {
    fun secretKey(): SecretKey
}

/** [SecretCipher] over AES-256-GCM. */
class AesGcmSecretCipher(private val keys: SecretKeyProvider) : SecretCipher {
    override fun seal(plaintext: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, keys.secretKey())
        val iv = cipher.iv
        check(iv.size == IV_LENGTH) { "expected a $IV_LENGTH-byte GCM IV, got ${iv.size}" }
        return byteArrayOf(VERSION.toByte()) + iv + cipher.doFinal(plaintext)
    }

    override fun open(sealed: ByteArray): ByteArray {
        require(sealed.size > HEADER_LENGTH) { "sealed secret is too short" }
        require(sealed[0] == VERSION.toByte()) { "unsupported sealed secret version ${sealed[0]}" }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE,
            keys.secretKey(),
            GCMParameterSpec(TAG_BITS, sealed, 1, IV_LENGTH),
        )
        return cipher.doFinal(sealed, HEADER_LENGTH, sealed.size - HEADER_LENGTH)
    }

    companion object {
        const val VERSION = 1
        const val IV_LENGTH = 12
        const val TAG_BITS = 128
        const val HEADER_LENGTH = IV_LENGTH + 1
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}

/**
 * The app's AES key: one 256-bit key in the Android Keystore under [alias], created on first
 * use. Keystore keys do not survive a backup restore or an app data reset, which is why the
 * sealed blobs are excluded from backup rather than recovered.
 */
class AndroidKeystoreSecretKeys(
    private val alias: String = DEFAULT_ALIAS,
) : SecretKeyProvider {
    private val lock = Any()

    @Volatile
    private var cached: SecretKey? = null

    override fun secretKey(): SecretKey {
        cached?.let { return it }
        return synchronized(lock) {
            cached ?: load().also { cached = it }
        }
    }

    private fun load(): SecretKey {
        val keyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }
        val existing = (keyStore.getEntry(alias, null) as? KeyStore.SecretKeyEntry)?.secretKey
        if (existing != null) return existing
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(KEY_BITS)
                .setUserAuthenticationRequired(false)
                .build()
        )
        return generator.generateKey()
    }

    companion object {
        /** Shared by the Connect session and every host credential. */
        const val DEFAULT_ALIAS = "troupe.secrets.v1"

        private const val PROVIDER = "AndroidKeyStore"
        private const val KEY_BITS = 256
    }
}
