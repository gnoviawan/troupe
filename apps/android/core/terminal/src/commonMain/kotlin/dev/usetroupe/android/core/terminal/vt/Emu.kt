package dev.usetroupe.android.core.terminal.vt

/**
 * The terminal: two buffers, the pen, the modes, and the operations escape sequences run. Each
 * operation follows the xterm.js `InputHandler` method it is named after, so the cells match the
 * React terminal's. The dispatch from parsed sequences lives in `Dispatch.kt`.
 */
internal class Emu(var cols: Int, var rows: Int, val scrollback: Int) : Perform {
    var normal = Buffer(cols, rows, scrollback)
    var alt = emptyAlt(cols, rows)
    var altActive = false
    var pen = Style.DEFAULT
    var modes = Modes()
    var charsets = Charset.ascii()
    var glevel = 0
    var cursorHidden = false
    var cursorShape: CursorShape? = null
    var cursorBlink: Boolean? = null
    var title = ""
    val replies = StringBuilder()

    /**
     * The width of the last character printed in this run (xterm.js's join state), or 0 after any
     * other action: a zero-width character after it combines onto it.
     */
    var preceding = 0

    /**
     * A zero-width mark with no base cell was printed at the wrap point. xterm.js writes it
     * nowhere and moves its cursor to `cols + 1`; that position is kept here as this flag, so `x`
     * never passes `cols` while the next print still wraps as xterm.js's does.
     */
    var markWrap = false

    private fun emptyAlt(cols: Int, rows: Int): Buffer = Buffer(cols, rows, 0).also { it.lines.clear() }

    fun buf(): Buffer = if (altActive) alt else normal

    /** The screen row [y]. */
    fun row(y: Int): Line {
        val b = buf()
        return b.lines[b.base(rows) + y]
    }

    fun eraseStyle(): Style = pen.erase()

    private fun scroll(wrapped: Boolean) {
        buf().scroll(cols, rows, eraseStyle(), wrapped)
    }

    fun restrictCursor(maxCol: Int) {
        // xterm.js clamps its `cols + 1` mark-wrap position too (to `cols` at most).
        markWrap = false
        val b = buf()
        b.x = minOf(b.x, maxCol)
        b.y = if (modes.origin) b.y.coerceIn(b.top, b.bottom) else minOf(b.y, rows - 1)
    }

    fun setCursor(x: Int, y: Int) {
        val b = buf()
        val yy = if (modes.origin) b.top + y else y
        b.x = maxOf(x, 0)
        b.y = maxOf(yy, 0)
        restrictCursor(cols - 1)
    }

    fun moveCursor(dx: Int, dy: Int) {
        restrictCursor(cols - 1)
        val b = buf()
        setCursor(b.x + dx, b.y + dy)
    }

    /**
     * `InputHandler.print` for one character, with the clean-ups xterm.js runs around a printed
     * run done around each character, which leaves the same cells.
     */
    override fun print(c: Int) {
        val ch = if (c < 127) charsets[glevel].map(c) else c
        if (ch == 0xAD) return
        printStart()
        val wasArmed = markWrap
        markWrap = false
        val armed = wasArmed && buf().x >= cols
        var w = width(ch)
        val join = w == 0 && preceding != 0
        val oldWidth = if (join) preceding else 0
        if (join && oldWidth > w) w = oldWidth
        preceding = w
        val style = pen
        val x0 = buf().x
        if (armed || x0 + w > cols + oldWidth) {
            if (modes.wraparound) {
                val line = row(buf().y)
                for (col in x0 until cols) line.putBlank(col, style)
                val b = buf()
                b.x = 0
                b.y += 1
                if (b.y == b.bottom + 1) {
                    b.y -= 1
                    scroll(true)
                } else {
                    if (b.y >= rows) b.y = rows - 1
                    row(b.y).wrapped = true
                }
            } else {
                buf().x = cols - 1
                if (w == 2) return
            }
        }
        val x = buf().x
        val y = buf().y
        if (join && x > 0) {
            val offset = if (rowWidth(x - 1) != 0) 1 else 2
            val line = row(y)
            if (x - offset >= 0) line.addMark(x - offset, ch)
            for (col in x until x + (w - oldWidth)) line.putSpacer(col, style)
            buf().x += w - oldWidth
            return
        }
        if (w == 0 && x >= cols) {
            // A mark with no base cell at the wrap point (xterm.js writes it past the line's last
            // cell, which keeps nothing, and moves to `cols + 1`): nothing is written, and the next
            // print wraps to column 0 of the next row (scrolling at the bottom).
            markWrap = true
            return
        }
        val line = row(y)
        if (modes.insert) {
            line.insertCells(x, w, style)
            if (line.slots[cols - 1].width == 2) line.putBlank(cols - 1, style)
        }
        line.put(x, ch, w, style)
        for (col in x + 1 until x + maxOf(w, 1)) line.putSpacer(col, style)
        buf().x = x + maxOf(w, 1)
        printEnd()
    }

