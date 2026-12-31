package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import kotlin.math.roundToInt

/*
 * Rows and grids. A program is written for a page of any width, so both break into more lines
 * rather than squeeze a child under its longest word or push the card past the screen.
 */

/** How one child shares its line. */
@Immutable
internal data class FlexChild(
    /** Its part of the room left over; 0 keeps its width. */
    val grow: Float = 0f,
    /** Whether it gives way when the line is too long. */
    val shrinks: Boolean = false,
    /** The width it starts from, or null for its content's. */
    val basis: CardLength? = null,
    /** Whether its content can tell its size before it is measured. */
    val knowsSize: Boolean = true,
)

/** One child in px: where it starts from and the narrowest it goes. */
internal class FlexItem(val basis: Int, val least: Int, val grow: Float = 0f, val shrinks: Boolean = false)

/** The items of each line. With [wraps] a line takes what fits at its basis, without what fits at its least. */
internal fun flexLines(items: List<FlexItem>, room: Int, gap: Int, wraps: Boolean): List<IntRange> {
    val lines = ArrayList<IntRange>()
    var from = 0
    var used = 0
    items.forEachIndexed { n, item ->
        val wants = (if (wraps) maxOf(item.basis, item.least) else item.least).coerceAtMost(room)
        if (n > from && used + gap + wants > room) {
            lines += from until n
            from = n
            used = 0
        }
        used += wants + if (n > from) gap else 0
    }
    if (from < items.size) lines += from until items.size
    return lines
}

/** The widths of one line's [items] in [room], without the gaps: what is over or short is shared out, and none goes under its least. */
internal fun flexWidths(items: List<FlexItem>, room: Int): IntArray {
    val widths = IntArray(items.size) { items[it].basis }
    val held = BooleanArray(items.size)
    do {
        val open = items.indices.filterNot { held[it] }
        val free = room - items.indices.sumOf { if (held[it]) widths[it] else items[it].basis }
        val weights = open.map { n -> if (free >= 0) items[n].grow.toDouble() else if (items[n].shrinks) items[n].basis.toDouble() else 0.0 }
        val all = weights.sum()
        var before = 0.0
        var given = 0
        open.forEachIndexed { at, n ->
            before += weights[at]
            val upTo = if (all > 0) (free * (before / all)).roundToInt() else 0
            widths[n] = items[n].basis + upTo - given
            given = upTo
        }
        val under = open.filter { widths[it] < items[it].least }
        under.forEach {
            widths[it] = items[it].least
            held[it] = true
        }
    } while (under.isNotEmpty())
    return IntArray(items.size) { widths[it].coerceIn(0, room.coerceAtLeast(0)) }
}

/** The most columns up to [columns] whose cells are at least [least] wide in [room]. */
internal fun gridColumns(columns: Int, least: Int, gap: Int, room: Int): Int =
    (columns downTo 2).firstOrNull { (room - gap * (it - 1)) / it >= least } ?: 1

internal enum class Across { Start, Center, End, Between }

internal enum class Beside { Start, Center, End, Stretch }

internal fun across(word: String): Across = when (word) {
    "center" -> Across.Center
    "end" -> Across.End
    "between" -> Across.Between
    else -> Across.Start
}

internal fun beside(word: String, default: Beside): Beside = when (word) {
    "start" -> Beside.Start
    "center" -> Beside.Center
    "end" -> Beside.End
    "stretch" -> Beside.Stretch
    else -> default
}

/** [children] in lines of [flex] items. [draw] draws the child at an index and fills the width it is given. */
@Composable
internal fun CardFlex(
    flex: List<FlexChild>,
    gap: Dp,
    justify: Across,
    align: Beside,
    wraps: Boolean,
    modifier: Modifier = Modifier,
    draw: @Composable (index: Int) -> Unit,
) {
    val policy = remember(flex, gap, justify, align, wraps) {
        LinesPolicy(gap, justify, align, flex.all { it.knowsSize }) { children, room, spacing ->
            val items = children.mapIndexed { n, child -> item(child, flex[n], room) }
            flexLines(items, room, spacing, wraps).map { line ->
                Line(line, flexWidths(items.subList(line.first, line.last + 1), room - spacing * line.count().minus(1)))
            }
        }
    }
    Cells(flex.size, modifier, policy, draw)
}

