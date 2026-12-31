package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.vt.Cell

/** A cell on the drawn rows: [row] indexes `TerminalSessionUiState.lines`, [col] the row's cells. */
internal data class CellPos(val row: Int, val col: Int) : Comparable<CellPos> {
    override fun compareTo(other: CellPos): Int =
        if (row != other.row) row.compareTo(other.row) else col.compareTo(other.col)
}

/**
 * A selection on the drawn rows, from where the long-press began ([anchor]) to where the finger
 * is ([focus]); both ends are inclusive, in reading order once sorted.
 */
internal data class TerminalSelection(val anchor: CellPos, val focus: CellPos) {
    val start: CellPos get() = minOf(anchor, focus)
    val end: CellPos get() = maxOf(anchor, focus)

    /** The columns selected on [row], inclusive; null when the row is outside the selection. */
    fun columnsOn(row: Int, rowWidth: Int): IntRange? {
        val s = start
        val e = end
        if (row < s.row || row > e.row || rowWidth <= 0) return null
        val from = if (row == s.row) s.col else 0
        val to = if (row == e.row) e.col else rowWidth - 1
        return if (from > to) null else from.coerceIn(0, rowWidth - 1)..to.coerceIn(0, rowWidth - 1)
    }
}

/** xterm.js's default `wordSeparator`, plus tabs. */
private const val WORD_SEPARATORS = " \t()[]{}',\"`"

private fun Cell.isWordChar(): Boolean =
    width != 0 && text.isNotEmpty() && text.isNotBlank() && !(text.length == 1 && text[0] in WORD_SEPARATORS)

/** The column a wide glyph's spacer belongs to, so a selection never starts on half a glyph. */
private fun ScreenLine.glyphStart(col: Int): Int {
    var c = col.coerceIn(0, (cells.size - 1).coerceAtLeast(0))
    while (c > 0 && cells.getOrNull(c)?.width == 0) c--
    return c
}

/** A long-press at [pos]: the word under it, or the one cell when it is not part of a word. */
internal fun wordSelection(lines: List<ScreenLine>, pos: CellPos): TerminalSelection? {
    val line = lines.getOrNull(pos.row) ?: return null
    if (line.cells.isEmpty()) return null
    val col = line.glyphStart(pos.col)
    val cells = line.cells
    if (!cells[col].isWordChar()) return TerminalSelection(CellPos(pos.row, col), CellPos(pos.row, col))
    var from = col
    while (from > 0 && cells[line.glyphStart(from - 1)].isWordChar()) from = line.glyphStart(from - 1)
    var to = col
    while (to + 1 < cells.size && (cells[to + 1].isWordChar() || cells[to + 1].width == 0)) to++
    return TerminalSelection(CellPos(pos.row, from), CellPos(pos.row, to))
}

/** Select all: every drawn row, first cell to last. */
internal fun selectAll(lines: List<ScreenLine>): TerminalSelection? {
    if (lines.isEmpty()) return null
    val last = lines.lastIndex
    return TerminalSelection(CellPos(0, 0), CellPos(last, (lines[last].cells.size - 1).coerceAtLeast(0)))
}

/**
 * The selected text. A wide glyph is read once (its spacer adds nothing), a blank cell is a space,
 * and each row loses its trailing blanks. Rows join with a line break, except where the terminal
 * wrapped one line onto the next: that join adds nothing and keeps the row's last cell as is.
 */
internal fun selectionText(lines: List<ScreenLine>, selection: TerminalSelection): String {
    val s = selection.start
    val e = selection.end
    val out = StringBuilder()
    for (row in s.row..e.row) {
        val line = lines.getOrNull(row) ?: continue
        val range = selection.columnsOn(row, line.cells.size)
        val rowStart = out.length
        if (range != null) {
            val from = line.glyphStart(range.first)
            for (c in from..range.last) {
                val cell = line.cells[c]
                when {
                    cell.width == 0 -> Unit
                    cell.text.isEmpty() -> out.append(' ')
                    else -> out.append(cell.text)
                }
            }
        }
        val nextWraps = row < e.row && lines.getOrNull(row + 1)?.wrapped == true
        if (!nextWraps) {
            var end = out.length
            while (end > rowStart && out[end - 1] == ' ') end--
            out.setLength(end)
            if (row < e.row) out.append('\n')
        }
    }
    // Blank rows under the last text (an idle screen's bottom) copy as nothing.
    var length = out.length
    while (length > 0 && out[length - 1] == '\n') length--
    out.setLength(length)
    return out.toString()
}
