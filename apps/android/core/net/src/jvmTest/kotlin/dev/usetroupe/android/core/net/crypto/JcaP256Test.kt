package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Fixed
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** The JCA side of the [P256Crypto] seam: provider encodings, DER signatures and foreign keys. */
class JcaP256Test {
    @Test
    fun spki_of_a_generated_key_matches_the_provider_x509_encoding() {
        repeat(8) {
            val key = JcaP256.generateKeyPair().public as ECPublicKey
            val der = P256.spkiDer(JcaP256.point(key))
            assertEquals(P256.SPKI_LENGTH, der.size)
            assertArrayEquals(key.encoded, der)
            assertEquals(Base64Url.encode(der), JcaP256.encodeSpki(key))
        }
    }

    @Test
    fun jca_der_signatures_convert_and_verify_many_times() {
        val keyPair = JcaP256.generateKeyPair()
        val publicKey = JcaP256.wrap(keyPair).publicKey
        val message = "troupe".encodeToByteArray()
        repeat(64) {
            val der = Signature.getInstance(JcaP256.ECDSA_ALGORITHM).run {
                initSign(keyPair.private)
                update(message)
                sign()
            }
            val raw = EcdsaP1363.fromDer(der)
            assertEquals(64, raw.size)
            assertArrayEquals(der, EcdsaP1363.toDer(raw))
            assertTrue(EcdsaP1363.verify(publicKey, message, raw))
        }
    }

    @Test
    fun negative_a_client_ephemeral_key_on_another_curve_is_an_e2ee_failure() {
        val p384 = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp384r1")) }.generateKeyPair()
        val error = assertThrows(E2eeException::class.java) {
            E2eeClient.accept(Fixed.hello(), Fixed.HOST_ID, Fixed.HOST_SPKI, JcaP256.wrap(p384))
        }
        assertEquals(E2eeFailure.InvalidKey, error.failure)
    }

    @Test
    fun the_security_exceptions_are_the_java_security_ones() {
        assertTrue(E2eeException(E2eeFailure.InvalidFrame, "x") is java.security.GeneralSecurityException)
        assertThrows(java.security.InvalidKeyException::class.java) { P256.parseSpki("") }
    }
}