private fun Density.item(child: IntrinsicMeasurable, flex: FlexChild, room: Int): FlexItem {
    val least = if (flex.knowsSize) child.minIntrinsicWidth(Constraints.Infinity) else WIDE_LEAST.roundToPx()
    val basis = when (val basis = flex.basis) {
        is CardLength.Fixed -> basis.size.roundToPx()
        is CardLength.Share -> (room * basis.part).roundToInt()
        null -> if (flex.knowsSize) child.maxIntrinsicWidth(Constraints.Infinity) else WIDE.roundToPx()
    }
    return FlexItem(basis, if (flex.shrinks || flex.grow > 0) least else basis, flex.grow, flex.shrinks)
}

/** The width a control or a card starts from in a row, and the narrowest one is that cannot say. */
internal val WIDE = 120.dp
private val WIDE_LEAST = 96.dp

/** Equal cells, up to [columns] in a line. The last line's cells share the whole of it. */
@Composable
internal fun CardCells(
    count: Int,
    columns: Int,
    least: Dp,
    gap: Dp,
    knowSizes: Boolean,
    modifier: Modifier = Modifier,
    draw: @Composable (index: Int) -> Unit,
) {
    val policy = remember(columns, least, gap, knowSizes) {
        LinesPolicy(gap, Across.Start, Beside.Stretch, knowSizes) { children, room, spacing ->
            val narrowest = if (knowSizes) children.maxOfOrNull { it.minIntrinsicWidth(Constraints.Infinity) } ?: 0 else 0
            val inLine = gridColumns(columns, maxOf(least.roundToPx(), narrowest), spacing, room)
            children.indices.chunked(inLine).map { line ->
                Line(line.first()..line.last(), flexWidths(line.map { FlexItem(0, 0, grow = 1f) }, room - spacing * (line.size - 1)))
            }
        }
    }
    Cells(count, modifier, policy, draw)
}

@Composable
private fun Cells(count: Int, modifier: Modifier, policy: MeasurePolicy, draw: @Composable (index: Int) -> Unit) {
    Layout(
        content = { repeat(count) { n -> key(n) { Box(propagateMinConstraints = true) { draw(n) } } } },
        modifier = modifier,
        measurePolicy = policy,
    )
}

private class Line(val items: IntRange, val widths: IntArray)

