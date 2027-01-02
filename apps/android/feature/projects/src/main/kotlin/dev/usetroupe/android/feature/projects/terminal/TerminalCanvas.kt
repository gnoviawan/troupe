package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.vt.Cell
import dev.usetroupe.android.core.terminal.vt.Cursor
import dev.usetroupe.android.core.terminal.vt.CursorShape
import dev.usetroupe.android.core.terminal.vt.Flags
import dev.usetroupe.android.core.terminal.vt.Style
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/** Terminal line height over text size, as the mockup's 13/20 reading mode. */
private const val LINE_HEIGHT = 1.5f

/** Enough cached layouts for every run on a full screen, so a scroll or redraw re-measures nothing. */
private const val TEXT_CACHE = 2048

/** Measured once per size: a long run of one glyph gives the advance without rounding error. */
private const val MEASURE_SAMPLE = "0000000000000000000000000000000000000000"

/** One cell of the terminal font at one size, in px. */
internal data class CellMetrics(val width: Float, val height: Float)

/** The four faces a terminal draws with at one size. Ligatures stay off so every glyph keeps its cell. */
internal class TerminalFaces(fontSize: TextUnit) {
    val regular: TextStyle = TextStyle(
        fontFamily = PaperMonoFamily,
        fontSize = fontSize,
        lineHeight = fontSize * LINE_HEIGHT,
        fontFeatureSettings = "liga 0, calt 0",
        platformStyle = PlatformTextStyle(includeFontPadding = false),
        lineHeightStyle = LineHeightStyle(alignment = LineHeightStyle.Alignment.Center, trim = LineHeightStyle.Trim.None),
    )
    private val bold = regular.copy(fontWeight = FontWeight.Bold)
    private val italic = regular.copy(fontStyle = FontStyle.Italic)
    private val boldItalic = bold.copy(fontStyle = FontStyle.Italic)

    fun pick(flags: Flags): TextStyle {
        val b = Flags.BOLD in flags
        val i = Flags.ITALIC in flags
        return when {
            b && i -> boldItalic
            b -> bold
            i -> italic
            else -> regular
        }
    }
}

/**
 * Draws terminal rows on a canvas. The cell box is measured once per text size; a row draws its
 * backgrounds as runs of rects, then its text as runs: a maximal run of single-width ASCII cells
 * in one style is one layout at its first column, and any other glyph (wide, or from a fallback
 * font) is laid out alone at its own column, so it cannot push the rest of the row sideways.
 * Layouts come from the measurer's cache, keyed by text and face only, so rows that only moved
 * (a scroll, a flood) re-measure nothing.
 */
