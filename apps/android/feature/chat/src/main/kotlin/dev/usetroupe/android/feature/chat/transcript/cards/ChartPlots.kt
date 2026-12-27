package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** Bars, lines and areas over named places. */
@Composable
internal fun PlacesPlot(chart: Chart.Places) {
    val inks = seriesColors(TroupeTheme.colors)
    val quiet = TroupeTheme.colors.mutedForeground
    val stacked = chart.look == Chart.Look.Bars || chart.look == Chart.Look.StackedAreas
    val layers = remember(chart) { layers(chart.series, chart.places.size, stacked) }
    val scale = remember(chart) {
        // Only a curve that fills nothing may leave zero out, as on the desktop.
        val zero = chart.look != Chart.Look.Lines || chart.curve == Curve.Straight
        Scale.over(layers.flatten().flatMap { if (zero) listOf(it.from, it.to) else listOf(it.to) }, zero)
    }
    val words = remember(chart) { chartWords(kindOf(chart.look), chart.places, chart.series) }
    var picked by remember { mutableStateOf<Int?>(null) }
    val at = picked?.takeIf { it < chart.places.size }
    fun placeAt(x: Float, plot: Size) = (x / plot.width * chart.places.size).toInt().coerceIn(chart.places.indices)

    Axes(
        up = scale,
        under = remember(chart) { Under.Names(chart.places) },
        height = chart.height.dp,
        onTap = { point, plot -> placeAt(point.x, plot).let { picked = if (it == at) null else it } },
        onDrag = { point, plot -> picked = placeAt(point.x, plot) },
        modifier = Modifier.semantics {
            contentDescription = words
            if (chart.places.size > SPOKEN_PLACES) {
                stateDescription = at?.let { placeWords(chart.places, chart.series, it) } ?: "No place picked"
                progressBarRangeInfo = ProgressBarRangeInfo((at ?: 0).toFloat(), 0f..chart.places.lastIndex.toFloat(), chart.places.size - 2)
                setProgress { to ->
                    picked = to.roundToInt().coerceIn(chart.places.indices)
                    true
                }
            }
        },
        pickedAt = at?.let { (it + 0.5f) / chart.places.size },
        readOut = {
            if (at != null) {
                val lines = chart.series.map { one -> ReadLine(inks[one.ink], one.name, chartText(one.values.getOrNull(at) ?: Double.NaN)) }
                ReadOut(chart.places[at], lines)
            }
        },
    ) {
        if (chart.look == Chart.Look.Bars) {
            bars(chart, layers, scale, inks, at, quiet)
        } else {
            lines(chart, layers, scale, inks, at, quiet)
        }
    }
}

private fun kindOf(look: Chart.Look): String = when (look) {
    Chart.Look.Bars, Chart.Look.Rows -> "Bar chart"
    Chart.Look.StackedRows -> "Stacked bar chart"
    Chart.Look.Lines -> "Line chart"
    Chart.Look.Areas -> "Area chart"
    Chart.Look.StackedAreas -> "Stacked area chart"
}

/** Bars one on another. Those of each group make a bar of their own, side by side around the place's middle. */
private fun DrawScope.bars(chart: Chart.Places, layers: List<List<Span>>, scale: Scale, inks: List<Color>, picked: Int?, quiet: Color) {
    val band = size.width / chart.places.size
    val gap = 2.dp.toPx()
    val groups = chart.series.maxOf { it.bar } + 1
    val wide = (band * 0.64f / groups - gap * (groups - 1) / groups).coerceIn(min(gap, band), 48.dp.toPx())
    if (picked != null) drawRect(quiet.copy(alpha = 0.12f), Offset(picked * band, 0f), Size(band, size.height))
    for ((series, layer) in chart.series zip layers) {
        val aside = (series.bar - (groups - 1) / 2f) * (wide + gap) - wide / 2f
        layer.forEachIndexed { n, (from, to) ->
            if (!to.isFinite() || from == to) return@forEachIndexed
            val (a, b) = (1f - scale.share(from)) * size.height to (1f - scale.share(to)) * size.height
            // A line of the page stays between one part and the next.
            val tall = max(abs(a - b) - gap, 1f)
            drawRoundRect(inks[series.ink], Offset((n + 0.5f) * band + aside, min(a, b)), Size(wide, tall), CornerRadius(gap))
        }
    }
}

