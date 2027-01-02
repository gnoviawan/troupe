package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.net.crypto.DeviceSigner

/**
 * The two platform secrets behind this module, each one interface with a class per platform.
 *
 * - [HostKeyManager] holds the per-host P-256 device keys: the Android Keystore
 *   (`KeystoreHostKeys`) or the iOS Keychain (`KeychainHostKeys`). Private keys never leave it.
 * - [SecretCipher] seals what this module persists: the Connect session token (DataStore) and
 *   one device `credential` per host (Room). AES-256-GCM under a Keystore key on Android
 *   (`AesGcmSecretCipher`), ECIES under a Keychain key on iOS (`KeychainSecretCipher`).
 */

/** The key store alias prefix for a device key (spec §6.2: `troupe.device.<hostId>`). */
const val DEVICE_KEY_ALIAS_PREFIX = "troupe.device."

/** One device key per host; a host id with control characters or blank is refused. */
fun deviceKeyAlias(hostId: String): String {
    require(hostId.isNotBlank()) { "host id must not be blank" }
    require(hostId.none { it.isISOControl() }) { "host id must not carry control characters" }
    return DEVICE_KEY_ALIAS_PREFIX + hostId
}

/**
 * The per-host device keys, as the storage layer needs them: one signer per host for the
 * socket layer, and a delete for host removal (spec §8.1 item 8, `chats → credential → key →
 * row`).
 */
interface HostKeyManager {
    fun signer(hostId: String): DeviceSigner
    fun delete(hostId: String)
    fun contains(hostId: String): Boolean
}

/**
 * At-rest encryption for this module's secrets. [open] throws on a wrong key or a tampered
 * blob; callers treat that as "no secret stored".
 */
interface SecretCipher {
    fun seal(plaintext: ByteArray): ByteArray

    fun open(sealed: ByteArray): ByteArray
}
