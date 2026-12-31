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
            "http://bücher.example:80" to (null to -1),
            "https://evil.com%2F.good.com" to (null to -1),
            "https://evil.com%5C.good.com" to (null to -1),
            "https://name@evil.com@good.com" to (null to -1),
            "https://good.com.:8443/x" to ("good.com." to 8443),
            "http://box:2147483647" to ("box" to 2147483647),
            "http://box:2147483648" to (null to -1),
            "http://box:" to ("box" to -1),
            "http://[fe80::1%en0]:80" to ("[fe80::1%en0]" to 80),
            "http://[::ffff:10.0.0.1]" to ("[::ffff:10.0.0.1]" to -1),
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
    fun readsLettersThatAreNotAscii() {
        val link = assertNotNull(parseUri("https://box/é/語?q=ü#🚀"))
        assertEquals("box", link.host)
        assertEquals("/é/語", link.rawPath)
        assertEquals("q=ü", link.rawQuery)
        assertEquals("🚀", link.fragment)
    }

    @Test
    fun anAddressWithoutSlashesHasNoParts() {
        val mail = assertNotNull(parseUri("mailto:a@b?subject=x#y"))
        assertEquals("mailto", mail.scheme)
        assertNull(mail.host)
        assertEquals("", mail.rawPath)
        assertNull(mail.rawQuery)
        assertEquals("y", mail.rawFragment)
    }

    @Test
    fun refusesWhatIsNoAddress() {
        for (text in listOf("https://a b", "https://box/{id}", "https://box/a|b", "https://[::1", "https://box/%zz", "https://box\\x", "https://evil.com\\@good.com", "https://ev\til.com", "https://ev\nil.com", "https://box/a\tb", ":no-scheme", "1st:part", "https:", "https://", "https://[1:2]", "https://[::99999999999.1.1.1]", "https://box/\u00A0", "a#b#c")) {
            assertNull(parseUri(text), text)
        }
    }
}
