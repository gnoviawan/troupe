package dev.usetroupe.android.core.terminal.vt

import kotlin.jvm.JvmInline

/**
 * A cell's foreground or background colour as the program set it. The palette and the default
 * colours resolve at paint time, so a theme change recolours what is on screen.
 */
sealed interface Color {
    data object Default : Color

    /** An index into the 256-colour palette (0 to 15 are the theme's ANSI colours). */
    data class Indexed(val index: Int) : Color

    data class Rgb(val r: Int, val g: Int, val b: Int) : Color
}

/** SGR attributes, a bit each, in the order the xterm cell dumps list them. */
@JvmInline
value class Flags(val bits: Int) {
    operator fun contains(other: Flags): Boolean = bits and other.bits == other.bits

    internal fun with(other: Flags, on: Boolean): Flags =
        Flags(if (on) bits or other.bits else bits and other.bits.inv())

    companion object {
        val NONE = Flags(0)
        val BOLD = Flags(1)
        val DIM = Flags(1 shl 1)
        val ITALIC = Flags(1 shl 2)
        val UNDERLINE = Flags(1 shl 3)
        val BLINK = Flags(1 shl 4)
        val INVERSE = Flags(1 shl 5)
        val INVISIBLE = Flags(1 shl 6)
        val STRIKE = Flags(1 shl 7)
        val OVERLINE = Flags(1 shl 8)
    }
}

/** The underline's shape while [Flags.UNDERLINE] is set (`CSI 4:n m`). */
enum class Underline { Single, Double, Curly, Dotted, Dashed }

/** The colours and attributes a cell draws with. */
data class Style(
    val fg: Color = Color.Default,
    val bg: Color = Color.Default,
    val flags: Flags = Flags.NONE,
    val underline: Underline = Underline.Single,
) {
    /** What erased cells and new lines take: the current background only (xterm.js's `_eraseAttrData`). */
    internal fun erase(): Style = if (bg == Color.Default) DEFAULT else Style(bg = bg)

    companion object {
        val DEFAULT = Style()
    }
}

/**
 * One column of a row. A wide character takes its cell (width 2) and the next one, which holds
 * nothing and has width 0. [text] is the character and any combining marks drawn over it, empty
 * for a blank cell or a wide cell's right half.
 */
data class Cell(val text: String, val width: Int, val style: Style) {
    /**
     * Whether a base character was written (Rust's `ch != '\0'`). False for a blank or a spacer,
     * and for a blank cell that only gathered combining marks, whose [text] is not empty.
     */
    internal var hasContent: Boolean = text.isNotEmpty()
        private set

    internal constructor(text: String, width: Int, style: Style, hasContent: Boolean) : this(text, width, style) {
        this.hasContent = hasContent
    }

    companion object {
        val BLANK = Cell("", 1, Style.DEFAULT)
        internal val SPACER = Cell("", 0, Style.DEFAULT)

        internal fun blank(style: Style): Cell = if (style == Style.DEFAULT) BLANK else Cell("", 1, style)

        internal fun spacer(style: Style): Cell = if (style == Style.DEFAULT) SPACER else Cell("", 0, style)
    }
}

/** The most combining marks one cell keeps. */
internal const val MAX_MARKS: Int = 16

/** One row of a buffer, as xterm.js's `BufferLine` keeps it. */
class Line internal constructor(internal val slots: ArrayList<Cell>) {
    val cells: List<Cell> get() = slots

    /** The terminal wrapped the line above into this one. */
    var wrapped: Boolean = false
        internal set

    internal constructor(cols: Int, fill: Style) : this(filled(cols, Cell.blank(fill)))

    private fun width(col: Int): Int = slots.getOrNull(col)?.width ?: 1

    internal fun put(col: Int, ch: Int, width: Int, style: Style) {
        if (col in slots.indices) slots[col] = Cell(codePointString(ch), width, style)
    }

    internal fun putBlank(col: Int, style: Style) {
        if (col in slots.indices) slots[col] = Cell.blank(style)
    }

    internal fun putSpacer(col: Int, style: Style) {
        if (col in slots.indices) slots[col] = Cell.spacer(style)
    }

    /**
     * Adds a combining mark to the cell at [col]. A cell keeps at most [MAX_MARKS]; more would draw
     * nothing new, and copying an ever longer string made a run of marks cost quadratic time.
     */
    internal fun addMark(col: Int, mark: Int) {
        val c = slots.getOrNull(col) ?: return
        val marks = codePointCount(c.text) - (if (c.hasContent) 1 else 0)
        if (marks >= MAX_MARKS) return
        val text = StringBuilder(c.text).also { appendCodePoint(it, mark) }.toString()
        slots[col] = Cell(text, c.width, c.style, c.hasContent)
    }

    /** `BufferLine.insertCells`. */
    internal fun insertCells(pos0: Int, n: Int, fill: Style) {
        val len = slots.size
        if (len == 0) return
        val pos = pos0 % len
        if (pos > 0 && width(pos - 1) == 2) putBlank(pos - 1, fill)
        val blank = Cell.blank(fill)
        if (n < len - pos) {
            slots.subList(len - n, len).clear()
            slots.addAll(pos, List(n) { blank })
        } else {
            for (i in pos until len) slots[i] = blank
        }
        if (width(len - 1) == 2) putBlank(len - 1, fill)
    }

    /** `BufferLine.deleteCells`. */
    internal fun deleteCells(pos0: Int, n: Int, fill: Style) {
        val len = slots.size
        if (len == 0) return
        val pos = pos0 % len
        val blank = Cell.blank(fill)
        if (n < len - pos) {
            slots.subList(pos, pos + n).clear()
            repeat(n) { slots.add(blank) }
        } else {
            for (i in pos until len) slots[i] = blank
        }
        if (pos > 0 && width(pos - 1) == 2) putBlank(pos - 1, fill)
        if (width(pos) == 0 && !slots[pos].hasContent) putBlank(pos, fill)
    }

    /** `BufferLine.replaceCells`: blanks `start until end` and the halves of wide cells it cuts. */
    internal fun replaceCells(start: Int, end0: Int, fill: Style) {
        val len = slots.size
        if (start > 0 && width(start - 1) == 2) putBlank(start - 1, fill)
        if (end0 < len && end0 > 0 && width(end0 - 1) == 2) putBlank(end0, fill)
        val end = minOf(end0, len)
        val blank = Cell.blank(fill)
        for (i in start until end) slots[i] = blank
    }

    internal fun fill(cell: Cell) {
        for (i in slots.indices) slots[i] = cell
    }

    internal fun resize(cols: Int, fill: Style) {
        if (cols < slots.size) {
            slots.subList(cols, slots.size).clear()
        } else {
            val blank = Cell.blank(fill)
            while (slots.size < cols) slots.add(blank)
        }
    }

    private companion object {
        fun filled(cols: Int, cell: Cell): ArrayList<Cell> {
            val list = ArrayList<Cell>(cols)
            repeat(cols) { list.add(cell) }
            return list
        }
    }
}
