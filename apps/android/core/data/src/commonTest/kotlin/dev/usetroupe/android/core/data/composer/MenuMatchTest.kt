package dev.usetroupe.android.core.data.composer

import kotlin.test.Test
import kotlin.test.assertEquals

/** The scores `crates/troupe-fuzzy/src/lib_tests.rs` asserts, so the phone ranks as the desktop does. */
class MenuMatchTest {
    private fun assertScore(value: String, search: String, want: Double) =
        assertEquals(want, commandScore(value, search), 1e-12, "$value for $search")

    @Test
    fun `scores equal the desktop's`() {
        assertScore("poteto-mode", "poteto-mode", 1.0)
        assertScore("poteto-mode", "potetomode", 0.9)
        assertScore("Fuzzy slash command search", "fuzzyslash", 0.8909109000000001)
        assertScore("use-chat.ts", "usechat", 0.891)
        assertScore("chat-use.ts", "usechat", 0.0)
        assertScore("README.md", "xyz", 0.0)
        assertScore("open settings preferences", "set", 0.891)
        assertScore("abc", "acb", 0.1)
    }

    @Test
    fun `a pasted text is no match`() = assertScore("poteto-mode", "poteto".repeat(20_000), 0.0)
}
