package dev.usetroupe.android.core.model.platform

import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.Base64
import java.util.UUID
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals

/** The common replacements that are Kotlin on both platforms answer as the Java calls did that they replace. */
class SameAsJavaTest {
    private val random = Random(12)
    private val letters = listOf("a", "Z", "7", " ", "+", "%", "%4", "%41", "%C3%A9", "%C3", "%FF", "%zz", "/", "=", "&", "-", "_", "*", "~", "é", "語", "🚀")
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

    /** Android's `java.net.URI` takes the `_`; this one is the JDK's. On iOS it is right too, see `IosTest`. */
    @Test
    fun anUnderscoreIsNoHostOnTheJdk() {
        assertEquals(null, parseUri("http://my_box:8188")?.host)
    }
}