@Stable
internal class TerminalRenderer(
    private val measurer: TextMeasurer,
    private val faces: TerminalFaces,
    val cell: CellMetrics,
) {
    private val scratch = StringBuilder(256)

    /** The columns and rows that fit in [size]; at least 2 x 1, as the emulator needs. */
    fun grid(size: IntSize): Pair<Int, Int> {
        if (cell.width <= 0f || cell.height <= 0f) return 2 to 1
        val cols = floor(size.width / cell.width).toInt().coerceAtLeast(2)
        val rows = floor(size.height / cell.height).toInt().coerceAtLeast(1)
        return cols to rows
    }

    /** The cell under [offset], in drawn-row coordinates. */
    fun cellAt(offset: Offset): CellPos = CellPos(
        row = floor(offset.y / cell.height).toInt().coerceAtLeast(0),
        col = floor(offset.x / cell.width).toInt().coerceAtLeast(0),
    )

    /** How many of [lines] a canvas [heightPx] tall shows, counting a part-shown last row. */
    fun visibleRows(lines: List<ScreenLine>, heightPx: Float): Int =
        if (cell.height <= 0f) 0 else min(lines.size, ceil(heightPx / cell.height).toInt())

    fun DrawScope.drawTerminal(
        lines: List<ScreenLine>,
        cursor: Cursor?,
        selection: TerminalSelection?,
        palette: TerminalPalette,
        selectionFill: Color,
    ) {
        val cw = cell.width
        val ch = cell.height
        if (cw <= 0f || ch <= 0f) return
        val rowCount = visibleRows(lines, size.height)
        for (r in 0 until rowCount) drawBackgrounds(lines[r].cells, r * ch, palette)
        if (selection != null) {
            for (r in max(selection.start.row, 0)..min(selection.end.row, rowCount - 1)) {
                val range = selection.columnsOn(r, lines[r].cells.size) ?: continue
                drawRect(selectionFill, Offset(range.first * cw, r * ch), Size((range.last - range.first + 1) * cw, ch))
            }
        }
        for (r in 0 until rowCount) drawRowText(lines[r].cells, r * ch, palette)
        if (cursor != null && cursor.visible && cursor.row in 0 until rowCount) {
            drawCursor(lines[cursor.row].cells, cursor, cursor.row * ch, palette)
        }
    }

    private fun DrawScope.drawBackgrounds(cells: List<Cell>, y: Float, palette: TerminalPalette) {
        var c = 0
        while (c < cells.size) {
            val style = cells[c].style
            val fill = palette.bg(style)
            var end = c + 1
            while (end < cells.size) {
                val next = cells[end].style
                if (next !== style && palette.bg(next) != fill) break
                end++
            }
            if (fill.alpha > 0f) drawRect(fill, Offset(c * cell.width, y), Size((end - c) * cell.width, cell.height))
            c = end
        }
    }

    private fun DrawScope.drawRowText(cells: List<Cell>, y: Float, palette: TerminalPalette) {
        var c = 0
        while (c < cells.size) {
            val first = cells[c]
            if (first.width == 0) {
                c++
                continue
            }
            if (!first.isRunCell()) {
                if (first.text.isNotBlank()) drawCellText(first.text, c, first.width, y, first.style, palette)
                c++
                continue
            }
            val style = first.style
            val start = c
            scratch.setLength(0)
            while (c < cells.size) {
                val next = cells[c]
                if (!next.isRunCell() || (next.style !== style && next.style != style)) break
                scratch.append(if (next.text.isEmpty()) ' ' else next.text[0])
                c++
            }
            var to = scratch.length
            while (to > 0 && scratch[to - 1] == ' ') to--
            var from = 0
            while (from < to && scratch[from] == ' ') from++
            if (from < to) drawCellText(scratch.substring(from, to), start + from, to - from, y, style, palette)
        }
    }

    private fun DrawScope.drawCellText(text: String, col: Int, span: Int, y: Float, style: Style, palette: TerminalPalette) {
        val flags = style.flags
        if (Flags.INVISIBLE in flags) return
        val color = palette.fg(style)
        val x = col * cell.width
        val layout = measurer.measure(text, faces.pick(flags), softWrap = false, maxLines = 1)
        drawText(layout, color = color, topLeft = Offset(x, y))
        val stroke = max(1f, 1.dp.toPx())
        if (Flags.UNDERLINE in flags) {
            drawRect(color, Offset(x, y + cell.height - stroke * 2f), Size(span * cell.width, stroke))
        }
        if (Flags.STRIKE in flags) {
            drawRect(color, Offset(x, y + (cell.height - stroke) / 2f), Size(span * cell.width, stroke))
        }
    }

    private fun DrawScope.drawCursor(cells: List<Cell>, cursor: Cursor, y: Float, palette: TerminalPalette) {
        var col = if (cells.isEmpty()) cursor.col else cursor.col.coerceIn(0, cells.size - 1)
        while (col > 0 && cells.getOrNull(col)?.width == 0) col--
        val under = cells.getOrNull(col)
        val span = if (under?.width == 2) 2 else 1
        val x = col * cell.width
        val stroke = max(1f, 2.dp.toPx())
        when (cursor.shape ?: CursorShape.Block) {
            CursorShape.Block -> {
                drawRect(palette.foreground, Offset(x, y), Size(span * cell.width, cell.height))
                if (under != null && under.text.isNotBlank()) {
                    val layout = measurer.measure(under.text, faces.pick(under.style.flags), softWrap = false, maxLines = 1)
                    drawText(layout, color = palette.background, topLeft = Offset(x, y))
                }
            }
            CursorShape.Bar -> drawRect(palette.foreground, Offset(x, y), Size(stroke, cell.height))
            CursorShape.Underline -> drawRect(palette.foreground, Offset(x, y + cell.height - stroke), Size(span * cell.width, stroke))
        }
    }
}

