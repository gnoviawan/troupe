package dev.usetroupe.android.feature.chat.transcript.markdown

import org.junit.Assert.assertEquals
import org.junit.Test

class MarkdownParserTest {
    private fun para(vararg inlines: MdInline) = MdParagraph(inlines.toList())
    private fun text(t: String) = MdText(t)

    @Test
    fun strongAndEmphasis() {
        assertEquals(
            listOf(para(text("Hello "), MdStrong(listOf(text("world"))), text(" and "), MdEmphasis(listOf(text("you"))))),
            parseMarkdown("Hello **world** and *you*"),
        )
    }

    @Test
    fun strikeEscapesAndIntrawordUnderscore() {
        assertEquals(listOf(para(MdStrike(listOf(text("gone"))), text(" now"))), parseMarkdown("~~gone~~ now"))
        assertEquals(listOf(para(text("*not em*"))), parseMarkdown("\\*not em\\*"))
        assertEquals(listOf(para(text("snake_case_name"))), parseMarkdown("snake_case_name"))
    }

    @Test
    fun softAndHardBreaks() {
        assertEquals(listOf(para(text("a b"))), parseMarkdown("a\nb"))
        assertEquals(listOf(para(text("a"), MdHardBreak, text("b"))), parseMarkdown("a  \nb"))
    }

    @Test
    fun headingsWithSlugs() {
        assertEquals(listOf(MdHeading(1, listOf(text("Title here")), "title-here")), parseMarkdown("# Title here"))
        assertEquals(
            listOf(MdHeading(3, listOf(text("A "), MdEmphasis(listOf(text("b")))), "a-b")),
            parseMarkdown("### A *b* ###"),
        )
        assertEquals(listOf(para(text("#nope"))), parseMarkdown("#nope"))
    }

    @Test
    fun fencedCode() {
        assertEquals(listOf(MdCodeBlock("ts", "const a = 1", closed = true)), parseMarkdown("```TS\nconst a = 1\n```"))
        assertEquals(listOf(MdCodeBlock(null, "foo\n  bar", closed = true)), parseMarkdown("~~~\nfoo\n  bar\n~~~"))
        assertEquals(listOf(MdCodeBlock("kotlin", "val x = 1", closed = false)), parseMarkdown("```kotlin\nval x = 1\n"))
    }

    @Test
    fun thematicBreakBetweenParagraphs() {
        assertEquals(listOf(para(text("a")), MdThematicBreak, para(text("b"))), parseMarkdown("a\n\n---\n\nb"))
        assertEquals(listOf(para(text("a")), MdThematicBreak), parseMarkdown("a\n***"))
    }

    @Test
    fun blockquoteWithLazyContinuation() {
        assertEquals(
            listOf(MdBlockquote(listOf(para(text("quote "), MdEmphasis(listOf(text("x"))), text(" lazy"))))),
            parseMarkdown("> quote *x*\nlazy"),
        )
        assertEquals(
            listOf(MdBlockquote(listOf(para(text("one")), para(text("two"))))),
            parseMarkdown("> one\n>\n> two"),
        )
    }

    @Test
    fun nestedBulletList() {
        val expected = MdList(
            ordered = false,
            start = 1,
            items = listOf(
                MdListItem(
                    null,
                    listOf(
                        para(text("a")),
                        MdList(false, 1, listOf(MdListItem(null, listOf(para(text("b")))))),
                    ),
                ),
                MdListItem(null, listOf(para(text("c")))),
            ),
        )
        assertEquals(listOf(expected), parseMarkdown("- a\n  - b\n- c"))
    }

    @Test
    fun orderedListKeepsStart() {
        assertEquals(
            listOf(
                MdList(
                    ordered = true,
                    start = 3,
                    items = listOf(MdListItem(null, listOf(para(text("x")))), MdListItem(null, listOf(para(text("y"))))),
                ),
            ),
            parseMarkdown("3. x\n4. y"),
        )
    }

