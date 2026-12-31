package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** What stands under a plot. */
internal sealed interface Under {
    /** Names of equal places, each under the middle of its own. */
    data class Names(val names: List<String>) : Under

    /** The numbers of a second axis. */
    data class Numbers(val scale: Scale) : Under
}

/** The words of an axis. */
@Composable
internal fun axisStyle(): TextStyle = TroupeTheme.typography.numeric.copy(lineHeight = 18.sp)

/**
 * A plot between its axes: the numbers of [up] beside it and what is [under] it. [marks] draws in the
 * plot alone. Where the reader picked a place, [readOut] stands beside [pickedAt], a share of the
 * width, over the plot, so nothing around the chart moves.
 */
@Composable
internal fun Axes(
    up: Scale,
    under: Under,
    height: Dp,
    onTap: (at: Offset, plot: Size) -> Unit,
    onDrag: (at: Offset, plot: Size) -> Unit,
    modifier: Modifier = Modifier,
    pickedAt: Float? = null,
    readOut: @Composable () -> Unit = {},
    marks: DrawScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val ink = cardInk().quiet
    val (grid, zero) = colors.border to colors.mutedForeground.copy(alpha = 0.5f)
    val density = LocalDensity.current
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val style = axisStyle()
    val words = remember(up, under, height, density, measurer, style) { AxisWords(measurer, style, density, up, under, height) }
    val tap by rememberUpdatedState(onTap)
    val drag by rememberUpdatedState(onDrag)
    Layout(
        content = { if (pickedAt != null) readOut() },
        modifier = modifier
            .fillMaxWidth()
            .picksPoints(
                words,
                onTap = { at -> words.at(size.width).plot.let { tap(at - it.topLeft, it.size) } },
                onDrag = { at -> words.at(size.width).plot.let { drag(at - it.topLeft, it.size) } },
            )
            .drawBehind {
                val space = words.at(size.width.roundToInt())
                val line = 1.dp.toPx()
                inset(space.plot.left, space.plot.top, size.width - space.plot.right, size.height - space.plot.bottom) {
                    for (tick in up.ticks) {
                        val y = (1f - up.share(tick)) * size.height
                        drawLine(if (tick == 0.0) zero else grid, Offset(0f, y), Offset(size.width, y), line)
                    }
                    marks()
                }
                for (word in space.words) drawText(word.words, ink, word.at)
            },
        measurePolicy = AxesPolicy(words, pickedAt),
    )
}

/** One name of an axis and where it stands in the chart. */
private class AxisWord(val words: TextLayoutResult, val at: Offset)

/** A chart of one width: its plot, the words around it and its whole height. */
private class AxisSpace(val plot: Rect, val words: List<AxisWord>, val height: Int)

