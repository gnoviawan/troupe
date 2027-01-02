package dev.usetroupe.android.core.data.composer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse

/** The parser every screen draws from: known pills come out as tokens, and no sentinel is ever left as text. */
class PromptSegmentsTest {
    private val tokens = listOf(
        PromptToken.Skill("bmad-build"),
        PromptToken.Command("review"),
        PromptToken.File("src/a.ts", "/w/src/a.ts"),
        PromptToken.File("src/routes/", "/w/src/routes/"),
        PromptToken.Context("two\nlines \uD83D\uDE80 100%", null),
        PromptToken.Context("val x = 1", "kt"),
        PromptToken.Conversation("Login work", "c-12"),
        PromptToken.Tool("browser"),
        PromptToken.Canvas("Hero", listOf("12", "34")),
        PromptToken.Note("Ship it", "n_1"),
    )

    @Test
    fun `every pill survives being written and read back between text`() {
        val display = tokens.joinToString("") { "a ${it.raw} b" }
        val expected = tokens.flatMapIndexed { i, token ->
            listOf(PromptSegment.Text(if (i == 0) "a " else " ba "), PromptSegment.Token(token))
        } + PromptSegment.Text(" b")
        assertEquals(expected, parsePromptSegments(display))
    }

    @Test
    fun `a broken token leaves its words and drops its sentinels`() {
        val broken = mapOf(
            "\uE004review" to "review",
            "review\uE005 now" to "review now",
            "\uE006src/a.ts\uE007" to "src/a.ts",
            "\uE006src/a.ts\u001F\uE007" to "src/a.ts",
            "\uE000\uE001x" to "x",
            "\uE00Cwarp\uE00D" to "warp",
            "\uE008%E0%A4%A\uE009" to "%E0%A4%A",
            "\uE002\u2007\uE003x" to "x",
        )
        for ((display, text) in broken) assertEquals(listOf<PromptSegment>(PromptSegment.Text(text)), parsePromptSegments(display))
        // An unclosed start does not swallow the pill after it.
        assertEquals(
            listOf(PromptSegment.Text("a "), PromptSegment.Token(PromptToken.Command("review"))),
            parsePromptSegments("\uE000a \uE004review\uE005"),
        )
    }

    @Test
    fun `titles and queue rows and copies are readable whatever the prompt holds`() {
        assertEquals("/review (bmad-build)", promptTitleText(PromptToken.Command("review").raw + " " + PromptToken.Skill("bmad-build").raw))
        assertEquals("Browser now", promptTitleText(PromptToken.Tool("browser").raw + " now"))
        assertEquals("  kept as is ", promptTitleText("  kept as is "))
        assertEquals("[Context 1] and (src/a.ts)", promptPreviewText(tokens[4].raw + " and " + tokens[2].raw))
        val everything = tokens.joinToString(" ") { it.raw } + "\uE000\uE010 cut off \uE006x"
        for (text in listOf(promptTitleText(everything), promptPreviewText(everything), promptCopyText(everything))) {
            assertFalse(text.any(::isPromptSentinel), text)
        }
    }
}
