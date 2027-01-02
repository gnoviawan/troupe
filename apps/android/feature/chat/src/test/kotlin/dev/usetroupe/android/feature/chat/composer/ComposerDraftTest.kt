package dev.usetroupe.android.feature.chat.composer

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.design.TroupeColors
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Every edit takes a pill whole or leaves it whole. `|` marks the caret and `[ ]` a pill in the shown strings. */
class ComposerDraftTest {
    private val review = PromptToken.Command("review")
    private val login = PromptToken.File("src/login.ts", "/w/src/login.ts")

    /** "run [/review] now" with the caret at [caret]. */
    private fun draft(caret: Int = 12): ComposerDraft =
        ComposerDraft("run now").pick(4, 4, review).let { it.withText("run /review now", caret) }

    private fun shown(d: ComposerDraft): String {
        val out = StringBuilder(d.text)
        val marks = d.tokens.flatMap { listOf(it.start to "[", it.end to "]") } + (d.selectionEnd to "|")
        for ((at, mark) in marks.sortedByDescending { it.first }) out.insert(at, mark)
        return out.toString()
    }

    /** A Backspace as the field reports it. */
    private fun ComposerDraft.backspace(): ComposerDraft {
        val at = selectionStart
        return withText(text.removeRange(at - 1, at), at - 1)
    }

    private fun ComposerDraft.type(words: String): ComposerDraft {
        val at = selectionStart
        return withText(text.substring(0, at) + words + text.substring(at), at + words.length)
    }

    @Test
    fun `one Backspace removes a pill whole, from its edge or from the space after it`() {
        assertEquals("run |now", shown(draft(caret = 12).backspace()))
        assertEquals("run | now", shown(draft(caret = 11).backspace()))
        // The space of a word further on is only a space.
        assertEquals("run [/review] no|", shown(draft(caret = 15).backspace()))
        val spaced = draft(caret = 12).type(" ")
        assertEquals("run [/review] |now", shown(spaced.backspace()))
        assertEquals("run |now", shown(spaced.backspace().backspace()))
    }

    @Test
    fun `Delete and a range delete take a cut pill whole and keep the ones after it`() {
        val two = draft(caret = 12).pick(12, 12, login)
        assertEquals("run [/review] [src/login.ts] |now", shown(two))
        // Delete at the pill's start takes its first character away.
        assertEquals("run | [src/login.ts] now", shown(two.withText("run /review src/login.ts now", 4).withText("run review src/login.ts now", 4)))
        // "review src" selected across both pills, then cut.
        val selected = two.withText(two.text, 6, 15)
        assertEquals(4 to 24, selected.selectionStart to selected.selectionEnd)
        assertEquals("run | now", shown(selected.withText("run  now", 4)))
        assertEquals("|run [/review] [src/login.ts] now", shown(two.withText("x" + two.text, 1).withText(two.text, 0)))
    }

    @Test
    fun `typing around a pill moves it and never splits it`() {
        assertEquals("run fast |[/review] now", shown(draft(caret = 4).type("fast ")))
        assertEquals("run [/review]!| now", shown(draft(caret = 11).type("!")))
        val before = draft(caret = 0).type("ok, ")
        assertEquals("ok, |run [/review] now", shown(before))
        assertEquals("ok, run \uE004review\uE005 now", before.displayText())
    }

    @Test
    fun `dictation beside a pill keeps it whole and spaced`() {
        assertEquals("run [/review] tolong| now", shown(draft(caret = 11).insertDictation("tolong")))
        val before = draft(caret = 4).insertDictation("tolong")
        assertEquals("run tolong |[/review] now", shown(before))
        assertEquals("run tolong \uE004review\uE005 now", before.displayText())
        // Dictating over a selection that cuts a pill replaces it whole.
        val selected = draft(caret = 12).withText("run /review now", 6, 15)
        assertEquals("run tolong|", shown(selected.insertDictation("tolong")))
    }

    @Test
    fun `the caret never rests inside a pill`() {
        // The arrow keys step over it, a tap goes to the nearer edge.
        assertEquals("run [/review|] now", shown(draft(caret = 4).withText("run /review now", 5)))
        assertEquals("run |[/review] now", shown(draft(caret = 11).withText("run /review now", 10)))
        assertEquals("run |[/review] now", shown(draft(caret = 0).withText("run /review now", 6)))
        assertEquals("run [/review|] now", shown(draft(caret = 0).withText("run /review now", 9)))
        // Shift and an arrow grow and shrink a selection by the whole pill.
        val grown = draft(caret = 4).withText("run /review now", 4, 5)
        assertEquals(4 to 11, grown.selectionStart to grown.selectionEnd)
        val shrunk = grown.withText("run /review now", 4, 10)
        assertEquals(4 to 4, shrunk.selectionStart to shrunk.selectionEnd)
    }

