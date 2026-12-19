package dev.usetroupe.android.feature.chat.transcript.markdown

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Test

class IncrementalParseTest {
    private val screenshotReply = """
        Here is the fix for **token refresh**:

        ```ts
        export async function refresh(store: SessionStore): Promise<Tokens> {
          const token = await store.get("refreshToken")
          if (!token) throw new AuthError("signed out")
          return next
        }
        ```

        > The failing test `survives a reconnect` should pass after this change.

        | File | Change |
        | --- | --- |
        | `src/auth.ts` | read + rotate token |
        | `src/session.ts` | persist token |

        1. First step with [a link](https://example.com/a)
        2. Second step
           - nested *item*
           - [x] done task

        ![one](https://x.dev/1.png)

        ![two](https://x.dev/2.png)

        ---

        Done. See https://example.com/docs and src/auth.ts:12.
    """.trimIndent()

    private val listsAndQuotes = """
        # Plan

        - first
        - second
          continued lazily
        -

        * star list
        * with `code` and ~~strike~~

        > quote line one
        lazy line
        >
        > - quoted item

        Final paragraph with __strong__ and _em_.
        Second line.
    """.trimIndent()

    private val headingsAndBreaks = "intro\n#\n#x\npara\n---|\n| a |\n---|\n\n### Done ###\n\n1) one\n2) two\n\ntext  \nbreak"

    private val documents = listOf(screenshotReply, listsAndQuotes, headingsAndBreaks)

    private fun isImageOnly(block: MdBlock): Boolean =
        block is MdParagraph && block.inlines.isNotEmpty() && block.inlines.all { it is MdImage || (it is MdText && it.text.isBlank()) }

    /** Blocks the parser must have reused: everything before the last two, minus trailing lists and image runs. */
    private fun settledCount(previous: List<MdBlock>): Int {
        var keep = previous.size - 2
        if (keep < 0) return 0
        while (keep > 0) {
            val b = previous[keep - 1]
            if (b is MdList || b is MdGallery || isImageOnly(b)) keep-- else break
        }
        return keep
    }

    @Test
    fun everyPrefixMatchesAFullParse() {
        for (doc in documents) {
            for (step in 1..7) {
                val parser = MarkdownStreamParser()
                var previous: List<MdBlock> = emptyList()
                var end = 0
                while (end < doc.length) {
                    end = minOf(doc.length, end + step)
                    val prefix = doc.substring(0, end)
                    val incremental = parser.update(prefix, streaming = true)
                    assertEquals("step $step, prefix length $end", parseMarkdown(prefix, streaming = true), incremental)
                    val settled = settledCount(previous)
                    for (i in 0 until minOf(settled, incremental.size)) {
                        assertSame("step $step, prefix length $end, block $i", previous[i], incremental[i])
                    }
                    previous = incremental
                }
                val settledReply = parser.update(doc, streaming = false)
                assertEquals(parseMarkdown(doc, streaming = false), settledReply)
            }
        }
    }

    @Test
    fun unchangedInputReturnsTheSameList() {
        val parser = MarkdownStreamParser()
        val first = parser.update("a\n\nb", streaming = true)
        assertSame(first, parser.update("a\n\nb", streaming = true))
    }

    @Test
    fun settledBlocksAreReused() {
        val parser = MarkdownStreamParser()
        val first = parser.update("one\n\ntwo\n\nthree", streaming = true)
        val second = parser.update("one\n\ntwo\n\nthree and more", streaming = true)
        assertSame(first[0], second[0])
        assertEquals(MdParagraph(listOf(MdText("three and more"))), second[2])
    }

    @Test
    fun nonAppendEditParsesFromScratch() {
        val parser = MarkdownStreamParser()
        val first = parser.update("one\n\ntwo\n\nthree", streaming = true)
        val edited = parser.update("uno\n\ntwo\n\nthree", streaming = true)
        assertNotSame(first[0], edited[0])
        assertEquals(parseMarkdown("uno\n\ntwo\n\nthree", streaming = true), edited)
    }

    @Test
    fun aListAbsorbsAnItemAfterABlankLine() {
        val parser = MarkdownStreamParser()
        parser.update("- a\n\n-", streaming = true)
        val blocks = parser.update("- a\n\n- b", streaming = true)
        assertEquals(1, blocks.size)
        assertEquals(2, (blocks[0] as MdList).items.size)
    }

    @Test
    fun galleryGrowsAcrossUpdates() {
        val parser = MarkdownStreamParser()
        parser.update("intro\n\n![a](https://x.dev/a.png)\n\n!", streaming = true)
        val blocks = parser.update("intro\n\n![a](https://x.dev/a.png)\n\n![b](https://x.dev/b.png)", streaming = true)
        assertEquals(2, blocks.size)
        assertEquals(2, (blocks[1] as MdGallery).images.size)
    }
}