private class LinesPolicy(
    val gap: Dp,
    val justify: Across,
    val align: Beside,
    val knowSizes: Boolean,
    val split: Density.(children: List<IntrinsicMeasurable>, room: Int, gap: Int) -> List<Line>,
) : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val spacing = gap.roundToPx()
        val room = if (constraints.hasBoundedWidth) constraints.maxWidth else natural(measurables)
        val lines = split(measurables, room, spacing)
        val placed = lines.map { line ->
            // A child is measured once, so its line's height has to be known before.
            val tall = if (align == Beside.Stretch && knowSizes && line.items.count() > 1) height(measurables, line) else 0
            line.items.mapIndexed { n, item ->
                measurables[item].measure(Constraints(line.widths[n], line.widths[n], tall, Constraints.Infinity))
            }
        }
        val heights = placed.map { line -> line.maxOfOrNull { it.height } ?: 0 }
        val taken = placed.maxOfOrNull { line -> line.sumOf { it.width } + spacing * (line.size - 1) } ?: 0
        val fills = justify != Across.Start && constraints.hasBoundedWidth
        val width = (if (fills) room else taken).coerceIn(constraints.minWidth, maxOf(constraints.minWidth, room))
        val all = heights.sum() + spacing * (heights.size - 1).coerceAtLeast(0)
        return layout(width, constraints.constrainHeightTo(all)) {
            var y = 0
            placed.forEachIndexed { n, line ->
                val free = (width - line.sumOf { it.width } - spacing * (line.size - 1)).coerceAtLeast(0)
                var x = when (justify) {
                    Across.Center -> free / 2
                    Across.End -> free
                    else -> 0
                }
                val between = if (justify == Across.Between && line.size > 1) free / (line.size - 1) else 0
                line.forEach { child ->
                    val down = when (align) {
                        Beside.Center -> (heights[n] - child.height) / 2
                        Beside.End -> heights[n] - child.height
                        else -> 0
                    }
                    child.placeRelative(x, y + down)
                    x += child.width + spacing + between
                }
                y += heights[n] + spacing
            }
        }
    }

    private fun Constraints.constrainHeightTo(height: Int): Int = height.coerceAtLeast(minHeight)

    private fun height(children: List<IntrinsicMeasurable>, line: Line): Int =
        line.items.withIndex().maxOf { (n, item) -> children[item].minIntrinsicHeight(line.widths[n]) }

    private fun Density.natural(children: List<IntrinsicMeasurable>): Int =
        children.sumOf { if (knowSizes) it.maxIntrinsicWidth(Constraints.Infinity) else WIDE.roundToPx() } +
            gap.roundToPx() * (children.size - 1).coerceAtLeast(0)

    // Each asks a child once or twice, never through measure, which would double with every level of nesting.
    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int =
        if (knowSizes) measurables.maxOfOrNull { it.minIntrinsicWidth(Constraints.Infinity) } ?: 0 else WIDE_LEAST.roundToPx()

    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = natural(measurables)

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int): Int = tall(measurables, width)

    override fun IntrinsicMeasureScope.maxIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int): Int = tall(measurables, width)

    private fun Density.tall(children: List<IntrinsicMeasurable>, width: Int): Int {
        if (!knowSizes) return 0
        val spacing = gap.roundToPx()
        val lines = split(children, if (width == Constraints.Infinity) natural(children) else width, spacing)
        return lines.sumOf { height(children, it) } + spacing * (lines.size - 1).coerceAtLeast(0)
    }
}

/** Components that take a share of their row rather than their content's width. */
private val Wide = setOf(
    "Card", "Grid", "Chart", "Table", "Slider", "SegmentedControl", "Input", "TextArea", "Select", "DatePicker", "RadioGroup", "Timer",
    "Image", "YouTube", "Flashcard", "Carousel", "Code", "Form", "Svg", "HtmlView", "Markdown", "Quote", "List",
)

internal fun isWide(value: CardValue, depth: Int = 0): Boolean = value is CardElement && when (value.name) {
    in Wide -> true
    "Math" -> !value.on("inline")
    "Col", "Row", "Box" -> depth < 3 && value.children.any { isWide(it, depth + 1) }
    else -> false
}

/** Components that lay their content out only once they are measured, or that this app does not draw yet. */
private val Unsized = setOf("Table", "Markdown", "Quote", "Chart", "Svg", "Math", "HtmlView")

/** Whether [value] can be asked for its size: nothing in it draws a table or a figure. */
internal fun knowsSize(value: CardValue): Boolean = when (value) {
    is CardElement -> value.name !in Unsized && value.props.values.all(::knowsSize)
    is CardValue.Items -> value.items.all(::knowsSize)
    is CardValue.Text -> '|' !in value.value || '\n' !in value.value
    else -> true
}

/** How [child] shares a row, as Rune's flex rules have it. */
internal fun flexOf(child: CardValue): FlexChild {
    val sized = knowsSize(child)
    val element = child as? CardElement ?: return FlexChild(shrinks = true, knowsSize = sized)
    val width = element.length("width").takeIf { element.name == "Box" }
    val share = element.number("flex")?.toFloat()?.takeIf { element.name == "Box" && it > 0 }
    return when {
        element.name == "Spacer" -> FlexChild(grow = 1f, basis = CardLength.Fixed(0.dp))
        share != null -> FlexChild(grow = share, shrinks = true, basis = CardLength.Fixed(0.dp), knowsSize = sized)
        element.name != "Link" && element.name != "Popover" && hugs(element) -> FlexChild(knowsSize = sized)
        width != null -> FlexChild(shrinks = true, basis = width, knowsSize = sized)
        isWide(element) || !sized -> FlexChild(grow = 1f, shrinks = true, basis = CardLength.Fixed(WIDE), knowsSize = sized)
        else -> FlexChild(shrinks = true, knowsSize = sized)
    }
}