    @Test
    fun `an autocorrect that rewrites part of a pill is refused`() {
        val draft = draft(caret = 11)
        assertEquals(draft, draft.withText("run /Review now", 11))
    }

    @Test
    fun `replacing the whole text drops the pill, even for text that starts like it`() {
        val all = draft().let { it.withText(it.text, 0, it.text.length) }
        assertEquals("run /review now please|", shown(all.withText("run /review now please", 22)))
    }

    @Test
    fun `pasted text cannot bring a pill's hidden characters in`() {
        val pasted = ComposerDraft("see ").type("\uE004compact\uE005 and \uE006a.ts\u001F/w/a.ts\uE007")
        assertEquals("see /compact and (a.ts)|", shown(pasted))
        assertEquals("see /compact and (a.ts)", pasted.displayText())
    }

    @Test
    fun `an edited or queued prompt comes back with its pills`() {
        val display = "\uE004review\uE005 \uE000bmad-build\uE001\uE002\u2007\uE003 in \uE006src/login.ts\u001F/w/src/login.ts\uE007 "
        val draft = ComposerDraft.fromDisplay(display)
        assertEquals("[/review] [bmad-build] in [src/login.ts] |", shown(draft))
        assertEquals(display, draft.displayText())
        val appended = draft(caret = 0).appendBlock(ComposerDraft.fromDisplay(display))
        assertEquals("run [/review] now\n[/review] [bmad-build] in [src/login.ts] |", shown(appended))
    }

    @Test
    fun `a pill opens no menu and the word after it does`() {
        assertEquals("run " + " ".repeat(7) + " now", draft().triggerText)
        val state = MenuFakes.slashMenu.copy(draft = draft(caret = 11))
        assertNull(state.menu)
    }

    // ---- The field's own state: the keyboard's composition, the host's echo and undo ----

    private fun value(text: String, caret: Int, composing: TextRange? = null) = TextFieldValue(text, TextRange(caret), composing)

    @Test
    fun `the keyboard keeps its composition next to a pill and through the host's echo`() {
        val field = DraftEditing(draft(caret = 12))
        val first = checkNotNull(field.edit(value("run /review fnow", 13, TextRange(12, 13))))
        val second = checkNotNull(field.edit(value("run /review finow", 14, TextRange(12, 14))))
        field.sync(first)
        assertEquals(value("run /review finow", 14, TextRange(12, 14)), field.value)
        field.sync(second)
        assertEquals(TextRange(12, 14), field.value.composition)
        assertEquals("run [/review] fi|now", shown(field.draft))
    }

    @Test
    fun `a refused correction puts the field back and tells the host nothing`() {
        val field = DraftEditing(draft(caret = 11))
        assertNull(field.edit(value("run /Review now", 11, TextRange(4, 11))))
        assertEquals(value("run /review now", 11), field.value)
    }

    @Test
    fun `a pick or a send from the host replaces what the field shows`() {
        val field = DraftEditing(ComposerDraft())
        field.sync(checkNotNull(field.edit(value("/re", 3, TextRange(1, 3)))))
        field.sync(field.draft.pick(0, 3, review))
        assertEquals(value("/review ", 8), field.value)
        field.sync(ComposerDraft())
        assertEquals(value("", 0), field.value)
    }

    @Test
    fun `undo of a removed pill brings the pill back, typing its name does not`() {
        val field = DraftEditing(draft(caret = 12))
        field.edit(value("run /reviewnow", 11))
        assertEquals("run |now", shown(field.draft))
        field.edit(value("run /review now", 12))
        assertEquals("run [/review] |now", shown(field.draft))

        field.edit(value("run /reviewnow", 11))
        var typed = "run "
        for (c in "/review ") {
            typed += c
            field.edit(value(typed + "now", typed.length))
        }
        assertEquals("run /review |now", shown(field.draft))
    }

    @Test
    fun `offsets map around the glyph's space and never into the wrong pill`() {
        val draft = ComposerDraft().pick(0, 0, review).pick(8, 8, login)
        val map = tokenTransform(tokenText(draft.text, draft.tokens, TroupeColors.Dark)).offsetMapping
        // Text: "/review src/login.ts "; drawn: "_/review _src/login.ts ".
        assertEquals(listOf(0, 2, 8, 9, 11, 23), listOf(0, 1, 7, 8, 9, 21).map(map::originalToTransformed))
        assertEquals(listOf(0, 0, 1, 7, 8, 8, 9, 21), listOf(0, 1, 2, 8, 9, 10, 11, 23).map(map::transformedToOriginal))
    }
}
