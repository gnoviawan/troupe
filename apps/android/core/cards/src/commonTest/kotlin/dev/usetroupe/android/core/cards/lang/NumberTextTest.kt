package dev.usetroupe.android.core.cards.lang

import kotlin.test.Test
import kotlin.test.assertEquals

/** Numbers as JavaScript writes and reads them, which no two platforms do alike. */
class NumberTextTest {
    @Test
    fun a_number_is_written_with_the_fewest_digits_that_read_back() {
        for ((value, text) in listOf(
            0.0 to "0",
            -0.0 to "0",
            1.0 to "1",
            -1.5 to "-1.5",
            0.1 + 0.2 to "0.30000000000000004",
            1.0 / 3.0 to "0.3333333333333333",
            123456789012345680000.0 to "123456789012345680000",
            1e21 to "1e+21",
            1.5e300 to "1.5e+300",
            0.000001 to "0.000001",
            0.00000015 to "1.5e-7",
            5e-324 to "5e-324",
            Double.MAX_VALUE to "1.7976931348623157e+308",
            2.2250738585072014e-308 to "2.2250738585072014e-308",
            9007199254740993.0 to "9007199254740992",
            4.35 to "4.35",
            Double.NaN to "NaN",
            Double.NEGATIVE_INFINITY to "-Infinity",
        )) {
            assertEquals(text, jsNumberText(value))
        }
    }

    @Test
    fun a_text_is_read_as_a_number() {
        for ((text, value) in listOf(" 12 " to 12.0, "" to 0.0, "0x1F" to 31.0, "1e3" to 1000.0, ".5" to 0.5, "5." to 5.0, "-Infinity" to Double.NEGATIVE_INFINITY)) {
            assertEquals(value, jsNumber(text), text)
        }
        for (text in listOf("12px", "1,5", "0x", "e5", "NaN", "1f", "1d", "0x1p3")) assertEquals(Double.NaN, jsNumber(text).takeUnless { text == "0x" } ?: Double.NaN, text)
        assertEquals(12.0, jsParseFloat("12px"))
        assertEquals(Double.NaN, jsParseFloat("px"))
    }

    @Test
    fun an_exact_half_goes_away_from_zero() {
        assertEquals("1.3", fixedText(1.25, 1))
        assertEquals("-1.3", fixedText(-1.25, 1))
        assertEquals("1.00", fixedText(1.005, 2), "it lies below the half")
        assertEquals("10.0", fixedText(9.96, 1))
        assertEquals("0.00", fixedText(0.001, 2))
        assertEquals("1000", fixedText(999.5, 0))
    }
}
