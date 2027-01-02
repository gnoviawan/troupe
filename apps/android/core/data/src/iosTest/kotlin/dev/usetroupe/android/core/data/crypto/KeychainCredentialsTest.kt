package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFRetain
import platform.Foundation.CFBridgingRelease
import platform.Foundation.NSNumber
import platform.Security.kSecAttrAccessible
import platform.Security.kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
import platform.Security.kSecAttrSynchronizable
import platform.Security.kSecAttrTokenID
import platform.Security.kSecAttrTokenIDSecureEnclave
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The iOS credential seam on the simulator's Keychain: signing keys and the sealing cipher. */
class KeychainCredentialsTest {
    private val hostId = "test-host-${randomUuid()}"
    private val cipherTag = "test.secrets.${randomUuid()}"
    private val hostKeys = KeychainHostKeys()

    @AfterTest
    fun tearDown() {
        hostKeys.delete(hostId)
        KeychainKeys.delete(cipherTag)
    }

    @Test
    fun a_signature_verifies_against_the_published_spki() {
        val signer = hostKeys.signer(hostId)
        val message = "authChallenge nonce".encodeToByteArray()
        val signature = signer.sign(message)
        assertEquals(EcdsaP1363.SIGNATURE_LENGTH, signature.size)
        assertTrue(EcdsaP1363.verify(P256.parseSpki(signer.publicSpki), message, signature), "verifies with CryptoKit")
        assertFalse(EcdsaP1363.verify(P256.parseSpki(signer.publicSpki), "other".encodeToByteArray(), signature))
    }

    @Test
    fun the_key_is_created_once_and_survives_a_new_signer() {
        assertFalse(hostKeys.contains(hostId))
        val first = hostKeys.signer(hostId).publicSpki
        assertTrue(hostKeys.contains(hostId))
        assertEquals(first, KeychainHostKeys().signer(hostId).publicSpki)
        assertEquals(122, first.length, "unpadded base64url of the 91-byte SPKI")
    }

    @Test
    fun deleting_the_key_mints_a_new_one_next_time() {
        val first = hostKeys.signer(hostId).publicSpki
        hostKeys.delete(hostId)
        assertFalse(hostKeys.contains(hostId))
        assertNotEquals(first, hostKeys.signer(hostId).publicSpki)
    }

    @Test
    fun the_key_reports_where_it_lives() {
        val signer = KeychainDeviceSigner(hostId)
        assertNull(signer.storage)
        signer.publicSpki
        val storage = assertNotNull(signer.storage)
        println("device key storage on this runner: $storage")
    }

    @Test
    fun a_sealed_secret_opens_to_the_plaintext() {
        val cipher = KeychainSecretCipher(cipherTag)
        val plaintext = "tcs_secret-token".encodeToByteArray()
        val sealed = cipher.seal(plaintext)
        assertEquals(2, sealed[0].toInt(), "version byte")
        assertFalse(sealed.decodeToString().contains("tcs_secret"), "no plaintext in the blob")
        assertContentEquals(plaintext, cipher.open(sealed))
        assertContentEquals(plaintext, KeychainSecretCipher(cipherTag).open(sealed), "a new cipher on the same tag opens it")
    }

    @Test
    fun two_seals_of_the_same_plaintext_differ() {
        val cipher = KeychainSecretCipher(cipherTag)
        val plaintext = "same".encodeToByteArray()
        assertFalse(cipher.seal(plaintext).contentEquals(cipher.seal(plaintext)))
    }

    @Test
    fun a_tampered_or_foreign_blob_does_not_open() {
        val cipher = KeychainSecretCipher(cipherTag)
        val sealed = cipher.seal("credential".encodeToByteArray())
        val tampered = sealed.copyOf().also { it[it.size - 1] = (it[it.size - 1].toInt() xor 1).toByte() }
        assertFailsWith<KeychainException> { cipher.open(tampered) }
        assertFailsWith<KeychainException> { cipher.open(byteArrayOf(1) + sealed.copyOfRange(1, sealed.size)) }
        val otherTag = "$cipherTag.other"
        try {
            assertFailsWith<KeychainException> { KeychainSecretCipher(otherTag).open(sealed) }
        } finally {
            KeychainKeys.delete(otherTag)
        }
    }
    @Test
    fun a_signer_whose_key_was_deleted_fails_instead_of_minting_another() {
        val signer = hostKeys.signer(hostId)
        signer.publicSpki
        hostKeys.delete(hostId)
        assertFailsWith<KeychainException> { signer.sign("late".encodeToByteArray()) }
        assertFalse(hostKeys.contains(hostId), "no orphan key")
    }

    @Test
    fun a_keychain_software_key_signs_and_stays_on_this_device() {
        CFRelease(KeychainKeys.create(deviceKeyAlias(hostId), KeyStorage.Keychain))
        val signer = KeychainDeviceSigner(hostId)
        assertEquals(KeyStorage.Keychain, signer.storage)
        val message = "software key".encodeToByteArray()
        assertTrue(EcdsaP1363.verify(P256.parseSpki(signer.publicSpki), message, signer.sign(message)))
        val attributes = assertNotNull(KeychainKeys.attributes(deviceKeyAlias(hostId)))
        assertEquals(constant(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly), attributes[constant(kSecAttrAccessible)])
        assertNotSynchronized(attributes)
    }

    @Test
    fun the_default_key_is_device_only() {
        val signer = KeychainDeviceSigner(hostId)
        signer.publicSpki
        val attributes = assertNotNull(KeychainKeys.attributes(deviceKeyAlias(hostId)))
        assertNotSynchronized(attributes)
        if (signer.storage == KeyStorage.SecureEnclave) {
            assertEquals(constant(kSecAttrTokenIDSecureEnclave), attributes[constant(kSecAttrTokenID)])
        }
    }

    @Test
    fun a_keychain_software_key_seals_and_opens() {
        CFRelease(KeychainKeys.create(cipherTag, KeyStorage.Keychain))
        val cipher = KeychainSecretCipher(cipherTag)
        assertEquals(KeyStorage.Keychain, cipher.storage)
        val plaintext = "software sealed".encodeToByteArray()
        assertContentEquals(plaintext, cipher.open(cipher.seal(plaintext)))
    }

    @Test
    fun delete_all_removes_only_the_tags_under_the_prefix() {
        val prefix = "test.purge.${randomUuid()}."
        val kept = "test.keep.${randomUuid()}"
        try {
            CFRelease(KeychainKeys.findOrCreate("${prefix}a"))
            CFRelease(KeychainKeys.findOrCreate("${prefix}b"))
            CFRelease(KeychainKeys.findOrCreate(kept))
            KeychainKeys.deleteAll(prefix)
            assertFalse(KeychainKeys.contains("${prefix}a"))
            assertFalse(KeychainKeys.contains("${prefix}b"))
            assertTrue(KeychainKeys.contains(kept))
        } finally {
            KeychainKeys.delete("${prefix}a")
            KeychainKeys.delete("${prefix}b")
            KeychainKeys.delete(kept)
        }
    }

    private fun constant(value: platform.CoreFoundation.CFStringRef?): Any? = CFBridgingRelease(CFRetain(value))

    private fun assertNotSynchronized(attributes: Map<*, *>) {
        val sync = when (val value = attributes[constant(kSecAttrSynchronizable)]) {
            null -> false
            is Boolean -> value
            is NSNumber -> value.boolValue
            else -> true
        }
        assertFalse(sync, "the key must not sync through iCloud Keychain")
    }
}
