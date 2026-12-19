package dev.usetroupe.android.core.net.crypto

import dev.usetroupe.android.core.net.crypto.CryptoVectors.hex
import org.junit.Assert.assertEquals
import org.junit.Test

/** RFC 5869 appendix A, SHA-256 cases 1 and 3. */
class HkdfTest {
    private val ikm = ByteArray(22) { 0x0b }

    @Test
    fun rfc5869_case_1() {
        val prk = Hkdf.extract(hexBytes("000102030405060708090a0b0c"), ikm)
        assertEquals("077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5", hex(prk))
        assertEquals(
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
            hex(Hkdf.expand(prk, hexBytes("f0f1f2f3f4f5f6f7f8f9"), 42)),
        )
    }

    @Test
    fun rfc5869_case_3_empty_salt_and_info() {
        val prk = Hkdf.extract(ByteArray(0), ikm)
        assertEquals("19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04", hex(prk))
        assertEquals(
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8",
            hex(Hkdf.expand(prk, ByteArray(0), 42)),
        )
    }
}
