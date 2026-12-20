package dev.usetroupe.android.core.data.crypto

import dev.usetroupe.android.core.data.testing.OtherSoftwareSecretKeys
import dev.usetroupe.android.core.data.testing.SoftwareSecretKeys
import javax.crypto.AEADBadTagException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** AES-256-GCM at-rest sealing, the primitive behind the session token and the credentials. */
class AesGcmSecretCipherTest {
    private val cipher = AesGcmSecretCipher(SoftwareSecretKeys())

    @Test
    fun roundTripsAByteArray() {
        val secret = "tcs_0123456789abcdef".encodeToByteArray()

        val sealed = cipher.seal(secret)

        assertFalse("ciphertext is not the plaintext", sealed.contentEquals(secret))
        assertArrayEquals(secret, cipher.open(sealed))
    }

    @Test
    fun everySealUsesAFreshIv() {
        val secret = "tcs_secret".encodeToByteArray()

        val first = cipher.seal(secret)
        val second = cipher.seal(secret)

        assertFalse(first.contentEquals(second))
        assertFalse(
            "the IVs differ",
            first.copyOfRange(1, AesGcmSecretCipher.HEADER_LENGTH)
                .contentEquals(second.copyOfRange(1, AesGcmSecretCipher.HEADER_LENGTH)),
        )
    }

    @Test
    fun aDifferentKeyCannotOpenTheBlob() {
        val sealed = cipher.seal("tcs_secret".encodeToByteArray())

        val other = AesGcmSecretCipher(OtherSoftwareSecretKeys())

        assertThrows(AEADBadTagException::class.java) { other.open(sealed) }
    }

    @Test
    fun tamperingIsRejected() {
        val sealed = cipher.seal("tcs_secret".encodeToByteArray())
        sealed[sealed.size - 1] = (sealed[sealed.size - 1] + 1).toByte()

        assertThrows(AEADBadTagException::class.java) { cipher.open(sealed) }
    }

    @Test
    fun theHeaderCarriesTheVersionAndIvLength() {
        val sealed = cipher.seal(ByteArray(0))

        assertEquals(AesGcmSecretCipher.VERSION.toByte(), sealed[0])
        assertEquals(AesGcmSecretCipher.HEADER_LENGTH + 16, sealed.size)
    }

    @Test
    fun anUnknownVersionIsRefusedBeforeDecryption() {
        val sealed = cipher.seal("tcs_secret".encodeToByteArray())
        sealed[0] = 9

        val error = assertThrows(IllegalArgumentException::class.java) { cipher.open(sealed) }

        assertTrue(error.message.orEmpty().contains("version"))
    }

    @Test
    fun aTruncatedBlobIsRefused() {
        assertThrows(IllegalArgumentException::class.java) { cipher.open(ByteArray(4)) }
    }
}