    @Test
    fun looseListStaysOneList() {
        val blocks = parseMarkdown("- a\n\n- b\n\nafter")
        assertEquals(2, blocks.size)
        assertEquals(2, (blocks[0] as MdList).items.size)
        assertEquals(para(text("after")), blocks[1])
    }

    @Test
    fun taskItems() {
        assertEquals(
            listOf(
                MdList(
                    false,
                    1,
                    listOf(MdListItem(false, listOf(para(text("todo")))), MdListItem(true, listOf(para(text("done"))))),
                ),
            ),
            parseMarkdown("- [ ] todo\n- [x] done"),
        )
    }

    @Test
    fun tableWithAlignmentAndInlineCode() {
        val expected = MdTable(
            alignments = listOf(MdAlign.Start, MdAlign.End, MdAlign.Center),
            header = listOf(listOf(text("File")), listOf(text("Change")), listOf(text("N"))),
            rows = listOf(
                listOf(listOf(MdCode("a.ts")), listOf(text("read | write")), listOf(text("1"))),
                listOf(listOf(text("b")), emptyList<MdInline>(), emptyList<MdInline>()),
            ),
            headerText = listOf("File", "Change", "N"),
            rowText = listOf(listOf("`a.ts`", "read | write", "1"), listOf("b", "", "")),
        )
        assertEquals(
            listOf(expected),
            parseMarkdown("| File | Change | N |\n|:---|---:|:-:|\n| `a.ts` | read \\| write | 1 |\n| b |"),
        )
    }

    @Test
    fun tableInterruptsParagraph() {
        val blocks = parseMarkdown("Intro line\n| a | b |\n| --- | --- |\n| 1 | 2 |")
        assertEquals(2, blocks.size)
        assertEquals(para(text("Intro line")), blocks[0])
        assertEquals(listOf("a", "b"), (blocks[1] as MdTable).headerText)
    }

    @Test
    fun galleryVersusSingleImage() {
        assertEquals(
            listOf(para(MdImage("a", "https://x.dev/a.png"))),
            parseMarkdown("![a](https://x.dev/a.png)"),
        )
        assertEquals(
            listOf(MdGallery(listOf(MdImage("a", "https://x.dev/a.png"), MdImage("b", "https://x.dev/b.png")))),
            parseMarkdown("![a](https://x.dev/a.png)\n\n![b](https://x.dev/b.png)"),
        )
        // A video breaks the run.
        assertEquals(
            3,
            parseMarkdown("![a](https://x.dev/a.png)\n\n![v](https://x.dev/v.mp4)\n\n![b](https://x.dev/b.png)").size,
        )
    }

    @Test
    fun linksAndAutolinks() {
        assertEquals(
            listOf(para(MdLink("https://a.com", listOf(text("Docs"))))),
            parseMarkdown("[Docs](https://a.com \"title\")"),
        )
        assertEquals(listOf(para(MdUrlChip("https://a.com/x"))), parseMarkdown("<https://a.com/x>"))
        assertEquals(listOf(para(text("[not a link]"))), parseMarkdown("[not a link]"))
    }

    @Test
    fun bareUrlTrimsTrailingPunctuation() {
        assertEquals(
            listOf(para(text("See "), MdUrlChip("https://example.com/docs"), text("."))),
            parseMarkdown("See https://example.com/docs."),
        )
        assertEquals(
            listOf(para(text("(see "), MdUrlChip("https://en.wikipedia.org/wiki/A_(b)"), text(")"))),
            parseMarkdown("(see https://en.wikipedia.org/wiki/A_(b))"),
        )
        assertEquals(listOf(para(text("http://localhost:3000 is local"))), parseMarkdown("http://localhost:3000 is local"))
    }