private fun DrawScope.lines(chart: Chart.Places, layers: List<List<Span>>, scale: Scale, inks: List<Color>, picked: Int?, quiet: Color) {
    val band = size.width / chart.places.size
    fun at(n: Int, value: Double) = Offset((n + 0.5f) * band, (1f - scale.share(value)) * size.height)
    if (picked != null) {
        val x = (picked + 0.5f) * band
        drawLine(quiet, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx())
    }
    for ((series, layer) in chart.series zip layers) {
        val ink = inks[series.ink]
        for (run in runs(layer)) {
            val line = chart.curve.through(run.map { at(it, layer[it].to) })
            if (line.size == 1) {
                drawCircle(ink, 3.dp.toPx(), line[0])
                continue
            }
            if (chart.look != Chart.Look.Lines) {
                val under = chart.curve.through(run.map { at(it, layer[it].from) })
                drawPath(outline(line + under.asReversed()), ink.copy(alpha = if (chart.look == Chart.Look.StackedAreas) 0.5f else 0.18f))
            }
            drawPath(outline(line), ink, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
        val to = picked?.let { layer[it].to } ?: Double.NaN
        if (picked != null && to.isFinite()) drawCircle(ink, 4.dp.toPx(), at(picked, to))
    }
}

/** The places that follow each other with a value. A gap in the values is a gap in the line. */
internal fun runs(layer: List<Span>): List<List<Int>> {
    val out = ArrayList<MutableList<Int>>()
    var open = false
    layer.forEachIndexed { n, span ->
        if (span.to.isFinite()) {
            if (open) out.last().add(n) else out.add(mutableListOf(n))
        }
        open = span.to.isFinite()
    }
    return out
}

private fun outline(points: List<Offset>): Path = Path().apply {
    points.forEachIndexed { n, point -> if (n == 0) moveTo(point.x, point.y) else lineTo(point.x, point.y) }
}

/** Points at two values each. The area of a mark stands for a third. */
@Composable
internal fun ScatterPlot(chart: Chart.Scatter) {
    val colors = TroupeTheme.colors
    val inks = seriesColors(colors)
    val ring = cardInk().ground
    val all = remember(chart) { chart.sets.flatMap { set -> set.dots.map { set to it } } }
    val x = remember(all) { Scale.over(all.map { it.second.x }, zero = false) }
    val y = remember(all) { Scale.over(all.map { it.second.y }, zero = false) }
    val most = remember(all) { all.maxOf { it.second.size ?: 0.0 } }
    var picked by remember { mutableStateOf<Int?>(null) }
    val shown = picked?.let { all.getOrNull(it) }
    val reach = with(LocalDensity.current) { 32.dp.toPx() }
    val acrossName = chart.across.ifEmpty { "x" }
    val words = remember(chart) { scatterWords(chart) }

    fun place(dot: Dot, plot: Size) = Offset(x.share(dot.x) * plot.width, (1f - y.share(dot.y)) * plot.height)
    fun nearest(point: Offset, plot: Size): Int? =
        all.indices.minByOrNull { (place(all[it].second, plot) - point).getDistanceSquared() }
            ?.takeIf { (place(all[it].second, plot) - point).getDistance() <= reach }

    Axes(
        up = y,
        under = remember(x) { Under.Numbers(x) },
        height = chart.height.dp,
        onTap = { point, plot -> nearest(point, plot).let { picked = if (it == picked) null else it } },
        onDrag = { point, plot -> nearest(point, plot)?.let { picked = it } },
        modifier = Modifier.semantics {
            contentDescription = words
            if (all.size > SPOKEN_PLACES) {
                stateDescription = shown?.let { (set, dot) -> dotWords(chart, set, dot) } ?: "No point picked"
                progressBarRangeInfo = ProgressBarRangeInfo((picked ?: 0).toFloat(), 0f..all.lastIndex.toFloat(), all.size - 2)
                setProgress { to ->
                    picked = to.roundToInt().coerceIn(all.indices)
                    true
                }
            }
        },
        pickedAt = shown?.let { x.share(it.second.x) },
        readOut = {
            if (shown != null) {
                val (set, dot) = shown
                val size = dot.size?.let { listOf(ReadLine(null, "Size", chartText(it))) }.orEmpty()
                val up = if (chart.sets.size > 1) chart.up.ifEmpty { "Value" } else set.name.ifEmpty { "Value" }
                ReadOut(if (chart.sets.size > 1) set.name else "", listOf(ReadLine(null, acrossName, chartText(dot.x)), ReadLine(null, up, chartText(dot.y))) + size)
            }
        },
    ) {
        for ((set, dot) in all) {
            val radius = if (most > 0.0 && dot.size != null) 3.dp.toPx() + 11.dp.toPx() * sqrt(max(dot.size, 0.0) / most).toFloat() else 4.dp.toPx()
            val at = place(dot, size)
            // A ring of the page keeps points that meet apart.
            drawCircle(ring, radius + 1.dp.toPx(), at)
            drawCircle(if (dot.size == null) inks[set.ink] else inks[set.ink].copy(alpha = 0.7f), radius, at)
            if (dot === shown?.second) drawCircle(colors.foreground, radius + 2.dp.toPx(), at, style = Stroke(2.dp.toPx()))
        }
    }
}

private fun dotWords(chart: Chart.Scatter, set: Dots, dot: Dot): String {
    val across = "${chart.across.ifEmpty { "x" }} ${chartText(dot.x)}"
    val up = "${if (chart.sets.size > 1) "value" else set.name} ${chartText(dot.y)}".trim()
    val size = dot.size?.let { ", size ${chartText(it)}" }.orEmpty()
    return "${if (chart.sets.size > 1) "${set.name}, " else ""}$across, $up$size"
}

internal fun scatterWords(chart: Chart.Scatter): String {
    val all = chart.sets.flatMap { set -> set.dots.map { set to it } }
    val names = chart.sets.map { it.name }.filter(String::isNotEmpty).joinToString()
    val head = if (names.isEmpty()) "Scatter chart." else "Scatter chart: $names."
    if (all.size <= SPOKEN_PLACES) return "$head ${all.joinToString(". ") { (set, dot) -> dotWords(chart, set, dot) }}."
    fun ends(read: (Dot) -> Double) = "from ${chartText(all.minOf { read(it.second) })} to ${chartText(all.maxOf { read(it.second) })}"
    return "$head ${all.size} points. ${chart.across.ifEmpty { "x" }} ${ends(Dot::x)}. ${chart.up.ifEmpty { "Value" }} ${ends(Dot::y)}."
}
