package dev.usetroupe.android.core.model.platform

import java.math.BigDecimal
import java.math.RoundingMode
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.Base64
import java.util.UUID
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The common replacements that are Kotlin on both platforms answer as the Java calls did that they replace. */
class SameAsJavaTest {
    private val random = Random(12)
    private val letters = listOf("a", "Z", "7", " ", "+", "%", "%4", "%41", "%C3%A9", "%C3", "%FF", "%zz", "/", "=", "&", "-", "_", "*", "~", "é", "語", "🚀")
    // No `_`: a name with one is right on Android and wrong on this JDK.
    private val addressParts = listOf("a", "Z", "7", "box", "1", "80", ":", ":", "/", "/", "?", "#", "@", "@", ".", ".", "-", "[", "]", "[::1]", "%41", "%", "%4", "+", ";", "&=", "|", " ", "\t", "\n", "\\", "é", "🚀", "\u00A0", "\u0085", "\u2028", "1.2.3.4", "2147483648")
    private val ipv6Parts = listOf("1", "ab", "FFFF", "12345", "g", ":", ":", ":", ":", "::", "1:2:3", "1:2:3:4:5:6:7", "1.2.3.4", "300.1.1.1", ".", "%en0", "%")
    private val ipv4Parts = listOf("1", "0", "25", "256", "001", "10.0", "1.2.3.4", ".", ".", ".", ".", "a", "-")
    private val base64 = "ABCxyz019+/=-_ \n".toList()

    private fun <T> written(from: List<T>): String = List(random.nextInt(12)) { from.random(random) }.joinToString("")

    @Test
    fun urls() = repeat(20_000) {
        val text = written(letters)
        assertEquals(URLEncoder.encode(text, "UTF-8"), urlEncode(text), text)
        // Java takes a sign for a hex digit, so it reads `%+a` as a line break. That is no code, and the app never writes it.
        if ("%+" !in text && "%-" !in text) assertEquals(runCatching { URLDecoder.decode(text, "UTF-8") }.getOrNull(), runCatching { urlDecode(text) }.getOrNull(), text)
    }

    @Test
    fun hashesAndUuids() = repeat(200) {
        val bytes = random.nextBytes(random.nextInt(100))
        assertEquals(MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }, sha256Hex(bytes))
        assertEquals(UUID.nameUUIDFromBytes(bytes).toString(), nameUuid(bytes))
    }

    @Test
    fun base64() = repeat(20_000) {
        val bytes = random.nextBytes(random.nextInt(100))
        assertContentEquals(bytes, decodeLooseBase64(Base64.getMimeEncoder().encodeToString(bytes)))
        val text = written(base64)
        // Java refuses padding that is too short or stands alone; the app never tells such a picture from a broken one.
        val java = runCatching { Base64.getMimeDecoder().decode(text) }.getOrNull()
        if (java != null) assertContentEquals(java, decodeLooseBase64(text), text)
    }

    @Test
    fun addresses() = repeat(200_000) {
        val text = listOf("", "https:", "https://", "//", "x").random(random) + written(addressParts)
        assertEquals(parseUri(text).parts(), readUri(text).parts(), text)
    }

    /** The address of a computer on its own, for what the parts above seldom make. */
    @Test
    fun computers() {
        val valid = List(200_000) {
            val host = if (random.nextBoolean()) "[" + written(ipv6Parts) + "]" else written(ipv4Parts)
            val text = "https://" + listOf("", "", "a@", "a:%41@", "@", "[@").random(random) + host + listOf("", "", ":", ":80", ":2147483647", ":2147483648", ":+1").random(random)
            assertEquals(parseUri(text).parts(), readUri(text).parts(), text)
            parseUri(text)?.host
        }.filterNotNull()
        // Else the parts are too wild to prove a thing.
        for (kind in listOf("\\[.*]", "[0-9]+(\\.[0-9]+){3}", "[^\\[]*[a-z][^\\[]*")) assertTrue(valid.count(Regex(kind)::matches) > 500, kind)
    }

    private fun UriParts?.parts() = this?.run { listOf(scheme, rawUserInfo, host, port, rawPath, rawQuery, rawFragment) }

    @Test
    fun numbers() = repeat(100_000) {
        val places = random.nextInt(4)
        val value = random.nextInt(-2_000_000, 2_000_000) / listOf(1.0, 8.0, 100.0, 1000.0).random(random)
        assertEquals(String.format(java.util.Locale.ROOT, "%.${places}f", value), roundDigits(value.toString(), places), "$value")

        val any = Double.fromBits(random.nextLong() and Long.MAX_VALUE)
        if (any.isFinite()) {
            val java = BigDecimal(any.toString()).setScale(places, RoundingMode.HALF_UP).toPlainString()
            assertEquals(java, roundDigits(any.toString(), places), "$any")
        }
    }

    /** Android's `java.net.URI` takes the `_`; this one is the JDK's. On iOS it is right too, see `IosTest`. */
    @Test
    fun anUnderscoreIsNoHostOnTheJdk() {
        assertEquals(null, parseUri("http://my_box:8188")?.host)
    }
}
