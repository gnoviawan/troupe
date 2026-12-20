package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.data.platformWarn
import dev.usetroupe.android.core.data.toByteArray
import dev.usetroupe.android.core.data.toNSData
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized
import kotlinx.cinterop.alloc
import kotlinx.cinterop.convert
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.value
import platform.CoreFoundation.CFDataRef
import platform.CoreFoundation.CFDictionaryAddValue
import platform.CoreFoundation.CFDictionaryCreateMutable
import platform.CoreFoundation.CFDictionaryRef
import platform.CoreFoundation.CFErrorRefVar
import platform.CoreFoundation.CFMutableDictionaryRef
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFRetain
import platform.CoreFoundation.CFStringRef
import platform.CoreFoundation.CFTypeRef
import platform.CoreFoundation.CFTypeRefVar
import platform.CoreFoundation.kCFBooleanTrue
import platform.CoreFoundation.kCFTypeDictionaryKeyCallBacks
import platform.CoreFoundation.kCFTypeDictionaryValueCallBacks
import platform.Foundation.CFBridgingRelease
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSData
import platform.Foundation.NSError
import platform.Foundation.NSNumber
import platform.Security.SecAccessControlCreateWithFlags
import platform.Security.SecItemCopyMatching
import platform.Security.SecItemDelete
import platform.Security.SecKeyCopyExternalRepresentation
import platform.Security.SecKeyCopyPublicKey
import platform.Security.SecKeyCreateRandomKey
import platform.Security.SecKeyRef
import platform.Security.errSecItemNotFound
import platform.Security.errSecSuccess
import platform.Security.kSecAccessControlPrivateKeyUsage
import platform.Security.kSecAttrAccessControl
import platform.Security.kSecAttrAccessible
import platform.Security.kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
import platform.Security.kSecAttrApplicationTag
import platform.Security.kSecAttrIsPermanent
import platform.Security.kSecAttrKeyClass
import platform.Security.kSecAttrKeyClassPrivate
import platform.Security.kSecAttrKeySizeInBits
import platform.Security.kSecAttrKeyType
import platform.Security.kSecAttrKeyTypeECSECPrimeRandom
import platform.Security.kSecAttrTokenID
import platform.Security.kSecAttrTokenIDSecureEnclave
import platform.Security.kSecClass
import platform.Security.kSecClassKey
import platform.Security.kSecMatchLimit
import platform.Security.kSecMatchLimitAll
import platform.Security.kSecPrivateKeyAttrs
import platform.Security.kSecReturnAttributes
import platform.Security.kSecReturnRef

/** A Keychain or Security framework call failed; the message names the call, never key material. */
class KeychainException(message: String) : Exception(message)

/**
 * Where a P-256 private key lives on iOS: the Secure Enclave when the device has one, otherwise
 * a software key in the Keychain. A simulator on an Apple silicon Mac reports the Secure
 * Enclave too (the CI runner does). Both are `AfterFirstUnlockThisDeviceOnly`, so a background
 * reconnect can sign with the screen locked and the key never leaves the device through a
 * backup.
 */
enum class KeyStorage { SecureEnclave, Keychain }

/**
 * The Keychain items behind the iOS credential classes: one P-256 private key per tag
 * (`kSecClassKey`, `kSecAttrApplicationTag`), created on first use. Every function returns a
 * +1 `SecKeyRef` the caller releases, or works on the tag alone.
 */
internal object KeychainKeys {
    private val lock = SynchronizedObject()

    /** The private key stored under [tag], or null when there is none. */
    fun find(tag: String): SecKeyRef? = memScoped {
        val query = dictionary(
            kSecClass to kSecClassKey,
            kSecAttrKeyType to kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeyClass to kSecAttrKeyClassPrivate,
            kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
            kSecReturnRef to kCFBooleanTrue,
        )
        val result = alloc<CFTypeRefVar>()
        val status = try {
            SecItemCopyMatching(query, result.ptr)
        } finally {
            CFRelease(query)
        }
        when (status) {
            errSecSuccess -> {
                val key: SecKeyRef? = result.value?.reinterpret()
                key
            }
            errSecItemNotFound -> null
            else -> throw KeychainException("SecItemCopyMatching failed with status $status")
        }
    }