    @Test
    fun bareFilePathsBecomeLinks() {
        assertEquals(
            listOf(para(text("Edit "), MdFilePath("src/auth.ts", 42, "src/auth.ts:42"), text(" now"))),
            parseMarkdown("Edit src/auth.ts:42 now"),
        )
        assertEquals(
            listOf(para(text("see "), MdFilePath("src/x.ts", 10, "src/x.ts#L10"), text(" for"))),
            parseMarkdown("see src/x.ts#L10 for"),
        )
        assertEquals(listOf(para(text("pick text/text or and/or"))), parseMarkdown("pick text/text or and/or"))
        assertEquals(listOf(para(MdCode("src/a.ts"))), parseMarkdown("`src/a.ts`"))
        assertEquals(
            listOf(para(text("See "), MdUrlChip("https://example.com/src/App.tsx"), text(" for details"))),
            parseMarkdown("See https://example.com/src/App.tsx for details"),
        )
    }

    @Test
    fun `a file name keeps its spaces and loses its title`() {
        assertEquals(listOf(para(MdImage("a", "charts/my plot.png"))), parseMarkdown("![a](charts/my plot.png)"))
        assertEquals(listOf(para(MdImage("a", "charts/my plot.png"))), parseMarkdown("![a](charts/my plot.png \"May\")"))
        assertEquals(listOf(para(MdImage("a", "charts/my plot.png"))), parseMarkdown("![a](<charts/my plot.png> \"May\")"))
        assertEquals(listOf(para(MdFilePath("my notes.md", null, "notes", linked = true))), parseMarkdown("[notes](my notes.md)"))
    }

    @Test
    fun linksToLocalPathsBecomeFilePaths() {
        assertEquals(listOf(para(MdFilePath("src/auth.ts", 42, "auth", linked = true))), parseMarkdown("[auth](src/auth.ts#L42)"))
        assertEquals(listOf(para(MdFilePath("/tmp/a.txt", null, "f", linked = true))), parseMarkdown("[f](file:///tmp/a.txt)"))
        assertEquals(
            listOf(para(MdLink("mailto:a@b.co", listOf(text("mail"))))),
            parseMarkdown("[mail](mailto:a@b.co)"),
        )
    }

    /** Strict markdown takes a backslash before punctuation away, and the file is not found. */
    @Test
    fun aWindowsPathKeepsItsBackslashes() {
        listOf("""C:\proj\_out\a.png""", """C:\proj\.tmp\a.png""", """C:\proj\(new)\a.png""", """c:\proj\-old\a.png""", """C:\proj\_out\.tmp\my a.png""", """..\_out\a.png""")
            .forEach { path ->
                assertEquals(listOf(para(MdImage("Sales", path))), parseMarkdown("![Sales]($path)"))
                assertEquals(listOf(para(MdImage("Sales", path))), parseMarkdown("![Sales](<$path>)"))
                assertEquals(listOf(para(MdFilePath(path, null, "Sales", linked = true))), parseMarkdown("[Sales]($path)"))
            }
        listOf("""C:\proj\_out\a.png""", """C:\proj\.tmp\a.png""", """C:\proj\(new)\a.png""", """c:\proj\-old\a.png""").forEach { path ->
            assertEquals(listOf(para(text("Saved to "), MdFilePath(path, null, path), text(" now"))), parseMarkdown("Saved to $path now"))
            assertEquals(listOf(para(MdStrong(listOf(MdFilePath(path, null, path))), text("."))), parseMarkdown("**$path**."))
        }
    }

    /** No letter or digit can be escaped, so a backslash before one is a folder's end, also with no drive in front. */
    @Test
    fun aRelativeWindowsPathKeepsItsBackslashes() {
        listOf("""out\_new\a.png""", """out\(new)\1.png""", """shots\.tmp\-old\my a.png""", """file:///C:\proj\_out\a.png""").forEach { path ->
            assertEquals(listOf(para(MdImage("Sales", path))), parseMarkdown("![Sales]($path)"))
            assertEquals(listOf(para(MdImage("Sales", path))), parseMarkdown("![Sales](<$path> \"May\")"))
        }
        assertEquals(listOf(para(MdImage("a", "docs/plan(1).png"), text(""" and a\b"""))), parseMarkdown("""![a](docs/plan\(1\).png) and a\b"""))
    }

