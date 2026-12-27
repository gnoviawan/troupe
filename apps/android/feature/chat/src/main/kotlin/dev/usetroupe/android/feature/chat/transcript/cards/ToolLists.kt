package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownTableView
import dev.usetroupe.android.feature.chat.transcript.markdown.MdAlign
import dev.usetroupe.android.feature.chat.transcript.markdown.MdTable
import dev.usetroupe.android.feature.chat.transcript.markdown.MdText

/** Lists and tables of the tool list. */
internal val ToolLists: Map<String, CardDrawing> = drawings {
    draw("List") { Entries(it) }
    draw("ListItem") { Entry(it) }
    draw("Table") { Table(it) }
}

/** A marker short enough to sit in a disc: a step's number or letter. */
private fun isStep(marker: String): Boolean = marker.length in 1..2 && marker.all { it in '0'..'9' || it in 'a'..'z' || it in 'A'..'Z' }

private fun marker(item: CardValue): String = if (item is CardElement && item.name == "ListItem") item.text("marker") else ""

/** `List`: a marker beside each entry, and with `timeline` a line that joins them. */
@Composable
private fun CardScope.Entries(element: CardElement) {
    val items = element.items("items").withIndex().filter { it.value !is CardValue.Null }
    val kind = element.text("marker")
    val timeline = element.on("timeline")
    // A time or a range of days needs a column of words; the rest fit a disc's width.
    val wide = items.any { (_, item) -> marker(item).let { it.length > 2 && !hasIcon(it) } }
    val hidden = kind == "none" && !timeline && items.all { marker(it.value).isEmpty() }
    Column(
        Modifier.fillMaxWidth().semantics { collectionInfo = CollectionInfo(rowCount = items.size, columnCount = 1) },
        verticalArrangement = Arrangement.spacedBy(if (timeline) 0.dp else 8.dp),
    ) {
        items.forEachIndexed { at, (n, item) ->
            key(n) {
                val last = at == items.lastIndex
                if (hidden) {
                    CardScope(face, "$place.$n", form).Entry(item)
                } else {
                    MarkedLine(
                        joined = timeline && !last,
                        mark = { Marker(marker(item), kind, n + 1, timeline, wide) },
                    ) {
                        Box(Modifier.fillMaxWidth().padding(bottom = if (timeline && !last) 16.dp else 0.dp)) {
                            CardScope(face, "$place.$n", form).Entry(item)
                        }
                    }
                }
            }
        }
    }
}

/**
 * The height of a line of body text at the reader's font size: what a mark beside it is centred in.
 * Text keeps the ratio of its line to its size, where a large `sp` alone grows less.
 */
@Composable
internal fun lineHeight(): Dp {
    val body = TroupeTheme.typography.body
    return with(LocalDensity.current) { body.fontSize.toDp() } * (body.lineHeight.value / body.fontSize.value)
}

/** [mark] in a lane beside [body], and when [joined] a line from under it to the entry below. */
@Composable
private fun MarkedLine(joined: Boolean, mark: @Composable () -> Unit, body: @Composable () -> Unit) {
    val line = TroupeTheme.colors.border
    val lane = lineHeight()
    Row(
        Modifier.fillMaxWidth().drawBehind {
            if (joined) drawLine(line, Offset(lane.toPx() / 2, (lane + 2.dp).toPx()), Offset(lane.toPx() / 2, size.height), TroupeHairline.Regular.toPx())
        },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.widthIn(min = lane, max = maxOf(lane, 96.dp))) { mark() }
        Box(Modifier.weight(1f)) { body() }
    }
}

@Composable
private fun Marker(own: String, kind: String, number: Int, timeline: Boolean, wide: Boolean) {
    val colors = TroupeTheme.colors
    val quiet = cardInk().quiet
    val words = TroupeTheme.typography.caption.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES)
    val step = own.ifEmpty { if (kind == "number") "$number" else "" }
    val line = lineHeight()
    when {
        step.isNotEmpty() && (own.isEmpty() || (!wide && isStep(own))) -> Box(
            Modifier
                .heightIn(min = line)
                .widthIn(min = line)
                .background(if (timeline || kind != "number") colors.muted else Color.Transparent, TroupeRadii.Full)
                .padding(horizontal = 2.dp),
            contentAlignment = Alignment.Center,
        ) {
            BasicText(step, style = words.copy(color = if (timeline) colors.foreground else quiet), softWrap = false)
        }
        own.length > 2 && hasIcon(own) -> Box(Modifier.size(line), contentAlignment = Alignment.Center) {
            Icon(cardIcon(own)!!, contentDescription = null, tint = quiet, modifier = Modifier.size(16.dp))
        }
        own.isNotEmpty() -> CardWords(own, words, quiet, Modifier.widthIn(min = if (wide) 56.dp else line))
        kind == "none" && !timeline -> Unit
        else -> Box(Modifier.size(line), contentAlignment = Alignment.Center) {
            Box(Modifier.size(5.dp).background(quiet, TroupeRadii.Full))
        }
    }
}