/** A single-width cell that can join a run: blank, or one printable ASCII character. */
private fun Cell.isRunCell(): Boolean =
    width == 1 && (text.isEmpty() || (text.length == 1 && text[0].code in 0x20..0x7E))

internal fun measureCell(measurer: TextMeasurer, faces: TerminalFaces): CellMetrics {
    val layout = measurer.measure(MEASURE_SAMPLE, faces.regular, softWrap = false, maxLines = 1)
    val width = (layout.getLineRight(0) - layout.getLineLeft(0)) / MEASURE_SAMPLE.length
    return CellMetrics(width = width, height = layout.size.height.toFloat())
}

/** The renderer for [fontSize] sp, rebuilt only when the size or the screen density changes. */
@Composable
internal fun rememberTerminalRenderer(fontSize: Int): TerminalRenderer {
    val measurer = rememberTextMeasurer(cacheSize = TEXT_CACHE)
    return remember(measurer, fontSize) {
        val faces = TerminalFaces(fontSize.sp)
        TerminalRenderer(measurer, faces, measureCell(measurer, faces))
    }
}

/**
 * The drawn rows. TalkBack and the E2E flows read it as [TerminalLabels.TERMINAL_OUTPUT] with the
 * visible rows' text joined by line breaks.
 */
@Composable
internal fun TerminalCanvas(
    lines: List<ScreenLine>,
    cursor: Cursor?,
    selection: TerminalSelection?,
    palette: TerminalPalette,
    renderer: TerminalRenderer,
    selectionFill: Color,
    heightPx: Int,
    modifier: Modifier = Modifier,
) {
    val visible = if (heightPx > 0) renderer.visibleRows(lines, heightPx.toFloat()) else lines.size
    Spacer(
        modifier
            .semantics {
                contentDescription = TerminalLabels.TERMINAL_OUTPUT
                text = AnnotatedString(outputText(lines, visible))
            }
            .clipToBounds()
            .drawBehind { with(renderer) { drawTerminal(lines, cursor, selection, palette, selectionFill) } },
    )
}

/** The text the output node reports: the first [count] rows, each as `ScreenLine.text`. */
internal fun outputText(lines: List<ScreenLine>, count: Int): String =
    lines.subList(0, count.coerceIn(0, lines.size)).joinToString("\n") { it.text }

/** A row preview (`e-terminals` card): its text with each run's colour, trailing blanks dropped. */
internal fun ScreenLine.annotated(palette: TerminalPalette): AnnotatedString = buildAnnotatedString {
    val last = cells.indexOfLast { it.width != 0 && it.text.isNotBlank() }
    var c = 0
    while (c <= last) {
        val style = cells[c].style
        val runStart = length
        while (c <= last && cells[c].style == style) {
            val cell = cells[c]
            when {
                cell.width == 0 -> Unit
                cell.text.isEmpty() || Flags.INVISIBLE in style.flags -> append(' ')
                else -> append(cell.text)
            }
            c++
        }
        addStyle(
            SpanStyle(color = palette.fg(style), fontWeight = if (Flags.BOLD in style.flags) FontWeight.SemiBold else null),
            runStart,
            length,
        )
    }
}
