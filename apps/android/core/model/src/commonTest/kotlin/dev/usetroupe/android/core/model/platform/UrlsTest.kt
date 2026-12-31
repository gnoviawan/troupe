package dev.usetroupe.android.core.model.platform

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class UrlsTest {
    @Test
    fun writesAPartOfAForm() {
        assertEquals("a+b%7Cc%2Fd%2B%C3%A9%F0%9F%9A%80.-*_%7E", urlEncode("a b|c/d+é🚀.-*_~"))
    }

    @Test
    fun readsAPartOfAForm() {
        assertEquals("a b|c/d+é🚀~", urlDecode("a+b%7Cc%2fd%2B%C3%A9%F0%9F%9A%80~"))
        assertEquals("\uFFFDx", urlDecode("%FFx"))
        assertEquals("", urlDecode(""))
        for (broken in listOf("%", "%4", "a%zz", "%41%")) assertFailsWith<IllegalArgumentException>(broken) { urlDecode(broken) }
    }

    @Test
    fun readsAPairingLink() {
        val link = assertNotNull(parseUri("https://app.usetroupe.dev/pair#pair=a%2Bb&host=h-1&key=SHA256%3Aab+c"))
        assertEquals("https", link.scheme)
        assertEquals("app.usetroupe.dev", link.host)
        assertEquals(-1, link.port)
        assertEquals("/pair", link.rawPath)
        assertNull(link.rawQuery)
        assertEquals("pair=a%2Bb&host=h-1&key=SHA256%3Aab+c", link.rawFragment)
        assertEquals("pair=a+b&host=h-1&key=SHA256:ab+c", link.fragment)

        val own = assertNotNull(parseUri("troupe://pair?pair=x&host=y"))
        assertEquals("pair", own.host)
        assertEquals("pair=x&host=y", own.rawQuery)
        assertNull(own.fragment)
    }

    @Test
    fun readsTheAddressOfAComputer() {
        val hosts = mapOf(
            "http://127.0.0.1:8188/callback?x=1" to ("127.0.0.1" to 8188),
            "http://[::1]:8080" to ("[::1]" to 8080),
            "HTTPS://Studio.local" to ("Studio.local" to -1),
            "https://my-box:443/" to ("my-box" to 443),
            "https://name:secret@box.example.com" to ("box.example.com" to -1),
            "https://a.:80" to ("a." to 80),
            "https://123" to ("123" to -1),
            "/only/a/path" to (null to -1),
            "http://192.168.1:80" to (null to -1),
            "http://300.1.1.1" to (null to -1),
            "http://1.2.3.4." to (null to -1),
            "http://a..b" to (null to -1),
            "http://box-.local" to (null to -1),
            "http://box.1a" to (null to -1),
            "http://%41bc:80" to (null to -1),
        )
        for ((text, expected) in hosts) {
            val uri = assertNotNull(parseUri(text), text)
            assertEquals(expected.first, uri.host, text)
            assertEquals(expected.second, uri.port, text)
        }
    }

    @Test
    fun readsTheUserAsItIsWritten() {
        assertEquals("na%40me:sec%3Aret", parseUri("https://na%40me:sec%3Aret@box.example.com")?.rawUserInfo)
        assertEquals("name", parseUri("https://name@box.example.com")?.rawUserInfo)
        assertNull(parseUri("https://box.example.com")?.rawUserInfo)
        assertNull(parseUri("https://name@a..b")?.rawUserInfo)
    }

    @Test
    fun refusesWhatIsNoAddress() {
        for (text in listOf("https://a b", "https://box/{id}", "https://box/a|b", "https://[::1", "https://box/%zz", "https://box\\x", ":no-scheme", "1st:part")) {
            assertNull(parseUri(text), text)
        }
    }
}
