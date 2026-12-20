package dev.usetroupe.android.core.terminal.vt

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.time.Duration
import kotlin.time.TimeSource

/** The unit tests of Rune's `troupe-term` (`term_tests.rs`), on the Kotlin port. */
class TermTest {
    @Test
    fun prints_wraps_and_scrolls_into_scrollback() {
        val t = Term(4, 2, 10)
        t.feed("abcdef\r\ngh\r\nij")
        assertEquals("gh", t.text(0))
        assertEquals("ij", t.text(1))
        assertEquals(4, t.lines.size)
        assertTrue(t.lines[1].wrapped, "ef continues abcd")
        assertEquals(2, t.cursor.col)
    }

    @Test
    fun sgr_sets_colours_and_flags() {
        val t = Term(10, 2)
        t.feed("\u001b[1;9;38;5;208;48;2;1;2;3mX")
        val c = t.screenLine(0)!!.cells[0]
        assertEquals(Color.Indexed(208), c.style.fg)
        assertEquals(Color.Rgb(1, 2, 3), c.style.bg)
        assertTrue(Flags.BOLD in c.style.flags && Flags.STRIKE in c.style.flags)
    }

    @Test
    fun wide_characters_take_two_cells() {
        val t = Term(10, 2)
        t.feed("中x")
        val cells = t.screenLine(0)!!.cells
        assertEquals("中", cells[0].text)
        assertEquals(2, cells[0].width)
        assertEquals(0, cells[1].width)
        assertEquals("x", cells[2].text)
    }

    @Test
    fun the_alternate_screen_keeps_the_normal_one() {
        val t = Term(10, 3)
        t.feed("shell\u001b[?1049h\u001b[2Jvim")
        assertTrue(t.altScreen)
        assertEquals("     vim", t.text(0))
        t.feed("\u001b[?1049l")
        assertEquals("shell", t.text(0))
    }

    @Test
    fun answers_cursor_reports() {
        val t = Term(10, 3)
        t.feed("ab\u001b[6n\u001b[c")
        assertEquals("\u001b[1;3R\u001b[?1;2c", t.takeReplies().decodeToString())
    }

    @Test
    fun a_reset_keeps_the_answers_owed_before_it() {
        val t = Term(10, 3)
        t.feed("ab\u001b[6n\u001bc")
        assertEquals("\u001b[1;3R", t.takeReplies().decodeToString())
        assertEquals("", t.text(0))
    }

    @Test
    fun reverse_wrap_backspace_unwraps_the_line() {
        val t = Term(4, 3)
        t.feed("abcdef\u001b[?45h")
        assertTrue(t.screenLine(1)!!.wrapped)
        t.feed("\r\u0008")
        assertFalse(t.screenLine(1)!!.wrapped)
    }

    @Test
    fun a_mark_after_a_resize_to_two_columns_does_not_underflow() {
        // A lone variation selector leaves a zero-width cell at column 0; the resize puts the
        // cursor on column 1 right after it, where a mark used to reach for column -1.
        val t = Term(4, 2)
        t.feed("️a")
        t.resize(2, 2)
        t.feed("́")
        assertEquals(2, t.cursor.col)
        assertEquals("️́", t.text(0))
    }

    @Test
    fun a_cell_keeps_a_bounded_run_of_marks() {
        val t = Term(10, 2)
        t.feed("e" + "́".repeat(100))
        val cell = t.screenLine(0)!!.cells[0]
        assertEquals("e" + "́".repeat(MAX_MARKS), cell.text)
        assertEquals(1, t.cursor.col)
    }

    @Test
    fun a_million_marks_parse_in_linear_time() {
        val small = markRunTime(100_000)
        val big = markRunTime(1_000_000)
        // Linear time reads about 10x; the quadratic append read over 1000x.
        assertTrue(big < small * 40, "100k marks $small, 1M marks $big")
    }

    /** Parse time for [n] marks on one cell, the best of three runs. */
    private fun markRunTime(n: Int): Duration {
        val bytes = ("e" + "́".repeat(n)).encodeToByteArray()
        return (0 until 3).minOf {
            val t = Term(80, 24)
            val start = TimeSource.Monotonic.markNow()
            t.advance(bytes)
            start.elapsedNow()
        }
    }

