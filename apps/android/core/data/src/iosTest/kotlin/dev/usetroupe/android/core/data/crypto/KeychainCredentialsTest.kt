package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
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
}
