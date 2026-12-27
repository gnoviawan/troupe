package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.max
import kotlin.math.min

/** Parts of a whole: a pie, a donut, rings or one bar, beside a list that names every part and its value. */
@Composable
internal fun WholePlot(chart: Chart.Whole) {
    val whole = remember(chart) { chart.slices.sumOf { it.value } }
    var picked by remember { mutableStateOf<Int?>(null) }
    val shown = picked?.takeIf { it < chart.slices.size }
    fun pick(slice: Int?) {
        picked = if (slice == shown) null else slice
    }
    val picture = Modifier.semantics { contentDescription = pictureWords(chart) }
    if (chart.look == Chart.Round.Bar) {
        Column(Modifier.fillMaxWidth()) {
            WholeBar(chart, whole, shown, ::pick, picture)
            PartList(chart, whole, shown)
        }
        return
    }
    PictureAndList(
        picture = { if (chart.look == Chart.Round.Rings) Rings(chart, shown, ::pick, picture) else Pie(chart, shown, ::pick, picture) },
        list = { PartList(chart, whole, shown) },
    )
}

private fun pictureWords(chart: Chart.Whole): String = when (chart.look) {
    Chart.Round.Pie, Chart.Round.HalfPie -> "Pie chart"
    Chart.Round.Donut, Chart.Round.HalfDonut -> "Donut chart"
    // These say their kind in their name.
    Chart.Round.Rings, Chart.Round.Bar -> null
}?.takeIf { it != chart.name }?.let { "$it: ${chart.name}" } ?: chart.name

/** [picture] beside [list] where the list keeps the room for a name and its value, else over it. */
@Composable
private fun PictureAndList(picture: @Composable () -> Unit, list: @Composable () -> Unit) {
    Layout(contents = listOf(picture, list), modifier = Modifier.fillMaxWidth()) { (pictures, lists), constraints ->
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else 280.dp.roundToPx()
        val drawn = pictures.first().measure(Constraints())
        val gap = 20.dp.roundToPx()
        val room = width - drawn.width - gap
        val beside = room >= 160.dp.toPx() * fontScale.coerceAtMost(1.5f)
        val named = lists.first().measure(Constraints(maxWidth = if (beside) room else width))
        if (beside) {
            val tall = max(drawn.height, named.height)
            layout(width, tall) {
                drawn.place(0, (tall - drawn.height) / 2)
                named.place(drawn.width + gap, (tall - named.height) / 2)
            }
        } else {
            layout(width, drawn.height + gap + named.height) {
                drawn.place((width - drawn.width) / 2, 0)
                named.place(0, drawn.height + gap)
            }
        }
    }
}

@Composable
private fun PartList(chart: Chart.Whole, whole: Double, picked: Int?) {
    val inks = seriesColors(TroupeTheme.colors)
    val ink = cardInk()
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        chart.slices.forEachIndexed { n, slice ->
            Row(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) { },
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // In the middle of the first line.
                Swatch(inks[slice.ink].faded(picked, n), Modifier.padding(top = with(LocalDensity.current) { (axisStyle().lineHeight.toDp() - 8.dp) / 2 }))
                Text(slice.name, Modifier.weight(1f), ink.fore, style = axisStyle())
                Text(
                    chart.written.of(slice, whole),
                    color = if (picked == n) ink.fore else ink.quiet,
                    style = axisStyle().copy(fontWeight = FontWeight.Medium),
                )
            }
        }
    }
}

/** Every part but the picked one steps back. */
private fun Color.faded(picked: Int?, n: Int): Color = if (picked == null || picked == n) this else copy(alpha = 0.35f)

/** How far [at] is from [centre], and where round it, as a share of a turn from the top. */
private fun turnOf(at: Offset, centre: Offset): Pair<Float, Float> {
    val out = at - centre
    return out.getDistance() to (atan2(out.x, -out.y) / (2 * PI)).toFloat()
}

/** The ring between two radii, from [from] to [to] as shares of a turn from the top. */
private fun DrawScope.ring(ink: Color, centre: Offset, inner: Float, outer: Float, from: Float, to: Float) {
    val middle = (inner + outer) / 2f
    drawArc(
        ink,
        startAngle = from * 360f - 90f,
        sweepAngle = (to - from) * 360f,
        useCenter = false,
        topLeft = centre - Offset(middle, middle),
        size = Size(middle * 2, middle * 2),
        style = Stroke(outer - inner),
    )
}

