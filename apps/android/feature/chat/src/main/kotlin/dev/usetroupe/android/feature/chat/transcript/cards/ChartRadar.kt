package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Each place a spoke from zero to the largest value, each series a shape across them. */
@Composable
internal fun RadarPlot(chart: Chart.Radar) {
    val colors = TroupeTheme.colors
    val inks = seriesColors(colors)
    val ink = cardInk()
    val count = chart.places.size
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val density = LocalDensity.current
    val style = axisStyle()
    val room = remember(chart, measurer, density, style) { RadarRoom(measurer, style, density, chart.places) }
    val most = remember(chart) { chart.series.maxOf { one -> one.values.filter(Double::isFinite).maxOrNull() ?: 0.0 } }
    val words = remember(chart) { chartWords("Radar chart", chart.places, chart.series) }
    var picked by remember { mutableStateOf<Int?>(null) }
    val at = picked?.takeIf { it < count }
    val pick by rememberUpdatedState { spoke: Int, again: Boolean -> picked = if (again && spoke == at) null else spoke }

    fun spokeAt(point: Offset, width: Int): Int {
        val out = point - room.at(width).centre
        val turn = atan2(out.x, -out.y) / (2 * PI)
        return (((turn + 1.0) * count).roundToInt()) % count
    }

    Layout(
        content = {
            if (at != null) ReadOut(chart.places[at], chart.series.map { ReadLine(inks[it.ink], it.name, chartText(it.values[at])) })
        },
        modifier = Modifier
            .fillMaxWidth()
            .semantics { contentDescription = words }
            .picksPoints(room, onTap = { pick(spokeAt(it, size.width), true) }, onDrag = { pick(spokeAt(it, size.width), false) })
            .drawBehind {
                val space = room.at(size.width.roundToInt())
                val line = 1.dp.toPx()
                translate(space.centre.x, space.centre.y) {
                    for (part in 1..4) drawPath(closed(List(count) { onSpoke(it, count, space.reach * part / 4f) }), colors.border, style = Stroke(line))
                    for (n in 0 until count) {
                        drawLine(if (n == at) ink.quiet else colors.border, Offset.Zero, onSpoke(n, count, space.reach), line)
                    }
                    for (series in chart.series) {
                        val points = List(count) { n ->
                            val value = series.values[n].takeIf(Double::isFinite) ?: 0.0
                            onSpoke(n, count, space.reach * (max(value, 0.0) / most).toFloat())
                        }
                        drawPath(closed(points), inks[series.ink].copy(alpha = 0.16f))
                        drawPath(closed(points), inks[series.ink], style = Stroke(2.dp.toPx(), join = StrokeJoin.Round))
                        points.forEachIndexed { n, point -> drawCircle(inks[series.ink], (if (n == at) 5.dp else 3.dp).toPx(), point) }
                    }
                }
                space.names.forEachIndexed { n, name ->
                    drawText(space.words[n], if (n == at) ink.fore else ink.quiet, name.topLeft + space.centre)
                }
                space.key?.let { drawText(it, ink.quiet, Offset(0f, size.height - it.size.height)) }
            },
    ) { measurables, constraints ->
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else 280.dp.roundToPx()
        val space = room.at(width)
        val shown = measurables.firstOrNull()?.measure(Constraints(maxWidth = width))
        layout(width, space.height) {
            if (shown != null && at != null) {
                val spoke = space.centre.x + onSpoke(at, count, space.reach).x
                shown.place(besidePoint(spoke, width, shown.width, 12.dp.roundToPx()), 0)
            }
        }
    }
}

private fun closed(points: List<Offset>): Path = Path().apply {
    points.forEachIndexed { n, point -> if (n == 0) moveTo(point.x, point.y) else lineTo(point.x, point.y) }
    close()
}

/**
 * A radar of one width: its centre, how far its spokes reach, and the names around the centre. When
 * they leave the web no room, the spokes have numbers and [key] under them says whose they are.
 */
private class RadarSpace(
    val centre: Offset,
    val reach: Float,
    val words: List<TextLayoutResult>,
    val names: List<Rect>,
    val key: TextLayoutResult?,
    val height: Int,
)

/** Fits a radar and its names in a width. It holds the last one. */
private class RadarRoom(private val measurer: TextMeasurer, private val style: TextStyle, private val screen: Density, private val places: List<String>) {
    private var last: Pair<Int, RadarSpace>? = null

    fun at(width: Int): RadarSpace =
        last?.takeIf { it.first == width }?.second ?: with(screen) { space(width) }.also { last = width to it }

    private fun Density.space(width: Int): RadarSpace {
        val gap = 14.dp.toPx()
        val side = floor((width - gap) / 2f).coerceAtLeast(1f)
        // Two lines rather than a small web, but no line shorter than a word.
        val soft = min(width * 0.3f, 120.dp.toPx() * fontScale)
        val whole = places.mapIndexed { n, name ->
            val word = name.split(' ').maxOf { line(it).size.width }.toFloat()
            line(name, maxWidth = if (abs(onSpoke(n, places.size, 1f).x) < 0.01f) width.toFloat() else max(word, soft).coerceAtMost(side))
        }
        fun reach(words: List<TextLayoutResult>) = min(spokeReach(width.toFloat(), words.map { it.size.width.toFloat() }, gap), 88.dp.toPx())
        val fits = reach(whole) >= LEAST_REACH.toPx() && whole.none { it.hasVisualOverflow }
        val words = if (fits) whole else places.indices.map { line("${it + 1}") }
        val reach = reach(words).coerceAtLeast(16.dp.toPx())
        val names = spokeNames(words.map { Size(it.size.width.toFloat(), it.size.height.toFloat()) }, reach + gap, 4.dp.toPx())
        val top = min(names.minOf { it.top }, -reach - gap)
        val bottom = max(names.maxOf { it.bottom }, reach + gap)
        val key = if (fits) null else measurer.measure(
            // The number stays on the line of its name.
            places.withIndex().joinToString("   ") { (n, name) -> "${n + 1}\u00A0${name.replace(' ', '\u00A0')}" },
            style,
            constraints = Constraints(maxWidth = width),
            density = screen,
        )
        return RadarSpace(Offset(width / 2f, -top), reach, words, names, key, (bottom - top + (key?.let { it.size.height + 8.dp.toPx() } ?: 0f)).roundToInt())
    }

    private fun line(words: String, maxWidth: Float = Float.POSITIVE_INFINITY): TextLayoutResult = measurer.measure(
        words,
        style.copy(textAlign = TextAlign.Center),
        overflow = TextOverflow.Ellipsis,
        maxLines = 2,
        constraints = if (maxWidth.isFinite()) Constraints(maxWidth = maxWidth.toInt()) else Constraints(),
        density = screen,
    )

    private companion object {
        val LEAST_REACH = 48.dp
    }
}
