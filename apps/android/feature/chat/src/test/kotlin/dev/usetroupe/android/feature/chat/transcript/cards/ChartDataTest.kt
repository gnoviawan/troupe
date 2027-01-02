package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ChartDataTest {
    private fun value(of: Any?): CardValue = when (of) {
        null -> CardValue.Null
        is CardValue -> of
        is Number -> CardValue.Num(of.toDouble())
        is Boolean -> CardValue.Bool(of)
        is List<*> -> CardValue.Items(of.map(::value))
        is Map<*, *> -> CardValue.Fields(of.entries.associate { (k, v) -> k.toString() to value(v) })
        else -> CardValue.Text(of.toString())
    }

    private fun element(name: String, vararg props: Pair<String, Any?>) = CardElement(name, props.associate { (k, v) -> k to value(v) })

    private fun series(name: String, vararg values: Any?) = element("Series", "category" to name, "values" to values.toList())

    private val sales = listOf(mapOf("m" to "Jan", "Web" to 40, "App" to 24), mapOf("m" to "Feb", "Web" to 52, "App" to 31))

    @Test
    fun `text that reads as a number is one`() {
        val read = listOf("1,200" to 1200.0, "$9.50" to 9.5, "45%" to 45.0, "2k" to 2000.0, "1.5M" to 1.5e6, "−3" to -3.0)
        for ((written, number) in read) assertEquals(written, number, chartNumber(CardValue.Text(written)), 1e-9)
        for (other in listOf("Infinity", "soon", "", "0x1p3")) assertTrue(other, chartNumber(CardValue.Text(other)).isNaN())
    }

    @Test
    fun `a chart of rows finds its names and its series`() {
        val chart = toolChart(element("Chart", "type" to "line", "data" to sales)) as Chart.Places
        assertEquals(listOf("Jan", "Feb"), chart.places)
        assertEquals(listOf("Web", "App"), chart.series.map { it.name })
        assertEquals(listOf(40.0, 52.0), chart.series[0].values)
        assertEquals(Chart.Look.Lines, chart.look)
    }

    @Test
    fun `bars of several series stand in rows unless they are stacked`() {
        fun look(vararg props: Pair<String, Any?>) = (toolChart(element("Chart", "type" to "bar", "data" to sales, *props)) as Chart.Places).look
        assertEquals(Chart.Look.Rows, look())
        assertEquals(Chart.Look.Bars, look("stacked" to true))
        assertEquals(Chart.Look.Bars, look("series" to listOf("Web")))
    }

    @Test
    fun `the smallest slices past six are one`() {
        val data = (1..8).map { mapOf("n" to "Part $it", "v" to it) }
        val chart = toolChart(element("Chart", "type" to "pie", "data" to data)) as Chart.Whole
        assertEquals(listOf("Part 8", "Part 7", "Part 6", "Part 5", "Part 4", "Other (3)"), chart.slices.map { it.name })
        assertEquals(6.0, chart.slices.last().value, 0.0)
    }

    @Test
    fun `a report's chart is read by series or as a query gives rows`() {
        val named = reportChart(element("BarChart", "labels" to listOf("Mon", "Tue"), "series" to listOf(series("Up", 3, 5)))) as Chart.Places
        assertEquals(listOf("Mon", "Tue"), named.places)
        val rows = reportChart(element("BarChart", "labels" to listOf("day", "views"), "series" to listOf(listOf("Mon", 100), listOf("Tue", 200)))) as Chart.Places
        assertEquals(listOf("Mon", "Tue"), rows.places)
        assertEquals("views" to listOf(100.0, 200.0), rows.series.single().let { it.name to it.values })
    }

    @Test
    fun `a chart that shows only some says so`() {
        val many = List(8) { series("S$it", 1, 2) }
        assertTrue(reportChart(element("LineChart", "labels" to listOf("a", "b"), "series" to many))!!.cut)
        val long = List(150) { "$it" }
        assertTrue(reportChart(element("AreaChart", "labels" to long, "series" to listOf(series("S", *Array(150) { it }))))!!.cut)
    }

    @Test
    fun `without a value there is no chart`() {
        assertNull(toolChart(element("Chart", "type" to "bar", "data" to emptyList<Any>())))
        assertNull(reportChart(element("PieChart", "labels" to listOf("Tea"), "values" to listOf(0))))
        assertNull(reportChart(element("LineChart", "labels" to listOf("a"), "series" to listOf(series("S", null)))))
        assertNull("two spokes make no shape", reportChart(element("RadarChart", "labels" to listOf("a", "b"), "series" to listOf(series("S", 1, 2)))))
    }

    @Test
    fun `a short chart is read out whole and a long one by its ends`() {
        val places = listOf("Mon", "Tue")
        assertEquals("Line chart: Up. Mon: Up 3. Tue: no value.", chartWords("Line chart", places, listOf(Series("Up", listOf(3.0, Double.NaN)))))
        val long = List(20) { "Day $it" }
        val words = chartWords("Line chart", long, listOf(Series("Up", List(20) { (it * 7 % 20).toDouble() })))
        assertEquals("Line chart: Up. 20 places. Up from 0 at Day 0 to 19 at Day 17.", words)
    }
}