@Composable
private fun Pie(chart: Chart.Whole, picked: Int?, onPick: (Int?) -> Unit, modifier: Modifier) {
    val inks = seriesColors(TroupeTheme.colors)
    val half = chart.look == Chart.Round.HalfPie || chart.look == Chart.Round.HalfDonut
    val hole = if (chart.look == Chart.Round.Donut || chart.look == Chart.Round.HalfDonut) 0.62f else 0f
    val values = remember(chart) { chart.slices.map { it.value } }
    val pick by rememberUpdatedState(onPick)
    Spacer(
        modifier
            .size(SIDE, if (half) SIDE / 2 else SIDE)
            .picksPoints(chart, onTap = { at ->
                val outer = size.width / 2f
                val (far, turn) = turnOf(at, Offset(outer, outer))
                val parts = sliceTurns(values, half, gap = 0f)
                val whole = if (half || turn >= 0f) turn else turn + 1f
                pick(if (far > outer) null else parts.indexOfFirst { whole >= it.from && whole <= it.to }.takeIf { it >= 0 })
            })
            .drawBehind {
                val outer = size.width / 2f
                val inner = outer * hole
                // Two dp of the page between slices, at the middle of the ring.
                val gap = 2.dp.toPx() / (PI.toFloat() * (outer + inner))
                sliceTurns(values, half, gap).forEachIndexed { n, (from, to) ->
                    ring(inks[chart.slices[n].ink].faded(picked, n), Offset(outer, outer), inner, outer, from.toFloat(), to.toFloat())
                }
            },
    )
}

/** A ring for each value, all of the way round for the largest. */
@Composable
private fun Rings(chart: Chart.Whole, picked: Int?, onPick: (Int?) -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val inks = seriesColors(colors)
    val most = remember(chart) { chart.slices.maxOf { it.value } }
    val pick by rememberUpdatedState(onPick)
    fun wide(outer: Float, widest: Float) = min(outer * 0.75f / chart.slices.size, widest)
    Spacer(
        modifier
            .size(SIDE)
            .picksPoints(chart, onTap = { at ->
                val outer = size.width / 2f
                val far = turnOf(at, Offset(outer, outer)).first
                pick(((outer - far) / wide(outer, 16.dp.toPx())).toInt().takeIf { far <= outer && it in chart.slices.indices })
            })
            .drawBehind {
                val outer = size.width / 2f
                val wide = wide(outer, 16.dp.toPx())
                chart.slices.forEachIndexed { n, slice ->
                    val edge = outer - n * wide
                    val inner = edge - wide + 3.dp.toPx()
                    ring(colors.muted, Offset(outer, outer), inner, edge, 0f, 1f)
                    ring(inks[slice.ink].faded(picked, n), Offset(outer, outer), inner, edge, 0f, max((slice.value / most).toFloat(), 0.004f))
                }
            },
    )
}

/** The parts of one whole, end to end. */
@Composable
private fun WholeBar(chart: Chart.Whole, whole: Double, picked: Int?, onPick: (Int?) -> Unit, modifier: Modifier) {
    val inks = seriesColors(TroupeTheme.colors)
    val pick by rememberUpdatedState(onPick)
    // Where each part ends, as a share of the bar.
    val ends = remember(chart) { chart.slices.runningFold(0.0) { sum, slice -> sum + slice.value }.map { (it / whole).toFloat() } }
    Spacer(
        modifier
            .fillMaxWidth()
            .height(48.dp)
            .picksPoints(chart, onTap = { at -> pick(chart.slices.indices.firstOrNull { at.x / size.width <= ends[it + 1] }) })
            .drawBehind {
                val gap = 2.dp.toPx()
                val tall = 14.dp.toPx()
                chart.slices.forEachIndexed { n, slice ->
                    if (slice.value <= 0.0) return@forEachIndexed
                    val from = ends[n] * size.width
                    val to = ends[n + 1] * size.width - if (n < chart.slices.lastIndex) gap else 0f
                    drawRoundRect(inks[slice.ink].faded(picked, n), Offset(from, (size.height - tall) / 2f), Size(max(to - from, 1f), tall), CornerRadius(3.dp.toPx()))
                }
            },
    )
}

private val SIDE = 160.dp
