package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Charts and drawings of the tool list. */
internal val ToolFigures: Map<String, CardDrawing> = drawings {
    draw("Chart") { element -> ChartView(remember(element) { toolChart(element) }) }
    draw("Svg", *ShapeNames.toTypedArray()) { Drawing(it) }
}

/** Charts of the standard list. */
internal val ReportFigures: Map<String, CardDrawing> = drawings {
    draw(
        "BarChart",
        "LineChart",
        "AreaChart",
        "HorizontalBarChart",
        "RadarChart",
        "PieChart",
        "RadialChart",
        "SingleStackedBarChart",
        "ScatterChart",
    ) { element -> ChartView(remember(element) { reportChart(element) }) }
}

/** [chart] with its legend and the titles of its axes. Without a value to draw it says so. */
@Composable
internal fun ChartView(chart: Chart?) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when (chart) {
            null -> CardWords("There is nothing to show in this chart yet.", axisStyle(), cardInk().quiet)
            is Chart.Places -> {
                AxisTitle(chart.up)
                if (chart.series.size > 1) Legend(chart.series.map { it.name to it.ink })
                when (chart.look) {
                    Chart.Look.Rows -> GroupedRows(chart)
                    Chart.Look.StackedRows -> StackedRows(chart)
                    else -> PlacesPlot(chart)
                }
                AxisTitle(chart.across, Modifier.align(Alignment.CenterHorizontally))
            }
            is Chart.Scatter -> {
                AxisTitle(chart.up)
                if (chart.sets.size > 1) Legend(chart.sets.map { it.name to it.ink })
                ScatterPlot(chart)
                AxisTitle(chart.across, Modifier.align(Alignment.CenterHorizontally))
            }
            is Chart.Radar -> {
                if (chart.series.size > 1) Legend(chart.series.map { it.name to it.ink })
                RadarPlot(chart)
            }
            is Chart.Whole -> WholePlot(chart)
        }
        if (chart?.cut == true) CardWords("Some of this chart is not shown.", axisStyle(), cardInk().quiet)
    }
}