/** What an entry of a list says: a `ListItem`, any component, or words. */
@Composable
private fun CardScope.Entry(item: CardValue) {
    val type = TroupeTheme.typography
    val ink = cardInk()
    when {
        item !is CardElement -> CardProse(item.words(), type.body, ink.fore)
        item.name != "ListItem" -> Element(item)
        else -> Column(Modifier.fillMaxWidth()) {
            val described = item.text("description")
            val inner = item.children
            val rich = described.isNotEmpty() || inner.isNotEmpty()
            CardProse(item.text("title"), if (rich) type.button else type.body, ink.fore)
            if (described.isNotEmpty()) CardProse(described, type.body, ink.quiet)
            if (inner.isNotEmpty()) Lines(item, 8.dp, Modifier.padding(top = 6.dp))
        }
    }
}

/** How many rows a table draws (Rune's `MAX_ROWS`). */
internal const val MAX_ROWS = 300

/** `Table`, written row by row: as the reply's own tables, unless a cell holds a component to draw. */
@Composable
private fun CardScope.Table(element: CardElement) {
    val heads = element.items("columns").map { it.words() }
    if (heads.isEmpty()) return
    val rows = element.items("rows").map { (it as? CardValue.Items)?.items.orEmpty() }
    TableRows(heads, rows) { row, column -> Draw(rows[row].getOrNull(column), "$row.$column") }
}

/** [rows] under [heads]; [draw] draws a cell when some cell is a component. */
@Composable
internal fun TableRows(heads: List<String>, rows: List<List<CardValue>>, draw: @Composable (row: Int, column: Int) -> Unit) {
    val drawn = rows.any { row -> row.any { it is CardElement } }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (drawn) {
            DrawnTable(heads, rows.take(MAX_ROWS), draw)
        } else {
            MarkdownTableView(remember(heads, rows) { tableOf(heads, rows.take(MAX_ROWS)) })
        }
        if (rows.size > MAX_ROWS) {
            CardWords("The first $MAX_ROWS of ${rows.size} rows.", TroupeTheme.typography.caption, cardInk().quiet)
        }
    }
}

private fun numeric(rows: List<List<CardValue>>, column: Int): Boolean =
    rows.isNotEmpty() && rows.all { it.getOrNull(column) is CardValue.Num }

internal fun tableOf(heads: List<String>, rows: List<List<CardValue>>): MdTable {
    val cells = rows.map { row -> heads.indices.map { row.getOrNull(it)?.words().orEmpty() } }
    return MdTable(
        alignments = heads.indices.map { if (numeric(rows, it)) MdAlign.End else MdAlign.Start },
        header = heads.map { listOf(MdText(it)) },
        rows = cells.map { row -> row.map { listOf(MdText(it)) } },
        headerText = heads,
        rowText = cells,
    )
}

/** The widest a column of components starts from. */
private val WIDEST_COLUMN = 220.dp
private val NARROWEST_COLUMN = 56.dp
private val CELL = 8.dp

/** A table whose cells hold components. It scrolls sideways inside its card when it is wider. */
@Composable
private fun DrawnTable(heads: List<String>, rows: List<List<CardValue>>, draw: @Composable (row: Int, column: Int) -> Unit) {
    val colors = TroupeTheme.colors
    val ink = cardInk()
    val sized = remember(rows) { rows.all { row -> row.all(::knowsSize) } }
    val right = remember(heads, rows) { heads.indices.map { numeric(rows, it) } }
    val bottoms = remember { RowLines() }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val room = constraints.maxWidth
        Box(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
            Layout(
                content = {
                    heads.forEach { Box(Modifier.padding(CELL)) { CardWords(it, TroupeTheme.typography.button, ink.quiet) } }
                    rows.forEachIndexed { r, _ ->
                        heads.indices.forEach { c -> key(r, c) { Box(Modifier.padding(CELL)) { draw(r, c) } } }
                    }
                },
                modifier = Modifier
                    .semantics { collectionInfo = CollectionInfo(rows.size + 1, heads.size) }
                    .drawBehind {
                        val stroke = TroupeHairline.Thin.toPx()
                        bottoms.ys.dropLast(1).forEach { drawLine(colors.border, Offset(0f, it), Offset(size.width, it), stroke) }
                    },
            ) { cells, _ ->
                val widths = IntArray(heads.size) { c ->
                    val head = cells[c].maxIntrinsicWidth(Constraints.Infinity)
                    val most = if (sized) {
                        rows.indices.maxOfOrNull { r -> cells[(r + 1) * heads.size + c].maxIntrinsicWidth(Constraints.Infinity) } ?: 0
                    } else {
                        WIDEST_COLUMN.roundToPx()
                    }
                    maxOf(head, most).coerceIn(NARROWEST_COLUMN.roundToPx(), WIDEST_COLUMN.roundToPx())
                }
                val short = room - widths.sum()
                if (short > 0) widths.indices.forEach { widths[it] += short * (it + 1) / widths.size - short * it / widths.size }
                val placed = cells.mapIndexed { n, cell -> cell.measure(Constraints(maxWidth = widths[n % heads.size])) }.chunked(heads.size)
                val heights = placed.map { row -> row.maxOf { it.height } }
                bottoms.ys = heights.runningReduce(Int::plus).map(Int::toFloat)
                layout(widths.sum(), heights.sum()) {
                    var y = 0
                    placed.forEachIndexed { r, row ->
                        var x = 0
                        row.forEachIndexed { c, cell ->
                            cell.placeRelative(if (right[c]) x + widths[c] - cell.width else x, y + (heights[r] - cell.height) / 2)
                            x += widths[c]
                        }
                        y += heights[r]
                    }
                }
            }
        }
    }
}

private class RowLines {
    var ys: List<Float> = emptyList()
}
