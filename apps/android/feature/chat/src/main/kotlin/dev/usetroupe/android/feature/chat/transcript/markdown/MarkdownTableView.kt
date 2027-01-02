package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.transcript.media.CellPictures
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.lightboxItems
import dev.usetroupe.android.feature.chat.transcript.media.replyMediaItem

/**
 * A GFM table per v2 E2 (`table.t`): no frame, 14/20 cells with 8dp padding and a 0.5dp `border`
 * line under every row, the header in medium muted. Number columns ([numericColumns]) align to the
 * end in tabular figures. A table wider than the column scrolls sideways, and a tap opens it
 * fullscreen with the Copy and Download toolbar.
 */
@Composable
internal fun MarkdownTableView(table: MdTable, modifier: Modifier = Modifier) {
    val streaming = LocalProseStreaming.current
    val actions = LocalMarkdownActions.current
    val scroll = rememberScrollState()
    val overflows = scroll.maxValue > 0
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val min = maxWidth
        Box(
            Modifier
                .fillMaxWidth()
                .then(
                    if (overflows && !streaming) {
                        Modifier.clickable(role = Role.Button, onClickLabel = "View table fullscreen") { actions.onFullscreenTable(table) }
                    } else {
                        Modifier
                    },
                )
                .horizontalScroll(scroll)
                .semantics { contentDescription = "Markdown table" },
        ) {
            TableGrid(table, minWidth = min, cellPadding = PaddingValues(8.dp))
        }
    }
}

private val NUMERIC_CELL = Regex("""^[-+−]?[${'$'}€£¥]?\d[\d.,:\s]*\s?(?:%|[A-Za-zµ]{1,3})?$""")

/**
 * Columns whose body cells are all numbers, optionally with a short unit ("41.2 s", "212 KB",
 * "12%", "−3"); blank cells don't count against a column. v2 sets these `text-align: right` with
 * tabular figures (`table.t .n`).
 */
internal fun numericColumns(table: MdTable): Set<Int> {
    val columns = maxOf(table.headerText.size, table.rowText.maxOfOrNull { it.size } ?: 0)
    return (0 until columns).filterTo(HashSet()) { c ->
        val cells = table.rowText.mapNotNull { it.getOrNull(c)?.trim()?.takeIf(String::isNotEmpty) }
        cells.isNotEmpty() && cells.all { NUMERIC_CELL.matches(it) }
    }
}

/**
 * The toolbar group (`IconActionGroup dense`): Copy (Markdown, CSV, TSV), Download (CSV,
 * Markdown), then Fullscreen, or Exit fullscreen in the dialog. Fullscreen is off while streaming.
 */