    /**
     * The key under [tag], generating it when there is none: in the Secure Enclave, or, when
     * that fails, as a Keychain software key. The fallback is logged, since it is permanent for
     * that key.
     */
    fun findOrCreate(tag: String): SecKeyRef = synchronized(lock) {
        find(tag) ?: try {
            create(tag, KeyStorage.SecureEnclave)
        } catch (e: KeychainException) {
            platformWarn(TAG, "no Secure Enclave key for $tag; using a Keychain key", e)
            create(tag, KeyStorage.Keychain)
        }
    }

    /**
     * Deletes every key whose tag starts with [prefix]. Keychain items outlive an uninstall
     * while the app container does not, so a fresh install clears what an earlier one left.
     */
    fun deleteAll(prefix: String) {
        val tagKey = CFBridgingRelease(CFRetain(kSecAttrApplicationTag))
        for (item in allKeyAttributes()) {
            val tag = (item[tagKey] as? NSData)?.toByteArray()?.decodeToString() ?: continue
            if (tag.startsWith(prefix)) delete(tag)
        }
    }

    /** The stored attributes of the private key under [tag], keyed by attribute name. */
    fun attributes(tag: String): Map<*, *>? = memScoped {
        val query = dictionary(
            kSecClass to kSecClassKey,
            kSecAttrKeyClass to kSecAttrKeyClassPrivate,
            kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
            kSecReturnAttributes to kCFBooleanTrue,
        )
        val result = alloc<CFTypeRefVar>()
        val status = try {
            SecItemCopyMatching(query, result.ptr)
        } finally {
            CFRelease(query)
        }
        when (status) {
            errSecSuccess -> CFBridgingRelease(result.value) as? Map<*, *>
            errSecItemNotFound -> null
            else -> throw KeychainException("SecItemCopyMatching failed with status $status")
        }
    }

    private fun allKeyAttributes(): List<Map<*, *>> = memScoped {
        val query = dictionary(
            kSecClass to kSecClassKey,
            kSecReturnAttributes to kCFBooleanTrue,
            kSecMatchLimit to kSecMatchLimitAll,
        )
        val result = alloc<CFTypeRefVar>()
        val status = try {
            SecItemCopyMatching(query, result.ptr)
        } finally {
            CFRelease(query)
        }
        when (status) {
            errSecSuccess -> (CFBridgingRelease(result.value) as? List<*>).orEmpty().filterIsInstance<Map<*, *>>()
            errSecItemNotFound -> emptyList()
            else -> throw KeychainException("SecItemCopyMatching failed with status $status")
        }
    }

    /** Where the key under [tag] lives, or null when there is none. */
    fun storage(tag: String): KeyStorage? = memScoped {
        val query = dictionary(
            kSecClass to kSecClassKey,
            kSecAttrKeyClass to kSecAttrKeyClassPrivate,
            kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
            kSecAttrTokenID to kSecAttrTokenIDSecureEnclave,
        )
        val status = try {
            SecItemCopyMatching(query, null)
        } finally {
            CFRelease(query)
        }
        when {
            status == errSecSuccess -> KeyStorage.SecureEnclave
            find(tag)?.also { CFRelease(it) } != null -> KeyStorage.Keychain
            else -> null
        }
    }

    fun contains(tag: String): Boolean = find(tag)?.also { CFRelease(it) } != null

    fun delete(tag: String) {
        val query = dictionary(
            kSecClass to kSecClassKey,
            kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
        )
        val status = try {
            SecItemDelete(query)
        } finally {
            CFRelease(query)
        }
        if (status != errSecSuccess && status != errSecItemNotFound) {
            throw KeychainException("SecItemDelete failed with status $status")
        }
    }

    /** The 65-byte uncompressed X9.63 public point of [privateKey]. */
    fun publicPoint(privateKey: SecKeyRef): ByteArray {
        val publicKey = SecKeyCopyPublicKey(privateKey) ?: throw KeychainException("SecKeyCopyPublicKey returned no key")
        try {
            return memScoped {
                val error = alloc<CFErrorRefVar>()
                val data = SecKeyCopyExternalRepresentation(publicKey, error.ptr)
                    ?: throw failure("SecKeyCopyExternalRepresentation", error.value)
                takeData(data)
            }
        } finally {
            CFRelease(publicKey)
        }
    }

