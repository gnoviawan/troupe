package dev.usetroupe.android.feature.chat.transcript.markdown

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** C4 reading rules: code card headers, chips, numeric table columns, list markers, link cards. */
class ReadingBlocksTest {
    private fun code(markdown: String) = parseMarkdown(markdown).single() as MdCodeBlock

    @Test
    fun aFenceNamesItsFileInTheCardHeader() {
        assertEquals("login.css", codeHeaderLabel(code("```css login.css\n.a {}\n```")))
        assertEquals("login.css", codeHeaderLabel(code("```css title=\"src/styles/login.css\"\n.a {}\n```")))
        assertEquals("session.ts", codeHeaderLabel(code("```ts:src/session.ts\nlet a\n```")))
        assertEquals("login.css", codeHeaderLabel(code("```login.css\n.a {}\n```")))
        assertEquals("kotlin", codeHeaderLabel(code("```kotlin\nval a = 1\n```")))
        assertEquals("text", codeHeaderLabel(code("```\nplain\n```")))
    }

    @Test
    fun theFenceLanguageStillDrivesHighlighting() {
        assertEquals(FenceInfo("css", "login.css"), FenceInfo.parse("css login.css"))
        assertEquals(FenceInfo("css", "login.css"), FenceInfo.parse("login.css"))
        assertEquals(FenceInfo(null, "a.kt"), FenceInfo.parse("title=\"src/a.kt\""))
        assertEquals(FenceInfo("bash", null), FenceInfo.parse("bash --ci"))
    }

    @Test
    fun aPathInCodeIsAFileChipAndABareNameStaysCode() {
        assertEquals(InlineCodeKind.File, inlineCodeKind("src/styles/login.css", " and"))
        assertEquals("login.css", chipFileName("src/styles/login.css"))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("footer.css", " to use"))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("position: fixed", null))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("bun test visual", null))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("https://example.com/a.js", null))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("text/plain", null))
    }

    @Test
    fun aNameBeforeSkillIsASkillChip() {
        assertEquals(InlineCodeKind.Skill, inlineCodeKind("frontend-design", " skill."))
        assertEquals(InlineCodeKind.Skill, inlineCodeKind("pstack:tdd", " skills"))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("frontend-design", " is"))
        assertEquals(InlineCodeKind.Code, inlineCodeKind("Bun Test", " skill"))
    }

    @Test
    fun numberColumnsAlignRightAndTextColumnsDoNot() {
        val table = parseMarkdown(
            """
            | Suite | Before | After | Delta | Note |
            |---|---|---|---|---|
            | visual | 41.2 s | 38.9 s | −6% | faster |
            | login | 6.4 s |  | 12 | v2 |
            """.trimIndent(),
        ).single() as MdTable
        assertEquals(setOf(1, 2, 3), numericColumns(table))
    }

    @Test
    fun listMarkersCountFromTheListStart() {
        val ordered = parseMarkdown("3. a\n4. b").single() as MdList
        assertEquals(listOf("3.", "4."), ordered.items.indices.map { listMarker(ordered, it) })
        val bullets = parseMarkdown("- a\n- b").single() as MdList
        assertEquals("•", listMarker(bullets, 1))
    }

    @Test
    fun onlyALinkOnItsOwnLineBecomesACard() {
        val url = "https://developer.mozilla.org/en-US/docs/Web/CSS/position"
        assertEquals(url, standaloneLink(parseMarkdown(url).single() as MdParagraph))
        assertEquals(url, standaloneLink(parseMarkdown("[$url]($url)").single() as MdParagraph))
        assertNull(standaloneLink(parseMarkdown("See $url for more").single() as MdParagraph))
        assertNull(standaloneLink(parseMarkdown("[MDN]($url)").single() as MdParagraph))
    }

    @Test
    fun aCardWithoutAPreviewShowsTheWholeUrl() {
        val url = "https://www.example.com/a/very/long/path?with=query"
        assertEquals(LinkCardText(url, null, fullUrl = true), linkCardText(url, null))
        assertEquals(LinkCardText(url, null, fullUrl = true), linkCardText(url, LinkPreview(url, title = " ", siteName = "Example", icon = null)))
        assertEquals(LinkCardText("Position", "example.com", fullUrl = false), linkCardText(url, LinkPreview(url, "Position", null, null)))
        assertEquals(LinkCardText("Position", "MDN", fullUrl = false), linkCardText(url, LinkPreview(url, "Position", "MDN", null)))
    }

    @Test
    fun theHostDropsWwwPortAndCredentials() {
        assertEquals("example.com", hostOf("https://www.example.com/a"))
        assertEquals("localhost", hostOf("http://user@localhost:5173/x?y#z"))
        assertNull(hostOf("not a url"))
    }
}