@Composable
internal fun TableToolbar(
    table: MdTable,
    streaming: Boolean,
    fullscreen: Boolean,
    onExit: () -> Unit,
    onFullscreen: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    var menu by remember { mutableStateOf<TableMenu?>(null) }
    val button: Dp = if (fullscreen) 44.dp else 24.dp
    Row(
        Modifier
            .clip(TroupeRadii.MdShape)
            .background(colors.sidebarBackground.copy(alpha = 0.8f))
            .border(1.dp, colors.sidebarBackground, TroupeRadii.MdShape)
            .padding(horizontal = 4.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(if (fullscreen) 4.dp else 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box {
            IconAction(TroupeIcons.Copy, "Copy table", onClick = { menu = TableMenu.Copy }, size = button)
            if (menu == TableMenu.Copy) {
                TableMenuPopup(
                    below = button,
                    items = listOf(
                        MenuItem("Markdown", "Copy table as Markdown") { actions.onCopy(TableExport.markdown(table)) },
                        MenuItem("CSV", "Copy table as CSV") { actions.onCopy(TableExport.csv(table)) },
                        MenuItem("TSV", "Copy table as TSV") { actions.onCopy(TableExport.tsv(table)) },
                    ),
                    onDismiss = { menu = null },
                )
            }
        }
        actions.onDownload?.let { download ->
            Box {
                IconAction(TroupeIcons.Download, "Download table", onClick = { menu = TableMenu.Download }, size = button)
                if (menu == TableMenu.Download) {
                    TableMenuPopup(
                        below = button,
                        items = listOf(
                            MenuItem("CSV", "Download table as CSV") { download("table.csv", TableExport.csv(table)) },
                            MenuItem("Markdown", "Download table as Markdown") { download("table.md", TableExport.markdown(table)) },
                        ),
                        onDismiss = { menu = null },
                    )
                }
            }
        }
        if (fullscreen) {
            IconAction(TroupeIcons.X, "Exit fullscreen", onClick = onExit, size = button)
        } else {
            IconAction(TroupeIcons.Maximize2, "View fullscreen", onClick = onFullscreen, enabled = !streaming, size = button)
        }
    }
}

private enum class TableMenu { Copy, Download }

private class MenuItem(val label: String, val description: String, val onClick: () -> Unit)

/**
 * Streamdown's `TableCopyDropdown`: under the trigger, end-aligned, 120dp min, 6dp radius, 1dp
 * border, `background`, `shadow-lg`; items 12x8, 15px.
 */
@Composable
private fun TableMenuPopup(below: Dp, items: List<MenuItem>, onDismiss: () -> Unit) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    // `top-full mt-1`: 4dp under the trigger.
    val offsetY = with(LocalDensity.current) { (below + 4.dp).roundToPx() }
    Popup(
        alignment = Alignment.TopEnd,
        offset = IntOffset(0, offsetY),
        onDismissRequest = onDismiss,
        properties = PopupProperties(focusable = true),
    ) {
        Column(
            Modifier
                .widthIn(min = 120.dp)
                .troupeShadow(shadows.lg, TroupeRadii.MdShape, colors.background)
                .clip(TroupeRadii.MdShape)
                .border(1.dp, colors.border, TroupeRadii.MdShape),
        ) {
            items.forEach { item ->
                Text(
                    item.label,
                    style = TroupeTheme.typography.row,
                    color = colors.foreground,
                    modifier = Modifier
                        .widthIn(min = 120.dp)
                        .clickable(role = Role.Button, onClickLabel = item.description) {
                            item.onClick()
                            onDismiss()
                        }
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                )
            }
        }
    }
}

/**
 * The cell grid. Columns take their widest cell (no wrapping, `min-width: max-content`); when the
 * table is narrower than [minWidth] the extra width is shared in proportion to column widths, as a
 * `w-full` auto table does. 1dp `border` lines run under the header and between rows.
 */
@Composable
internal fun TableGrid(table: MdTable, minWidth: Dp, cellPadding: PaddingValues, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val columns = maxOf(table.header.size, table.rows.maxOfOrNull { it.size } ?: 0)
    val allRows: List<List<List<MdInline>>> = listOf(table.header) + table.rows
    val lines = remember { TableLines() }
    val numericCols = remember(table) { numericColumns(table) }
    val divider = colors.border
    val place = LocalMediaPlace.current
    val pictures = remember(table, place) {
        allRows.map { row -> row.map { cell -> cellPictures(cell).map { replyMediaItem(it.url, it.alt, place) } } }
    }
    val gallery = remember(pictures) { pictures.flatten().flatten() }
    Layout(
        modifier = modifier.drawBehind {
            val stroke = TroupeHairline.Thin.toPx()
            for (y in lines.rowBottoms) {
                drawLine(divider, Offset(0f, y - stroke / 2f), Offset(size.width, y - stroke / 2f), strokeWidth = stroke)
            }
        },
        content = {
            allRows.forEachIndexed { rowIndex, row ->
                for (col in 0 until columns) {
                    val cell = row.getOrNull(col) ?: emptyList()
                    val inlines = remember(cell) {
                        val words = cell.filterNot { it is MdImage && it.url.isNotBlank() }
                        if (words.size == cell.size) cell else trimmed(words)
                    }
                    val shown = pictures[rowIndex].getOrNull(col).orEmpty()
                    val header = rowIndex == 0
                    val prose = remember(inlines, colors, actions) { buildProse(inlines, colors, actions) }
                    val numeric = col in numericCols
                    val align = when (table.alignments.getOrNull(col) ?: MdAlign.Start) {
                        MdAlign.Start -> if (numeric) TextAlign.End else TextAlign.Start
                        MdAlign.Center -> TextAlign.Center
                        MdAlign.End -> TextAlign.End
                    }
                    Column(Modifier.padding(cellPadding), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (shown.isNotEmpty()) {
                            CellPictures(shown) { item ->
                                actions.onMedia(lightboxItems(gallery), lightboxItems(gallery.take(gallery.indexOfFirst { it === item })).size)
                            }
                        }
                        if (shown.isEmpty() || inlines.isNotEmpty()) ProseText(
                            prose,
                            TroupeTheme.typography.body.copy(
                                fontSize = 14.sp,
                                lineHeight = 20.sp,
                                fontWeight = if (header) FontWeight.Medium else FontWeight.Normal,
                                fontFeatureSettings = if (numeric) "tnum" else null,
                                textAlign = align,
                            ),
                            if (header) colors.mutedForeground else colors.foreground,
                            colors,
                            // The cell's full width, so an end or centre alignment has room to act.
                            modifier = Modifier.fillMaxWidth(),
                            softWrap = false,
                        )
                    }
                }
            }
        },
    ) { measurables, constraints ->
        val rowCount = allRows.size
        val loose = Constraints()
        val natural = IntArray(columns)
        val intrinsic = measurables.map { it.maxIntrinsicWidth(Constraints.Infinity) }
        for (r in 0 until rowCount) {
            for (c in 0 until columns) natural[c] = maxOf(natural[c], intrinsic[r * columns + c])
        }
        val widths = TableLayout.columnWidths(natural, minWidth.roundToPx())
        val placeables = measurables.mapIndexed { i, m ->
            val w = widths[i % columns]
            m.measure(loose.copy(minWidth = w, maxWidth = w))
        }
        val stroke = TroupeHairline.Thin.roundToPx().coerceAtLeast(1)
        val heights = IntArray(rowCount) { r -> (0 until columns).maxOfOrNull { c -> placeables[r * columns + c].height } ?: 0 }
        val bottoms = ArrayList<Float>(rowCount)
        var y = 0
        val tops = IntArray(rowCount)
        for (r in 0 until rowCount) {
            tops[r] = y
            y += heights[r] + stroke
            bottoms.add(y.toFloat())
        }
        lines.rowBottoms = bottoms
        val width = widths.sum().coerceAtLeast(constraints.minWidth)
        layout(width, y) {
            for (r in 0 until rowCount) {
                var x = 0
                for (c in 0 until columns) {
                    placeables[r * columns + c].place(x, tops[r])
                    x += widths[c]
                }
            }
        }
    }
}

/** Row boundaries from the last layout, read by the divider drawing. */
private class TableLines {
    var rowBottoms: List<Float> = emptyList()
}

/** Pure column sizing, tested on the JVM. */
internal object TableLayout {
    /** Columns at their natural width, stretched in proportion when the sum is under [minTotal]. */
    fun columnWidths(natural: IntArray, minTotal: Int): IntArray {
        val sum = natural.sum()
        if (sum >= minTotal || sum == 0 || natural.isEmpty()) return natural.copyOf()
        val extra = minTotal - sum
        val out = IntArray(natural.size)
        var given = 0
        for (i in natural.indices) {
            val add = if (i == natural.lastIndex) extra - given else (extra.toLong() * natural[i] / sum).toInt()
            out[i] = natural[i] + add
            given += add
        }
        return out
    }
}