    /** Generates a key under [tag] in [storage]; throws with the framework's error when it can't. */
    internal fun create(tag: String, storage: KeyStorage): SecKeyRef = memScoped {
        val privateAttributes = when (storage) {
            KeyStorage.SecureEnclave -> {
                val accessError = alloc<CFErrorRefVar>()
                val access = SecAccessControlCreateWithFlags(
                    null,
                    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                    kSecAccessControlPrivateKeyUsage,
                    accessError.ptr,
                ) ?: throw failure("SecAccessControlCreateWithFlags", accessError.value)
                dictionary(
                    kSecAttrIsPermanent to kCFBooleanTrue,
                    kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
                    kSecAttrAccessControl to Retained(access),
                )
            }
            KeyStorage.Keychain -> dictionary(
                kSecAttrIsPermanent to kCFBooleanTrue,
                kSecAttrApplicationTag to retained(tag.encodeToByteArray().toNSData()),
                kSecAttrAccessible to kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            )
        }
        val attributes = if (storage == KeyStorage.SecureEnclave) {
            dictionary(
                kSecAttrKeyType to kSecAttrKeyTypeECSECPrimeRandom,
                kSecAttrKeySizeInBits to retained(NSNumber(int = KEY_BITS)),
                kSecAttrTokenID to kSecAttrTokenIDSecureEnclave,
                kSecPrivateKeyAttrs to Retained(privateAttributes),
            )
        } else {
            dictionary(
                kSecAttrKeyType to kSecAttrKeyTypeECSECPrimeRandom,
                kSecAttrKeySizeInBits to retained(NSNumber(int = KEY_BITS)),
                kSecPrivateKeyAttrs to Retained(privateAttributes),
            )
        }
        val error = alloc<CFErrorRefVar>()
        try {
            SecKeyCreateRandomKey(attributes, error.ptr)
                ?: throw failure("SecKeyCreateRandomKey ($storage)", error.value)
        } finally {
            CFRelease(attributes)
        }
    }

    private const val KEY_BITS = 256
    private const val TAG = "TroupeKeychain"
}

/**
 * Wraps a dictionary value that this file created (+1) so [dictionary] releases it once the
 * dictionary holds its own reference. Constants and borrowed values go in unwrapped.
 */
internal class Retained(val ref: CFTypeRef?)

internal fun retained(value: Any): Retained = Retained(CFBridgingRetain(value))

/**
 * A CF dictionary with retaining callbacks, so it owns its values; the caller releases it.
 * [Retained] values (including nested dictionaries this file built) are released after insertion.
 */
internal fun dictionary(vararg entries: Pair<CFStringRef?, Any?>): CFDictionaryRef? {
    val dictionary: CFMutableDictionaryRef? = CFDictionaryCreateMutable(
        null,
        entries.size.convert(),
        kCFTypeDictionaryKeyCallBacks.ptr,
        kCFTypeDictionaryValueCallBacks.ptr,
    )
    for ((key, value) in entries) {
        when (value) {
            is Retained -> {
                CFDictionaryAddValue(dictionary, key, value.ref)
                CFRelease(value.ref)
            }
            else -> CFDictionaryAddValue(dictionary, key, value as CFTypeRef?)
        }
    }
    return dictionary
}

/** Takes ownership of a +1 `CFDataRef` and copies it out. */
internal fun takeData(data: CFDataRef): ByteArray = (CFBridgingRelease(data) as NSData).toByteArray()

/** A +1 `CFDataRef` for [bytes]; the caller releases it. */
internal fun cfData(bytes: ByteArray): CFDataRef? {
    val data: CFDataRef? = CFBridgingRetain(bytes.toNSData())?.reinterpret()
    return data
}

/** A [KeychainException] for a failed call, consuming the +1 `CFErrorRef` if there is one. */
internal fun failure(call: String, error: platform.CoreFoundation.CFErrorRef?): KeychainException {
    val described = error?.let { (CFBridgingRelease(it) as? NSError)?.let { e -> " (${e.domain} ${e.code})" } }.orEmpty()
    return KeychainException("$call failed$described")
}