    fun rowWidth(x: Int): Int {
        val b = buf()
        return b.lines[b.base(rows) + b.y].slots.getOrNull(x)?.width ?: 1
    }

    /** Before a printed run, as xterm.js's `print` does ahead of its loop. */
    private fun printStart() {
        val x = buf().x
        if (x > 0 && x <= cols && rowWidth(x - 1) == 2) row(buf().y).putBlank(x - 1, pen)
    }

    /** After a printed run, as xterm.js's `print` does after its loop. */
    private fun printEnd() {
        val x = buf().x
        if (x < cols) {
            val line = row(buf().y)
            val cell = line.slots[x]
            if (cell.width == 0 && !cell.hasContent) line.putBlank(x, pen)
        }
    }

    fun lineFeed() {
        val b = buf()
        b.y += 1
        if (b.y == b.bottom + 1) {
            b.y -= 1
            scroll(false)
        } else if (b.y >= rows) {
            b.y = rows - 1
        } else {
            row(b.y).wrapped = false
        }
        // xterm.js steps a cursor past the edge back one column: from `cols + 1` (the armed mark
        // wrap) that is `cols` itself, the plain wrap point.
        val armed = markWrap
        markWrap = false
        val bb = buf()
        if (bb.x >= cols && !armed) bb.x -= 1
    }

    fun backspace() {
        if (!modes.reverseWraparound) {
            restrictCursor(cols - 1)
            val b = buf()
            b.x = maxOf(b.x - 1, 0)
            return
        }
        restrictCursor(cols)
        val b = buf()
        if (b.x > 0) {
            b.x -= 1
        } else {
            val base = b.base(rows)
            if (b.y > b.top && b.y <= b.bottom && b.lines[base + b.y].wrapped) {
                b.lines[base + b.y].wrapped = false
                b.y -= 1
                b.x = cols - 1
                val cell = b.lines[base + b.y].slots[b.x]
                if (cell.width != 0 && !cell.hasContent) b.x -= 1
            }
        }
        restrictCursor(cols - 1)
    }

    fun tab() {
        val b = buf()
        if (b.x < cols) b.x = b.nextStop(cols)
    }

    fun index() {
        restrictCursor(cols - 1)
        val b = buf()
        b.y += 1
        if (b.y == b.bottom + 1) {
            b.y -= 1
            scroll(false)
        } else if (b.y >= rows) {
            b.y = rows - 1
        }
        restrictCursor(cols - 1)
    }

    fun reverseIndex() {
        restrictCursor(cols - 1)
        val fill = eraseStyle()
        val b = buf()
        if (b.y == b.top) {
            val base = b.base(rows)
            b.lines.removeAt(base + b.bottom)
            b.lines.add(base + b.y, Line(cols, fill))
        } else {
            b.y = maxOf(b.y - 1, 0)
            restrictCursor(cols - 1)
        }
    }

    fun eraseInLine(y: Int, start: Int, end: Int, clearWrap: Boolean) {
        val fill = eraseStyle()
        val line = row(y)
        line.replaceCells(start, end, fill)
        if (clearWrap) line.wrapped = false
    }

