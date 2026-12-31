package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.projects.shell.ScopeLink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class OneLineTest {
    @Test
    fun gapsAndControlCharactersBecomeOneSpace() {
        assertEquals("a b c d", oneLine("  a\t\tb\r\nc\u0000 \u2028d\u00A0 "))
        assertEquals("", oneLine("\u001B \n"))
    }

    @Test
    fun directionMarksAndPromptSymbolsAreDropped() {
        assertEquals("exe.txt", oneLine("\u202Eexe\u2066.txt\u2069\u200F\uFEFF"))
        assertEquals("main ok", oneLine("\uE0A0 main\uE0B0 ok"))
    }

    @Test
    fun wordsOfOtherScriptsAndEmojiStay() {
        val family = "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67"
        assertEquals("مرحبا $family é", oneLine("مرحبا $family é"))
    }

    @Test
    fun aLineWithoutAnEndIsCut() {
        assertEquals(200, oneLine("x".repeat(100_000)).length)
    }

    @Test
    fun onlyAComputerThatIsNotThereIsAway() {
        assertEquals(
            listOf(ScopeLink.Offline, ScopeLink.NeedsYou, ScopeLink.NotAllowed),
            ScopeLink.entries.filter(AwayWords::isAway),
        )
        assertEquals("This is what the phone read before Studio went offline.", AwayWords.over(ScopeLink.Offline, "Studio"))
        assertEquals("This is what the phone read when it was last connected to Studio.", AwayWords.over(ScopeLink.NeedsYou, "Studio"))
        assertNull(AwayWords.over(ScopeLink.Reconnecting, "Studio"))
    }
}