    @Test
    fun anAddressOfTheWebEndsAtItsFirstSpace() {
        listOf("""https://x.test/p "say \"hi\""""", "https://x.test/p (a (b) c)", "https://x.test/p =300x200", "https://x.test/p 'May' ", "HTTP://x.test/p and more").forEach {
            val address = it.substringBefore(' ')
            assertEquals(it, listOf(para(MdLink(address, listOf(text("a"))))), parseMarkdown("[a]($it)"))
            assertEquals(it, listOf(para(MdImage("a", address))), parseMarkdown("![a]($it)"))
        }
        assertEquals(listOf(para(MdImage("a", "data:image/png;base64,AA=="))), parseMarkdown("![a](data:image/png;base64,AA== =30x20)"))
        assertEquals(listOf(para(MdImage("a", "https://x.test/a_b.png"))), parseMarkdown("""![a](https://x.test/a\_b.png)"""))
        assertEquals(listOf(para(MdImage("a", "charts/my plot.png"))), parseMarkdown("""![a](charts/my plot.png "say \"hi\"")"""))
        assertEquals(listOf(para(MdImage("a", "charts/my plot.png"))), parseMarkdown("![a](charts/my plot.png =300x200)"))
    }

    @Test
    fun anEscapeElsewhereIsStillOne() {
        assertEquals(listOf(para(MdImage("a", "docs/my_chart.png"))), parseMarkdown("""![a](docs/my\_chart.png)"""))
        assertEquals(listOf(para(text("note:*x"))), parseMarkdown("""note:\*x"""))
    }

    @Test
    fun filePathLinksCanBeTurnedOff() {
        val options = MarkdownOptions(filePathLinks = false)
        assertEquals(
            listOf(para(MdLink("src/auth.ts", listOf(text("auth"))))),
            parseMarkdown("[auth](src/auth.ts)", options = options),
        )
        assertEquals(listOf(para(text("Edit src/auth.ts:42"))), parseMarkdown("Edit src/auth.ts:42", options = options))
    }

    @Test
    fun streamingClosesOpenDelimiters() {
        assertEquals(
            listOf(para(text("Hello "), MdStrong(listOf(text("wor"))))),
            parseMarkdown("Hello **wor", streaming = true),
        )
        assertEquals(listOf(para(text("Hello **wor"))), parseMarkdown("Hello **wor"))
        assertEquals(listOf(para(text("Use "), MdCode("npm i"))), parseMarkdown("Use `npm i", streaming = true))
        assertEquals(listOf(para(MdStrike(listOf(text("gone"))))), parseMarkdown("~~gone", streaming = true))
        assertEquals(
            listOf(para(text("a "), MdEmphasis(listOf(text("b "), MdStrong(listOf(text("c"))))))),
            parseMarkdown("a *b **c", streaming = true),
        )
    }

    @Test
    fun streamingIncompleteLinksAndImages() {
        assertEquals(
            listOf(para(text("See "), MdLink("", listOf(text("docs")), incomplete = true))),
            parseMarkdown("See [docs](https://exa", streaming = true),
        )
        assertEquals(listOf(para(text("See [docs"))), parseMarkdown("See [docs", streaming = true))
        assertEquals(listOf(para(MdImage("shot", ""))), parseMarkdown("![shot](https://x", streaming = true))
    }

    @Test
    fun streamingCompletesOnlyTheTail() {
        val blocks = parseMarkdown("a **b\n\nc **d", streaming = true)
        assertEquals(para(text("a **b")), blocks[0])
        assertEquals(para(text("c "), MdStrong(listOf(text("d")))), blocks[1])
    }

    @Test
    fun plainTextOfInlines() {
        val inlines = listOf(
            text("a "),
            MdStrong(listOf(text("b"))),
            MdCode("c"),
            MdHardBreak,
            MdLink("x", listOf(text("d"))),
            MdUrlChip("https://e.f"),
            MdFilePath("g.ts", 1, "g.ts:1"),
            MdImage("h", "u"),
        )
        assertEquals("a bc\ndhttps://e.fg.ts:1h", inlines.plainText())
    }
}