    @Test
    fun dropped_counts_lines_the_scrollback_lets_go() {
        val t = Term(4, 2, 3)
        t.feed("1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7")
        assertEquals(5, t.lines.size)
        assertEquals(2, t.dropped)
    }

    /**
     * `ED 3`, which `clear` sends after `ED 2`, trims the saved lines: xterm.js's `trimStart`
     * counts them, so a position taken earlier moves up with the rows that stayed.
     */
    @Test
    fun erase_saved_lines_drops_the_scrollback_it_removes() {
        val t = Term(20, 3, 10)
        t.feed("one\r\ntwo\r\nthree\r\nfour\r\nfive")
        val saved = t.screenStart
        val before = t.dropped
        assertTrue(saved > 0, "the print left saved lines")
        t.feed("\u001b[3J")
        assertEquals(before + saved, t.dropped, "every saved line counts as dropped")
        assertEquals(0, t.screenStart)
    }

    @Test
    fun a_million_marks_after_a_resize_to_two_columns_stay_bounded() {
        val marks = "́".repeat(1_000_000).encodeToByteArray()
        val t = Term(4, 2)
        t.feed("️a")
        t.resize(2, 2)
        t.advance(marks)
        t.resize(2, 2)
        t.advance(marks)
        assertTrue(t.cursor.col <= 2, "the cursor stays on the screen or its pending wrap")
        for (row in 0 until 2) {
            for (cell in t.screenLine(row)!!.cells) {
                // Every character here is in the BMP: a base and its marks, one UTF-16 unit each.
                assertTrue(cell.text.length <= 1 + MAX_MARKS, "a cell kept ${cell.text.length} characters")
            }
        }
    }

    @Test
    fun a_mark_with_no_base_at_the_wrap_point_wraps_on_the_next_print() {
        // On 2 columns, as xterm.js runs it: the cursor stops on column 1, the first mark takes
        // that cell, and the second has no base cell at the wrap point. X then wraps to the next
        // row: it fills column 0, and the cursor rests on column 1.
        val t = Term(2, 3)
        t.feed("ab\r\u001b[2Ć́")
        assertEquals(0 to 2, t.cursor.row to t.cursor.col, "the cursor never passes the edge")
        t.feed("X")
        assertEquals("X", t.text(1))
        assertEquals(1 to 1, t.cursor.row to t.cursor.col)
        assertTrue(t.screenLine(1)!!.wrapped, "the row continues the one above")
    }

    @Test
    fun a_third_mark_at_the_wrap_point_carries_on_at_column_zero_and_scrolls_at_the_bottom() {
        val t = Term(2, 1)
        t.feed("ab\r\u001b[2Ć́́")
        assertEquals(0 to 1, t.cursor.row to t.cursor.col, "the bottom row scrolled, the mark took column 0")
        assertEquals("́", t.screenLine(0)!!.cells[0].text)
    }

    @Test
    fun a_line_feed_after_a_mark_at_the_wrap_point_keeps_the_wrap_point() {
        // xterm.js steps the cursor from `cols + 1` back to `cols`, so the next character wraps.
        val t = Term(2, 3)
        t.feed("ab\r\u001b[2Ć́\n")
        assertEquals(1 to 2, t.cursor.row to t.cursor.col)
        t.feed("Y")
        assertEquals(2 to 1, t.cursor.row to t.cursor.col)
        assertEquals("Y", t.text(2))
    }

    @Test
    fun an_erase_after_a_mark_at_the_wrap_point_clamps_like_xterm() {
        // CSI K restricts the cursor to `cols`, so the line feed then steps back to `cols - 1`.
        val t = Term(2, 3)
        t.feed("ab\r\u001b[2Ć́\u001b[K\nY")
        assertEquals(" Y", t.text(1))
        assertEquals(1 to 2, t.cursor.row to t.cursor.col)
    }
}

internal fun Term.feed(text: String) = advance(text.encodeToByteArray())

/** Screen row [row] as text: a blank cell reads as a space, trailing spaces trimmed. */
internal fun Term.text(row: Int): String =
    screenLine(row)?.cells?.joinToString("") { it.text.ifEmpty { " " } }?.trimEnd() ?: ""
