package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.Fixed
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectDpopTest {
    @Test
    fun rune_e2ee_tests_rune_e2ee_round_trips_ciphertext_rejects_mitm_and_signs_dpop__dpop_half() {
        val device = SoftwareDeviceSigner.generate()
        val verifier = P256.parseSpki(device.publicSpki)
        for (target in listOf("/v1/grants", "https://connect.usetroupe.dev/v1/grants")) {
            val header = ConnectDpop.header(device, "post", target, 1_700_000_000_000, "nonce-1234")
            val encodedClaims = header.substringBefore('.')
            val signature = header.substringAfter('.')
            assertEquals("compact claims.sig", 2, header.split('.').size)

            val claims = Json.parseToJsonElement(Base64Url.decode(encodedClaims).decodeToString()).jsonObject
            assertEquals(device.publicSpki, claims["publicSpki"]!!.jsonPrimitive.content)
            assertEquals("POST", claims["htm"]!!.jsonPrimitive.content)
            assertEquals("/v1/grants", claims["htu"]!!.jsonPrimitive.content)
            assertEquals(1_700_000_000_000, claims["iat"]!!.jsonPrimitive.long)
            assertEquals("nonce-1234", claims["jti"]!!.jsonPrimitive.content)

            val raw = Base64Url.decode(signature)
            assertEquals(64, raw.size)
            assertTrue(EcdsaP1363.verify(verifier, "troupe-connect-dpop-v1\n$encodedClaims".encodeToByteArray(), raw))
            val tampered = "troupe-connect-dpop-v1\n$encodedClaims-tampered"
            assertFalse(EcdsaP1363.verify(verifier, tampered.encodeToByteArray(), raw))
        }
    }

    @Test
    fun dpop_claims_are_byte_identical_to_the_reference_serialization() {
        val device = SoftwareDeviceSigner(CryptoVectors.keyPair(Fixed.DEVICE_D, Fixed.DEVICE_SPKI))
        val header = ConnectDpop.header(device, "post", "https://connect.usetroupe.dev/v1/grants?x=1", Fixed.DPOP_IAT, Fixed.DPOP_JTI)
        assertEquals(Fixed.DPOP_CLAIMS, header.substringBefore('.'))
        assertEquals(
            """{"jti":"nonce-1234","htm":"POST","htu":"/v1/grants","iat":1700000000000,"publicSpki":"${Fixed.DEVICE_SPKI}"}""",
            Base64Url.decode(Fixed.DPOP_CLAIMS).decodeToString(),
        )
        val verifier = P256.parseSpki(Fixed.DEVICE_SPKI)
        val transcript = ConnectDpop.transcript(Fixed.DPOP_CLAIMS).encodeToByteArray()
        assertTrue("the reference signature verifies", EcdsaP1363.verify(verifier, transcript, Base64Url.decode(Fixed.DPOP_SIGNATURE)))
        assertTrue(EcdsaP1363.verify(verifier, transcript, Base64Url.decode(header.substringAfter('.'))))
    }

    @Test
    fun dpop_defaults_mint_a_fresh_jti_each_time() {
        val device = SoftwareDeviceSigner.generate()
        val first = ConnectDpop.header(device, "POST", "/v1/grants")
        val second = ConnectDpop.header(device, "POST", "/v1/grants")
        assertNotEquals(first.substringBefore('.'), second.substringBefore('.'))
        val jti = Json.parseToJsonElement(Base64Url.decode(first.substringBefore('.')).decodeToString())
            .jsonObject["jti"]!!.jsonPrimitive.content
        assertTrue("the Worker needs a jti of at least 8 characters", jti.length >= 8)
    }

    @Test
    fun dpop_htu_normalization_matches_rune() {
        val cases = mapOf(
            "/v1/grants" to "/v1/grants",
            "https://connect.usetroupe.dev/v1/grants" to "/v1/grants",
            "https://connect.usetroupe.dev/v1/grants?a=1#f" to "/v1/grants",
            "http://localhost:8787/v1/grants#frag" to "/v1/grants",
            "https://connect.usetroupe.dev" to "/",
            "https://connect.usetroupe.dev?x=1" to "/",
            "/v1/grants?x=1" to "/v1/grants",
            "?x=1" to "?x=1",
            "HTTPS://connect.usetroupe.dev/v1/grants" to "HTTPS://connect.usetroupe.dev/v1/grants",
        )
        for ((input, expected) in cases) {
            assertEquals(input, expected, ConnectDpop.normalizeHtu(input))
        }
    }
}
