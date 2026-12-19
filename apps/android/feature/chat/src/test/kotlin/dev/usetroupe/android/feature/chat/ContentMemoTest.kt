package dev.usetroupe.android.feature.chat

import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownOptions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.parseMarkdown
import dev.usetroupe.android.feature.chat.transcript.markdown.settledMarkdown
import dev.usetroupe.android.feature.chat.work.LineStat
import dev.usetroupe.android.feature.chat.work.diffLineCounts
import dev.usetroupe.android.feature.chat.work.diffLines
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Test

/** Derived content (parsed replies, diffs) is computed once per content, not once per composition or update. */
class ContentMemoTest {
    @Test
    fun theLeastRecentlyUsedEntryGoesFirst() {
        val memo = ContentMemo<String, Int>(2)
        var computed = 0
        fun get(key: String) = memo.getOrPut(key) { computed++; key.length }

        get("a")
        get("bb")
        get("a") // "a" is now the most recent
        get("ccc") // evicts "bb"
        assertEquals(3, computed)
        get("a")
        assertEquals(3, computed)
        get("bb")
        assertEquals(4, computed)
        assertEquals(2, memo.size)
    }

    @Test
    fun aSettledReplyIsParsedOncePerContentAndOptions() {
        val source = "# Title ${System.nanoTime()}\n\nSome **bold** text and `code` at /tmp/file.kt:12.\n\n- one\n- two\n"
        var parses = 0
        fun settled(text: String, links: Boolean): List<MdBlock> = settledMarkdown(text, links) {
            parses++
            parseMarkdown(text, options = MarkdownOptions(filePathLinks = links))
        }

        val first = settled(source, links = true)
        // The same text in a new String instance, as a fresh mapping or a re-keyed row hands it over.
        val second = settled(String(source.toCharArray()), links = true)
        assertSame(first, second)
        assertEquals(1, parses)
        assertEquals(parseMarkdown(source), second)

        settled(source, links = false)
        assertEquals(2, parses)
    }

    @Test
    fun anEditDiffIsComputedOncePerContent() {
        val old = (1..400).joinToString("\n") { "line $it ${System.nanoTime()}" }
        val new = old.replace("line 200 ", "line two hundred ")

        val lines = diffLines(old, new)
        assertSame(lines, diffLines(String(old.toCharArray()), String(new.toCharArray())))
        assertEquals(LineStat(1, 1), diffLineCounts(old, new))
        assertSame(diffLineCounts(old, new), diffLineCounts(String(old.toCharArray()), new))

        assertNotSame(lines, diffLines(old, new + "\nmore"))
    }
}
