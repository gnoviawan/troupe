package dev.usetroupe.android.core.cards.forms

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.onSmallStack
import kotlin.test.Test
import kotlin.test.assertEquals

/** What a field says about its value: its bounds, the pattern an agent gave it, and what an address is. */
class RulesTest {
    private fun fits(pattern: String, value: String): Boolean =
        problemOf(CardValue.Text(value), CardValue.Fields(mapOf("pattern" to CardValue.Text(pattern)))) == null

    @Test
    fun a_bound_is_allowed_itself_and_what_passes_it_is_not() {
        fun problem(rule: String, bound: Double, value: CardValue) = problemOf(value, CardValue.Fields(mapOf(rule to CardValue.Num(bound))))
        assertEquals(listOf(null, "Must be at least 1"), listOf(1.0, 0.5).map { problem("min", 1.0, CardValue.Num(it)) })
        assertEquals(listOf(null, "Must be no more than 30"), listOf(30.0, 30.5).map { problem("max", 30.0, CardValue.Num(it)) })
        assertEquals(listOf(null, "Must be at least 2 characters"), listOf("ab", "a").map { problem("minLength", 2.0, CardValue.Text(it)) })
        assertEquals(listOf(null, "Must be no more than 2 characters"), listOf("ab", "abc").map { problem("maxLength", 2.0, CardValue.Text(it)) })
    }

    @Test
    fun a_pattern_tells_the_values_that_fit() {
        for ((pattern, fit, other) in listOf(
            Triple("^\\d{5}$", "12345", "1234"),
            Triple("^\\d{3,4}$", "1234", "12"),
            Triple("^[A-Z]{2}-?[0-9]+$", "AB-12", "ab-12"),
            Triple("^(cat|dog)s?$", "dogs", "cow"),
            Triple("^(?:\\+?62|0)8\\d+$", "+62812", "0712"),
            Triple("b", "abc", "ac"),
            Triple("^[^\\s@]+@[^\\s@]+$", "a@b", "a b"),
            Triple("^.$", "\uD83D\uDE00", "ab"),
            Triple("^[\\w.-]+$", "a.b-c", "a b"),
            Triple("\\bcat\\b", "a cat", "concat"),
            Triple("^\\S*$", "abc", "a c"),
            Triple("^[\\D]+$", "ab", "a1"),
            Triple("^a{2}$", "aa", "aaa"),
        )) {
            assertEquals(true to false, fits(pattern, fit) to fits(pattern, other), pattern)
        }
    }

    @Test
    fun a_pattern_it_cannot_read_holds_nobody_up() {
        for (pattern in listOf("(?=a)b", "(", "[a", "a{3,1}", "*a", "\\p{L}", "(a)\\1", "(".repeat(5_000), "((a{900}){900}){900}")) {
            onSmallStack { assertEquals(true, fits(pattern, "zzz"), pattern.take(20)) }
        }
    }

    @Test
    fun a_pattern_that_tries_every_way_still_ends() {
        assertEquals(false, fits("^(a+)+$", "a".repeat(5_000) + "b"))
        assertEquals(false, fits("^(a|a)*$", "a".repeat(5_000) + "b"))
    }

    @Test
    fun only_a_whole_web_address_opens() {
        for (address in listOf("https://example.com", "HTTP://example.com:8080/a?b#c", " https://user@example.com/ ", "https://[::1]/", "http://127.0.0.1", "https://bücher.example")) {
            assertEquals(true, isWeb(address), address)
        }
        for (address in listOf("example.com", "javascript:alert(1)", "file:///etc/passwd", "https://", "https://a b.com", "http://1.2.3.4.5", "http://999.1.1.1", "https://a.com:99999", "https://[::1", "intent://x", "")) {
            assertEquals(false, isWeb(address), address)
        }
    }
}
