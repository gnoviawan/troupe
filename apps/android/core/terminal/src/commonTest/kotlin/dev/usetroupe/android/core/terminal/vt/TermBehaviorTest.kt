package dev.usetroupe.android.core.terminal.vt

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Small cases of what the native terminal view relies on, each read back through [Term]'s public surface. */
class TermBehaviorTest {
    private val esc = "\u001b"

    private fun Term.cell(row: Int, col: Int): Cell = screenLine(row)!!.cells[col]

    private fun Term.at(): Pair<Int, Int> = cursor.col to cursor.row

    @Test
    fun sgr_16_colours_set_normal_and_bright_foreground_and_background() {
        val t = Term(10, 2)
        t.feed("$esc[31;42mA$esc[91;102mB$esc[0mC")
        assertEquals(Style(fg = Color.Indexed(1), bg = Color.Indexed(2)), t.cell(0, 0).style)
        assertEquals(Style(fg = Color.Indexed(9), bg = Color.Indexed(10)), t.cell(0, 1).style)
        assertEquals(Style(), t.cell(0, 2).style)
    }

    @Test
    fun sgr_256_and_truecolor_read_semicolon_and_colon_forms() {
        val t = Term(10, 2)
        t.feed("$esc[38;5;196mA$esc[38;2;10;20;30mB$esc[38:2::40:50:60mC$esc[48:5:17mD$esc[39;49mE")
        assertEquals(Color.Indexed(196), t.cell(0, 0).style.fg)
        assertEquals(Color.Rgb(10, 20, 30), t.cell(0, 1).style.fg)
        assertEquals(Color.Rgb(40, 50, 60), t.cell(0, 2).style.fg)
        assertEquals(Color.Rgb(40, 50, 60), t.cell(0, 3).style.fg)
        assertEquals(Color.Indexed(17), t.cell(0, 3).style.bg)
        assertEquals(Style(), t.cell(0, 4).style)
    }

    @Test
    fun sgr_attributes_set_and_reset() {
        val t = Term(10, 2)
        t.feed("$esc[1;3;4;7mA$esc[mB$esc[4:3mC$esc[24mD")
        val a = t.cell(0, 0).style.flags
        assertEquals(Flags.BOLD.bits or Flags.ITALIC.bits or Flags.UNDERLINE.bits or Flags.INVERSE.bits, a.bits)
        assertEquals(Style(), t.cell(0, 1).style)
        assertEquals(Style(flags = Flags.UNDERLINE, underline = Underline.Curly), t.cell(0, 2).style)
        assertFalse(Flags.UNDERLINE in t.cell(0, 3).style.flags)
    }

    @Test
    fun cursor_moves_clamp_to_the_screen_and_save_and_restore() {
        val t = Term(10, 5)
        t.feed("$esc[3;5H")
        assertEquals(4 to 2, t.at(), "CUP is 1-based")
        t.feed("$esc[2A")
        assertEquals(4 to 0, t.at(), "CUU")
        t.feed("$esc[B")
        assertEquals(4 to 1, t.at(), "CUD with no parameter moves one row")
        t.feed("$esc[3C")
        assertEquals(7 to 1, t.at(), "CUF")
        t.feed("$esc[99C")
        assertEquals(9 to 1, t.at(), "CUF stops at the last column")
        t.feed("$esc[10D")
        assertEquals(0 to 1, t.at(), "CUB stops at column 0")
        t.feed("ab\r\n")
        assertEquals(0 to 2, t.at(), "CR then LF")
        t.feed("$esc[2;3H${esc}7$esc[5;9H${esc}8")
        assertEquals(2 to 1, t.at(), "DECSC then DECRC")
        t.feed("$esc[s$esc[H$esc[u")
        assertEquals(2 to 1, t.at(), "CSI s then CSI u")
    }

    @Test
    fun alternate_screen_1049_restores_the_normal_screen_and_cursor() {
        val t = Term(10, 3)
        t.feed("shell$esc[?1049h$esc[2J$esc[2;3Hvim")
        assertTrue(t.altScreen)
        assertEquals("", t.text(0))
        assertEquals("  vim", t.text(1))
        assertEquals(3, t.lines.size, "the alternate screen has no scrollback")
        t.feed("$esc[?1049l")
        assertFalse(t.altScreen)
        assertEquals("shell", t.text(0))
        assertEquals("", t.text(1))
        assertEquals(5 to 0, t.at())
    }

