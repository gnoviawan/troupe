package dev.usetroupe.android.core.design

import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertNull

class DataUrlTest {
    private fun words(url: String) = parseDataUrl(url)?.bytes()?.decodeToString()

    @Test
    fun percentsAreReadAndTheRestStays() {
        assertEquals("<svg a=\"1\">é 50% %zz", words("data:image/svg+xml,%3Csvg a=\"1\"%3E%C3%A9 50% %zz"))
    }

    @Test
    fun base64IsReadAsMailWritesIt() {
        assertEquals("hello world", words("DATA:text/plain;charset=utf-8;BASE64,aGVsbG8g\r\nd29ybGQ="))
        assertEquals("hello world", words("data:;base64,aGVsbG8gd29ybGQ"))
        assertContentEquals(byteArrayOf(-1), parseDataUrl("data:;base64,/w==")?.bytes())
    }

    @Test
    fun onlyADataAddressIsOne() {
        assertNull(parseDataUrl("https://example.com/favicon.ico"))
        assertNull(parseDataUrl("data:image/png"))
        assertEquals("image/png", parseDataUrl(" data:IMAGE/PNG;base64,AA==")?.mime)
    }
}
