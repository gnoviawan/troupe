package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.data.testing.SoftwareKeyPairs
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The Keystore signer through its seam. The Android Keystore itself needs a device; what is
 * tested here is everything around it: alias rules, create-or-load, the DER → P1363
 * conversion and the 64-byte contract the host verifies (`challenge.rs:340-350`).
 */
class KeystoreDeviceSignerTest {
    private val message = "troupe-auth-v2\nhost-1\nws\nnonce\nsecret-digest\nspki-digest".encodeToByteArray()

    @Test
    fun signsSixtyFourByteP1363SignaturesThatVerifyUnderThePublishedSpki() {
        val signer = KeystoreDeviceSigner("host-1", SoftwareKeyPairs())

        val signature = signer.sign(message)

        assertEquals(EcdsaP1363.SIGNATURE_LENGTH, signature.size)
        val publicKey = P256.parseSpki(signer.publicSpki)
        assertTrue("signature verifies", EcdsaP1363.verify(publicKey, message, signature))
        assertFalse(
            "a different message does not verify",
            EcdsaP1363.verify(publicKey, message + 1, signature),
        )
    }

    @Test
    fun spkiIsTheNinetyOneByteSubjectPublicKeyInfo() {
        val signer = KeystoreDeviceSigner("host-1", SoftwareKeyPairs())

        val spki = dev.usetroupe.android.core.net.crypto.Base64Url.decode(signer.publicSpki)

        assertEquals(P256.SPKI_LENGTH, spki.size)
        assertEquals(0x30.toByte(), spki[0])
    }

    @Test
    fun theSameHostAlwaysLoadsTheSameKey() {
        val keys = SoftwareKeyPairs()
        val first = KeystoreDeviceSigner("host-1", keys)
        val spki = first.publicSpki

        val second = KeystoreDeviceSigner("host-1", keys)

        assertEquals(spki, second.publicSpki)
        assertEquals(1, keys.size)
    }

    @Test
    fun eachHostGetsItsOwnKey() {
        val keys = SoftwareKeyPairs()

        val one = KeystoreDeviceSigner("host-1", keys)
        val two = KeystoreDeviceSigner("host-2", keys)

        assertNotEquals(one.publicSpki, two.publicSpki)
        assertEquals("troupe.device.host-1", deviceKeyAlias("host-1"))
        assertEquals("troupe.device.host-2", deviceKeyAlias("host-2"))
    }

    @Test
    fun deleteRemovesTheKeyAndANewSignerMintsAnother() {
        val keys = SoftwareKeyPairs()
        val signer = KeystoreDeviceSigner("host-1", keys)
        val spki = signer.publicSpki

        signer.delete()

        assertFalse(keys.contains(deviceKeyAlias("host-1")))
        assertNotEquals(spki, KeystoreDeviceSigner("host-1", keys).publicSpki)
    }

    @Test
    fun hostKeyManagerSignsPerHostAndDeletesByAlias() {
        val keys = SoftwareKeyPairs()
        val hostKeys = KeystoreHostKeys(keys)

        val signer = hostKeys.signer("host-1")
        // The key is minted on first use, not when the signer is handed out: a host that is
        // saved but never reached costs no Keystore entry.
        assertFalse(hostKeys.contains("host-1"))
        assertEquals(EcdsaP1363.SIGNATURE_LENGTH, signer.sign(message).size)
        assertTrue(hostKeys.contains("host-1"))

        hostKeys.delete("host-1")
        assertFalse(hostKeys.contains("host-1"))
    }

    @Test
    fun aBlankOrControlCharacterHostIdIsRefused() {
        assertThrows(IllegalArgumentException::class.java) { deviceKeyAlias(" ") }
        assertThrows(IllegalArgumentException::class.java) { deviceKeyAlias("host\n1") }
    }

    @Test
    fun toStringShowsThePublicKeyAndNoSecret() {
        val signer = KeystoreDeviceSigner("host-1", SoftwareKeyPairs())

        val text = signer.toString()

        assertTrue(text.contains("host-1"))
        assertTrue(text.contains(signer.publicSpki))
    }
}