    @Test
    fun printing_in_the_last_column_defers_the_wrap_to_the_next_character() {
        val t = Term(4, 3)
        t.feed("abcd")
        assertEquals(4 to 0, t.at(), "the cursor waits at col == cols")
        assertFalse(t.screenLine(1)!!.wrapped)
        t.feed("e")
        assertEquals(1 to 1, t.at())
        assertEquals("abcd", t.text(0))
        assertEquals("e", t.text(1))
        assertTrue(t.screenLine(1)!!.wrapped, "the row continues the one above")
    }

    @Test
    fun a_cjk_character_takes_its_cell_and_an_empty_trailing_cell() {
        val t = Term(10, 2)
        t.feed("a中b")
        assertEquals(Cell("中", 2, Style()), t.cell(0, 1))
        assertEquals(Cell("", 0, Style()), t.cell(0, 2))
        assertEquals("b", t.cell(0, 3).text)
        assertEquals(4 to 0, t.at())
    }

    @Test
    fun a_wide_character_that_does_not_fit_wraps_whole() {
        val t = Term(3, 2)
        t.feed("ab中")
        assertEquals("ab", t.text(0))
        assertEquals(Cell("中", 2, Style()), t.cell(1, 0))
        assertEquals(0, t.cell(1, 1).width)
        assertTrue(t.screenLine(1)!!.wrapped)
        assertEquals(2 to 1, t.at())
    }

    /** xterm.js's Unicode 6 width table, which the React terminal uses, gives emoji one column. */
    @Test
    fun an_emoji_takes_one_cell_holding_its_surrogate_pair() {
        val t = Term(10, 2)
        t.feed("😀x")
        assertEquals(Cell("😀", 1, Style()), t.cell(0, 0))
        assertEquals("x", t.cell(0, 1).text)
        assertEquals(2 to 0, t.at())
    }

    @Test
    fun scrollback_grows_past_the_screen_then_drops_its_oldest_lines_at_the_limit() {
        val t = Term(4, 2, 3)
        t.feed("1\r\n2\r\n3")
        assertEquals(3, t.lines.size)
        assertEquals(1, t.screenStart)
        assertEquals(0, t.dropped)
        t.feed("\r\n4\r\n5\r\n6\r\n7")
        assertEquals(listOf("3", "4", "5", "6", "7"), t.lines.map { it.cells[0].text })
        assertEquals(3, t.screenStart)
        assertEquals(2, t.dropped)
        assertEquals(3, t.scrollback)
    }

    @Test
    fun a_utf8_character_split_across_advance_calls_prints_once() {
        val t = Term(10, 2)
        t.advance(byteArrayOf(0xC3.toByte()))
        assertEquals(0 to 0, t.at(), "half a character prints nothing")
        t.advance(byteArrayOf(0xA9.toByte(), 'x'.code.toByte()))
        assertEquals("é", t.cell(0, 0).text)
        assertEquals("x", t.cell(0, 1).text)
        t.advance(byteArrayOf(0xF0.toByte()))
        t.advance(byteArrayOf(0x9F.toByte()))
        t.advance(byteArrayOf(0x98.toByte(), 0x80.toByte(), 'y'.code.toByte()))
        assertEquals("😀", t.cell(0, 2).text)
        assertEquals("y", t.cell(0, 3).text)
        assertEquals(4 to 0, t.at())
    }

    @Test
    fun an_invalid_utf8_byte_prints_the_replacement_character() {
        val t = Term(10, 2)
        t.advance(byteArrayOf(0xFF.toByte(), 'z'.code.toByte()))
        assertEquals("�", t.cell(0, 0).text)
        assertEquals("z", t.cell(0, 1).text)
    }

    @Test
    fun osc_0_and_2_set_the_title_with_either_terminator() {
        val t = Term(10, 2)
        t.feed("$esc]0;hello\u0007")
        assertEquals("hello", t.title)
        t.feed("$esc]2;a;b$esc\\")
        assertEquals("a;b", t.title)
        t.feed("$esc]2;spl")
        t.feed("it\u0007after")
        assertEquals("split", t.title)
        assertEquals("after", t.text(0))
    }

    @Test
    fun dsr_6n_answers_the_cursor_position_once() {
        val t = Term(10, 5)
        t.feed("$esc[3;4H$esc[6n")
        assertEquals("$esc[3;4R", t.takeReplies().decodeToString())
        assertEquals(0, t.takeReplies().size, "takeReplies clears what it returned")
    }

    @Test
    fun a_row_snapshot_keeps_its_cells_after_more_output() {
        val t = Term(10, 2)
        t.feed("abc")
        val snapshot = t.screenLine(0)!!.cells.toList()
        t.feed("\rxyz$esc[2K")
        assertEquals(listOf("a", "b", "c"), snapshot.take(3).map { it.text })
        assertEquals("", t.text(0))
    }
}