    /** `_resetBufferLine`. */
    fun resetLine(y: Int) {
        val line = row(y)
        line.fill(Cell.blank(eraseStyle()))
        line.wrapped = false
    }

    /**
     * The region's lines `at..` shift down [n] (a blank [fill] line enters at [at], the region's
     * last line leaves), or up when [up].
     */
    fun shiftRegion(at: Int, n: Int, up: Boolean, fill: Style) {
        val b = buf()
        val base = b.base(rows)
        repeat(n) {
            if (up) {
                b.lines.removeAt(base + at)
                b.lines.add(base + b.bottom, Line(cols, fill))
            } else {
                b.lines.removeAt(base + b.bottom)
                b.lines.add(base + at, Line(cols, fill))
            }
        }
    }

    fun saveCursor() {
        val b = buf()
        b.saved.x = b.x
        b.saved.y = b.base(rows) + b.y
        b.saved.style = pen
        b.saved.charsets = charsets.copyOf()
        b.saved.glevel = glevel
        b.saved.origin = modes.origin
        b.saved.wraparound = modes.wraparound
    }

    fun restoreCursor() {
        val b = buf()
        val s = b.saved
        b.x = s.x
        b.y = maxOf(s.y - b.base(rows), 0)
        pen = pen.copy(fg = s.style.fg, bg = s.style.bg, flags = s.style.flags)
        charsets = s.charsets.copyOf()
        glevel = s.glevel
        modes = modes.copy(origin = s.origin, wraparound = s.wraparound)
        restrictCursor(cols - 1)
    }

    fun activateAlt() {
        if (altActive) return
        alt.fillRows(cols, rows, eraseStyle())
        alt.x = normal.x
        alt.y = normal.y
        altActive = true
    }

    fun activateNormal() {
        if (!altActive) return
        normal.x = alt.x
        normal.y = alt.y
        alt = emptyAlt(cols, rows)
        altActive = false
    }

    fun reply(text: String) {
        replies.append(text)
    }

    /** `RIS`: a fresh terminal of the same size that keeps the title and the answers still owed. */
    fun fullReset() {
        normal = Buffer(cols, rows, scrollback)
        alt = emptyAlt(cols, rows)
        altActive = false
        pen = Style.DEFAULT
        modes = Modes()
        charsets = Charset.ascii()
        glevel = 0
        cursorHidden = false
        cursorShape = null
        cursorBlink = null
        preceding = 0
        markWrap = false
    }

    fun resize(cols: Int, rows: Int) {
        val oldCols = this.cols
        val oldRows = this.rows
        // The cursor may now sit where the last character never was.
        preceding = 0
        markWrap = false
        normal.resize(oldCols, oldRows, cols, rows, scrollback)
        if (altActive) alt.resize(oldCols, oldRows, cols, rows, 0) else alt = emptyAlt(cols, rows)
        this.cols = cols
        this.rows = rows
    }

    override fun execute(byte: Int) {
        when (byte) {
            0x08 -> backspace()
            0x09 -> tab()
            0x0A, 0x0B, 0x0C -> lineFeed()
            0x0D -> buf().x = 0
            0x0E -> glevel = 1
            0x0F -> glevel = 0
        }
        preceding = 0
    }

    override fun csiDispatch(params: Params, intermediates: Int, ignore: Boolean, action: Char) {
        if (!ignore) csi(params, intermediates, action)
        preceding = 0
    }

    override fun escDispatch(intermediates: Int, ignore: Boolean, byte: Int) {
        if (!ignore) esc(intermediates, byte)
        preceding = 0
    }

    override fun oscDispatch(params: List<ByteArray>, bellTerminated: Boolean) {
        val kind = params.firstOrNull()
        if (kind != null && kind.size == 1 && (kind[0] == '0'.code.toByte() || kind[0] == '2'.code.toByte())) {
            title = params.drop(1).joinToString(";") { it.decodeToString() }
        }
        preceding = 0
    }

    override fun unhook() {
        preceding = 0
    }
}
