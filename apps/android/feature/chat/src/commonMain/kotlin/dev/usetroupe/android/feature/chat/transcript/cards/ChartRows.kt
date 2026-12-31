package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Each place over one bar for each series, from a shared zero, with every value written out. */
@Composable
internal fun GroupedRows(chart: Chart.Places) {
    val finite = remember(chart) { chart.series.flatMap { it.values }.filter(Double::isFinite) }
    val low = min(finite.min(), 0.0)
    val span = (max(finite.max(), 0.0) - low).takeIf { it > 0.0 } ?: 1.0
    val bars = remember(chart) {
        chart.places.indices.map { n ->
            chart.series.map { one ->
                val value = one.values.getOrNull(n) ?: Double.NaN
                val (from, long) = if (value.isFinite()) (min(value, 0.0) - low) / span to abs(value) / span else 0.0 to 0.0
                RowBar(listOf(RowPart(one.ink, long.toFloat())), from.toFloat(), chartText(value))
            }
        }
    }
    PlaceRows(chart, bars, thick = 8f)
}

/** Each place over one bar of all its series, end to end, with their sum written out. A tap says each part. */
@Composable
internal fun StackedRows(chart: Chart.Places) {
    val bars = remember(chart) {
        fun part(one: Series, n: Int) = one.values.getOrNull(n)?.takeIf { it.isFinite() && it > 0.0 } ?: 0.0
        val sums = chart.places.indices.map { n -> chart.series.sumOf { part(it, n) } }
        val most = sums.max().takeIf { it > 0.0 } ?: 1.0
        chart.places.indices.map { n ->
            val parts = chart.series.filter { part(it, n) > 0.0 }.map { RowPart(it.ink, (part(it, n) / most).toFloat()) }
            listOf(RowBar(parts, 0f, chartText(sums[n])))
        }
    }
    PlaceRows(chart, bars, thick = 10f, opens = true)
}

/** One coloured piece of a bar, as a share of the longest one there can be. */
private class RowPart(val ink: Int, val share: Float)

private class RowBar(val parts: List<RowPart>, val from: Float, val value: String)

@Composable
private fun PlaceRows(chart: Chart.Places, bars: List<List<RowBar>>, thick: Float, opens: Boolean = false) {
    val inks = seriesColors(TroupeTheme.colors)
    val ink = cardInk()
    val style = axisStyle()
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val density = LocalDensity.current
    val values = remember(bars, measurer, style, density) { bars.map { place -> place.map { measurer.measure(it.value, style, softWrap = false, maxLines = 1, density = density) } } }
    val lane = values.maxOf { place -> place.maxOf { it.size.width } }
    val line = values.first().first().size.height
    var open by remember { mutableStateOf<Int?>(null) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(if (opens) 0.dp else 12.dp)) {
        bars.forEachIndexed { n, place ->
            val said = remember(chart, n) { placeWords(chart.places, chart.series, n) }
            val tap = Modifier.clickable(onClickLabel = if (open == n) "Hide the values" else "Show the values") { open = if (open == n) null else n }
            Column(
                Modifier.fillMaxWidth().then(if (opens) tap else Modifier).semantics(mergeDescendants = true) { contentDescription = said }
                    .then(if (opens) Modifier.heightIn(min = 48.dp).padding(vertical = 6.dp) else Modifier),
                verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
            ) {
                if (chart.places[n].isNotEmpty()) Text(chart.places[n], Modifier.clearAndSetSemantics { }, ink.fore, style = style)
                Spacer(
                    Modifier.fillMaxWidth().height(with(density) { (line * place.size).toDp() }).drawBehind {
                        val room = size.width - lane - 8.dp.toPx()
                        val tall = thick.dp.toPx()
                        place.forEachIndexed { m, bar ->
                            val middle = (m + 0.5f) * line
                            var at = bar.from * room
                            for (part in bar.parts) {
                                val wide = part.share * room
                                // A line of the page stays between one part and the next.
                                val drawn = if (bar.parts.size > 1) max(wide - 2.dp.toPx(), 1f) else wide
                                drawRoundRect(inks[part.ink], Offset(at, middle - tall / 2f), Size(drawn, tall), CornerRadius(3.dp.toPx()))
                                at += wide
                            }
                            val words = values[n][m]
                            drawText(words, ink.quiet, Offset(size.width - words.size.width, m * line.toFloat()))
                        }
                    },
                )
                if (open == n) {
                    Text(
                        chart.series.joinToString(" · ") { "${it.name} ${chartText(it.values.getOrNull(n) ?: Double.NaN)}" },
                        Modifier.clearAndSetSemantics { },
                        ink.quiet,
                        style = style,
                    )
                }
            }
        }
    }
}
