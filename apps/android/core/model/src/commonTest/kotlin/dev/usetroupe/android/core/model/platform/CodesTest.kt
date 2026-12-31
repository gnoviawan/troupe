package dev.usetroupe.android.core.model.platform

import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class CodesTest {
    @Test
    fun aRandomUuidIsLowercaseAndNew() {
        val one = randomUuid()
        assertTrue(Regex("[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}").matches(one), one)
        assertNotEquals(one, randomUuid())
    }

    @Test
    fun theSameNameHasTheSameUuid() {
        assertEquals("5d41402a-bc4b-3a76-b971-9d911017c592", nameUuid("hello".encodeToByteArray()))
    }

    @Test
    fun hashesInLowercaseHex() {
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", sha256Hex("abc".encodeToByteArray()))
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", sha256Hex(ByteArray(0)))
    }

    @Test
    fun readsBase64AsMailCarriesIt() {
        for (text in listOf("aGVsbG8=", "aGVs\r\nbG8=", " aGVsbG8 ", "aGVs-_bG8=")) {
            assertContentEquals("hello".encodeToByteArray(), decodeLooseBase64(text), text)
        }
        assertContentEquals(ByteArray(0), decodeLooseBase64(""))
        assertNull(decodeLooseBase64("aGVsb"))
        assertNull(decodeLooseBase64("aG==VsbG8="))
    }

    @Test
    fun writesAFixedNumberOfPlaces() {
        val written = mapOf(0.0 to "0.0", 0.25 to "0.3", 0.35 to "0.4", 1.0 to "1.0", 9.96 to "10.0", 1023.94921875 to "1023.9", 1.0E10 to "10000000000.0", -0.04 to "-0.0", -0.25 to "-0.3", -0.0 to "-0.0", -12.5 to "-12.5")
        for ((value, words) in written) assertEquals(words, fixed(value, 1))
        assertEquals("1.01", fixed(1.005, 2))
        assertEquals("3", fixed(2.5, 0))
        assertEquals("10.00", fixed(9.999, 2))
        assertEquals("1" + "0".repeat(200) + ".0", fixed(1e200, 1))
        assertEquals("-1235000000000000000000.00", fixed(-1.235e21, 2))
        assertEquals("0.000", fixed(4.9e-324, 3))
    }

    @Test
    fun theClocksGoOn() {
        val awake = uptimeMillis()
        val all = elapsedRealtime()
        assertTrue(awake > 0 && uptimeMillis() >= awake)
        assertTrue(all > 0 && elapsedRealtime() >= all)
    }

    @Test
    fun theFirstCharacterStaysWhole() {
        assertEquals("", firstCharacter(""))
        assertEquals("t", firstCharacter("troupe"))
        assertEquals("🚀", firstCharacter("🚀 launch"))
        assertEquals("e\u0301", firstCharacter("e\u0301clair"))
        assertEquals("👍", firstCharacter("👍"))
    }

    @Test
    fun namesAreOrderedWithoutCaseAndAccents() {
        assertEquals(listOf("amp", "Émile", "eve", "Zed"), listOf("Zed", "eve", "Émile", "amp").sortedWith(nameOrder()))
        assertEquals(0, nameOrder().compare("CLAUDE", "claudé"))
    }
}