/** Measures the words of both axes and keeps them apart. A function of the width, so it holds the last. */
private class AxisWords(
    private val measurer: TextMeasurer,
    private val style: TextStyle,
    private val screen: Density,
    private val up: Scale,
    private val under: Under,
    private val height: Dp,
) {
    private var last: Pair<Int, AxisSpace>? = null

    fun at(width: Int): AxisSpace =
        last?.takeIf { it.first == width }?.second ?: with(screen) { space(width) }.also { last = width to it }

    private fun line(words: String): TextLayoutResult = measurer.measure(words, style, softWrap = false, maxLines = 1, density = screen)

    private fun Density.space(width: Int): AxisSpace {
        val numbers = up.ticks.map { line(chartText(it)) }
        val lane = numbers.maxOf { it.size.width } + 6.dp.toPx()
        val half = numbers.maxOf { it.size.height } / 2f
        val plot = Rect(Offset(lane, half), Size(max(width - lane, 1f), height.toPx()))
        val tall = up.ticks.mapIndexed { n, tick -> (up.share(tick) * plot.height).let { it - numbers[n].size.height / 2f..it + numbers[n].size.height / 2f } }
        // The numbers that stay are counted from zero, so that zero is one of them.
        val zero = up.ticks.indexOf(0.0).coerceAtLeast(0)
        val step = tickStep(tall, anchor = zero, gap = 0f)
        val beside = numbers.mapIndexedNotNull { n, number ->
            if ((n - zero) % step != 0) return@mapIndexedNotNull null
            AxisWord(number, Offset(lane - 6.dp.toPx() - number.size.width, plot.bottom - up.share(up.ticks[n]) * plot.height - number.size.height / 2f))
        }
        // Clear of the lowest number beside the plot, which reaches half its height below it.
        val top = plot.bottom + half - 3.dp.toPx()
        val below = when (under) {
            is Under.Names -> names(under.names, plot, top)
            is Under.Numbers -> numbers(under.scale, plot, top)
        }
        val bottom = max(plot.bottom + half, below.maxOfOrNull { it.at.y + it.words.size.height } ?: 0f)
        return AxisSpace(plot, beside + below, bottom.roundToInt())
    }

    private fun Density.names(names: List<String>, plot: Rect, top: Float): List<AxisWord> {
        if (names.all(String::isEmpty)) return emptyList()
        val band = plot.width / names.size
        val gap = 8.dp.toPx()
        // The widest is among the longest, and a long axis is not worth measuring whole.
        fun widest(all: List<String>) = all.sortedByDescending(String::length).take(4).maxOf { line(it).size.width }.toFloat()
        val longest = widest(names)
        val steps = nameSteps(names.size, band, longest, widest(names.flatMap { it.split(' ') }), gap)
        val room = floor(band * steps.every - gap).coerceAtLeast(1f)
        return namedPlaces(names.size, band, min(longest, room), steps.every, gap, from = -plot.left, to = plot.width).filter { names[it].isNotEmpty() }.map { n ->
            val words = measurer.measure(
                names[n],
                style.copy(textAlign = TextAlign.Center),
                overflow = TextOverflow.Ellipsis,
                softWrap = steps.wraps,
                maxLines = if (steps.wraps) 2 else 1,
                constraints = Constraints(maxWidth = room.toInt()),
                density = screen,
            )
            AxisWord(words, Offset(plot.left + nameLeft(n, band, words.size.width.toFloat(), from = -plot.left, to = plot.width), top))
        }
    }

    private fun Density.numbers(scale: Scale, plot: Rect, top: Float): List<AxisWord> {
        val words = scale.ticks.map { line(chartText(it)) }
        val lefts = scale.ticks.mapIndexed { n, tick ->
            (scale.share(tick) * plot.width - words[n].size.width / 2f).coerceIn(0f, max(plot.width - words[n].size.width, 0f))
        }
        val step = tickStep(lefts.mapIndexed { n, left -> left..left + words[n].size.width }, anchor = 0, gap = 8.dp.toPx())
        return words.indices.filter { it % step == 0 }.map { AxisWord(words[it], Offset(plot.left + lefts[it], top)) }
    }
}

/** The chart takes the width there is, and its height follows from the words around the plot. */
private class AxesPolicy(private val words: AxisWords, private val pickedAt: Float?) : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else NATURAL.roundToPx()
        val space = words.at(width)
        val shown = measurables.firstOrNull()?.measure(Constraints(maxWidth = width))
        return layout(width, space.height) {
            if (shown != null && pickedAt != null) {
                val at = space.plot.left + pickedAt * space.plot.width
                shown.place(besidePoint(at, width, shown.width, 12.dp.roundToPx()), space.plot.top.roundToInt())
            }
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = LEAST.roundToPx()

    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = NATURAL.roundToPx()

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int): Int = tall(width)

    override fun IntrinsicMeasureScope.maxIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int): Int = tall(width)

    private fun IntrinsicMeasureScope.tall(width: Int): Int =
        words.at(if (width == Constraints.Infinity) NATURAL.roundToPx() else width).height

    private companion object {
        val LEAST = 160.dp
        val NATURAL = 280.dp
    }
}

/** Where something [wide] stands in [width] so that the point [at] stays in sight, if there is room. */
internal fun besidePoint(at: Float, width: Int, wide: Int, gap: Int): Int {
    val after = (at + gap).roundToInt()
    val before = (at - gap).roundToInt() - wide
    return when {
        after + wide <= width -> after
        before >= 0 -> before
        else -> (at.roundToInt() - wide / 2).coerceIn(0, max(width - wide, 0))
    }
}
