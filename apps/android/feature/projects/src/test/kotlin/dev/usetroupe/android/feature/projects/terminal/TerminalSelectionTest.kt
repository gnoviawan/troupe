package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.vt.Term
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The text a long-press, a drag and Select all copy, on rows the emulator produced. */
class TerminalSelectionTest {
    /** [output] fed through a [cols] x [rows] terminal, read back as drawn rows. */
    private fun screen(cols: Int, rows: Int, output: String): List<ScreenLine> {
        val term = Term(cols, rows)
        term.advance(output.replace("\n", "\r\n").encodeToByteArray())
        return (0 until term.rows).map { r -> term.screenLine(r)!!.let { ScreenLine(it.cells.toList(), it.wrapped) } }
    }

    private fun select(from: CellPos, to: CellPos) = TerminalSelection(from, to)

    @Test
    fun aLongPressSelectsTheWordUnderTheFinger() {
        val lines = screen(20, 1, "echo hello world")
        val word = wordSelection(lines, CellPos(0, 7))!!
        assertEquals(select(CellPos(0, 5), CellPos(0, 9)), word)
        assertEquals("hello", selectionText(lines, word))
    }

    @Test
    fun aLongPressOnASeparatorSelectsThatCell() {
        val lines = screen(20, 1, "f(x)")
        assertEquals(select(CellPos(0, 1), CellPos(0, 1)), wordSelection(lines, CellPos(0, 1)))
        assertNull("no row there", wordSelection(lines, CellPos(4, 0)))
    }

    @Test
    fun aWideGlyphIsReadOnceAndNeverHalved() {
        val lines = screen(12, 1, "ab你好cd")
        assertEquals(2, lines[0].cells[2].width)
        assertEquals(0, lines[0].cells[3].width)
        assertEquals("starting on a spacer takes the whole glyph", "你好c", selectionText(lines, select(CellPos(0, 3), CellPos(0, 6))))
        assertEquals("ab你好cd", selectionText(lines, wordSelection(lines, CellPos(0, 5))!!))
    }

    @Test
    fun trailingBlanksAreDroppedFromEachRow() {
        val lines = screen(10, 2, "hi\nthere")
        assertEquals("hi\nthere", selectionText(lines, select(CellPos(0, 0), CellPos(1, 9))))
    }

    @Test
    fun aDragAcrossRowsKeepsTheirLineBreaks() {
        val lines = screen(10, 3, "one\ntwo\nthree")
        assertEquals("ne\ntw", selectionText(lines, select(CellPos(0, 1), CellPos(1, 1))))
        assertEquals("dragging up selects the same text", "ne\ntw", selectionText(lines, select(CellPos(1, 1), CellPos(0, 1))))
    }

    @Test
    fun aWrappedLineJoinsWithoutABreak() {
        val lines = screen(5, 2, "abcdefgh")
        assertTrue(lines[1].wrapped)
        assertEquals("abcdefgh", selectionText(lines, selectAll(lines)!!))
    }

    @Test
    fun selectAllKeepsBlankRowsBetweenText() {
        val lines = screen(6, 4, "a\n\nb")
        assertEquals("a\n\nb", selectionText(lines, selectAll(lines)!!))
        assertNull(selectAll(emptyList()))
    }

    @Test
    fun theOutputNodeReportsEachRowOnItsOwnLine() {
        val lines = screen(20, 4, "echo hello\nhello\n")
        val text = outputText(lines, lines.size)
        assertEquals("echo hello\nhello\n\n", text)
        assertTrue("the E2E flow's match", Regex("(?s)(.*\\n)?hello *(\\n.*)?").matches(text))
    }

    @Test
    fun columnsOnClampToTheRow() {
        val selection = select(CellPos(0, 3), CellPos(2, 40))
        assertEquals(3..9, selection.columnsOn(0, 10))
        assertEquals(0..9, selection.columnsOn(1, 10))
        assertEquals(0..9, selection.columnsOn(2, 10))
        assertNull(selection.columnsOn(3, 10))
    }
}
