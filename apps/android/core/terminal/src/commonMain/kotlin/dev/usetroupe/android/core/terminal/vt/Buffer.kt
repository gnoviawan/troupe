package dev.usetroupe.android.core.terminal.vt

/** A character set a G0 to G3 slot holds. */
internal enum class Charset {
    Ascii,

    /** DEC special graphics (`ESC ( 0`): line drawing. */
    DecGraphics,

    /** The United Kingdom set (`ESC ( A`): `#` reads `£`. */
    Uk;

    fun map(c: Int): Int = when (this) {
        Ascii -> c
        Uk -> if (c == '#'.code) '£'.code else c
        DecGraphics -> DEC_GRAPHICS[c] ?: c
    }

    companion object {
        fun ascii(): Array<Charset> = Array(4) { Ascii }
    }
}

private val DEC_GRAPHICS: Map<Int, Int> = mapOf(
    '`' to '◆', 'a' to '▒', 'b' to '␉', 'c' to '␌', 'd' to '␍', 'e' to '␊', 'f' to '°', 'g' to '±',
    'h' to '␤', 'i' to '␋', 'j' to '┘', 'k' to '┐', 'l' to '┌', 'm' to '└', 'n' to '┼', 'o' to '⎺',
    'p' to '⎻', 'q' to '─', 'r' to '⎼', 's' to '⎽', 't' to '├', 'u' to '┤', 'v' to '┴', 'w' to '┬',
    'x' to '│', 'y' to '≤', 'z' to '≥', '{' to 'π', '|' to '≠', '}' to '£', '~' to '·',
).entries.associate { (k, v) -> k.code to v.code }

/** What `DECSC` saves and `DECRC` restores. */
internal class Saved {
    var x = 0

    /** An absolute line index, so a restore after scrolling lands where xterm.js puts it. */
    var y = 0
    var style = Style.DEFAULT
    var charsets = Charset.ascii()
    var glevel = 0
    var origin = false
    var wraparound = true
}

internal const val TAB_WIDTH = 4

/**
 * A screen buffer as xterm.js's `Buffer` keeps it: one list of lines whose last `rows` are the
 * screen and the rest scrollback, the cursor, the scroll region, tab stops and the saved cursor.
 */
internal class Buffer(cols: Int, rows: Int, scrollback: Int) {
    val lines = ArrayDeque<Line>()

    /** The most lines kept: the screen plus the scrollback. */
    var cap = rows + scrollback
    var x = 0
    var y = 0
    var top = 0
    var bottom = rows - 1
    var tabs = BooleanArray(0)
    val saved = Saved()

    /** Lines dropped from the top of the scrollback so far. */
    var dropped = 0

    init {
        fillRows(cols, rows, Style.DEFAULT)
        resetTabs(cols)
    }

    /** The index in [lines] of the screen's first row (xterm.js's `ybase`). */
    fun base(rows: Int): Int = maxOf(lines.size - rows, 0)

    fun fillRows(cols: Int, rows: Int, fill: Style) {
        while (lines.size < rows) lines.addLast(Line(cols, fill))
    }

    fun resetTabs(cols: Int) {
        tabs = BooleanArray(cols) { it % TAB_WIDTH == 0 }
    }

    private fun isStop(col: Int): Boolean = col in tabs.indices && tabs[col]

    fun nextStop(cols: Int): Int {
        var c = x + 1
        while (c < cols && !isStop(c)) c++
        return minOf(c, cols - 1)
    }

    fun prevStop(cols: Int): Int {
        var c = minOf(x, cols)
        while (c > 0) {
            c--
            if (isStop(c)) break
        }
        return minOf(c, cols - 1)
    }

    /**
     * `BufferService.scroll`: the region moves up a line and a blank [fill] line enters at its
     * bottom. With the region's top at the screen's top the line that leaves goes to the
     * scrollback, dropping the oldest line once the buffer is full.
     */
    fun scroll(cols: Int, rows: Int, fill: Style, wrapped: Boolean) {
        val base = base(rows)
        val line = Line(cols, fill).also { it.wrapped = wrapped }
        if (top == 0) {
            lines.add(base + bottom + 1, line)
            if (lines.size > cap) {
                lines.removeFirst()
                dropped++
            }
        } else {
            lines.removeAt(base + top)
            lines.add(base + bottom, line)
        }
    }

    /**
     * `Buffer.resize` without reflow: rows come back from the scrollback when the screen grows
     * and go to it when it shrinks below the cursor.
     */
    fun resize(oldCols: Int, oldRows: Int, cols: Int, rows: Int, scrollback: Int) {
        val fill = Style.DEFAULT
        if (cols > oldCols) {
            for (line in lines) line.resize(cols, fill)
        }
        var base = base(oldRows)
        var addToY = 0
        if (rows > oldRows) {
            repeat(rows - oldRows) {
                if (lines.size < rows + base) {
                    if (base > 0 && lines.size <= base + y + addToY + 1) {
                        base--
                        addToY++
                    } else {
                        lines.addLast(Line(cols, fill))
                    }
                }
            }
        } else {
            repeat(oldRows - rows) {
                if (lines.size > rows + base) {
                    if (lines.size > base + y + 1) lines.removeLast() else base++
                }
            }
        }
        val newCap = rows + scrollback
        if (lines.size > newCap) {
            val trim = lines.size - newCap
            repeat(trim) { lines.removeFirst() }
            dropped += trim
            saved.y = maxOf(saved.y - trim, 0)
        }
        cap = newCap
        x = minOf(x, cols - 1)
        y = minOf(y, rows - 1) + addToY
        saved.x = minOf(saved.x, cols - 1)
        top = 0
        bottom = rows - 1
        if (cols < oldCols) {
            for (line in lines) line.resize(cols, fill)
        }
        // The screen is the last `rows` lines; a buffer shorter than that grows at the bottom.
        fillRows(cols, rows, fill)
        val maxY = maxOf(lines.size - base(rows) - 1, 0)
        y = minOf(y, maxY)
        if (tabs.size != cols) {
            val old = tabs.size
            tabs = tabs.copyOf(cols)
            for (c in old until cols) tabs[c] = c % TAB_WIDTH == 0
        }
    }
}
