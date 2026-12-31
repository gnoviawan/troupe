package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardText
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import kotlin.math.abs

/*
 * A chart as a program wrote it, read into what there is to draw. A report names its series
 * ([reportChart]); a tool gives rows of data ([toolChart]). As the desktop's `chart.rs`.
 */

/** One line, or one colour of bars. A value that is missing is not a number. */
internal data class Series(
    val name: String,
    val values: List<Double>,
    /** Its place in the chart's colours. */
    val ink: Int = 0,
    /** Which of a place's bars it stands in. */
    val bar: Int = 0,
)

/** One part of a whole. */
internal data class Slice(val name: String, val value: Double, val ink: Int)

/** A point of a scatter chart. The area of its mark stands for [size]. */
internal data class Dot(val x: Double, val y: Double, val size: Double?)

internal data class Dots(val name: String, val dots: List<Dot>, val ink: Int)

/** How a round chart's legend writes its parts. */
internal enum class Written { Value, Share, Both }

/** What a chart draws, whichever way the program wrote it. */
internal sealed interface Chart {
    /** Series or points were left out, because there are more than one chart can show. */
    val cut: Boolean

    /** Values at named places along an axis. */
    data class Places(
        val look: Look,
        val places: List<String>,
        val series: List<Series>,
        val across: String,
        val up: String,
        val height: Float,
        val curve: Curve,
        override val cut: Boolean,
    ) : Chart

    data class Scatter(
        val sets: List<Dots>,
        val across: String,
        val up: String,
        val height: Float,
        override val cut: Boolean,
    ) : Chart

    /** Parts of a whole. */
    data class Whole(val look: Round, val name: String, val slices: List<Slice>, val written: Written, override val cut: Boolean) : Chart

    data class Radar(val places: List<String>, val series: List<Series>, override val cut: Boolean) : Chart

    enum class Look { Bars, Lines, Areas, StackedAreas, Rows, StackedRows }

    enum class Round { Pie, Donut, HalfPie, HalfDonut, Rings, Bar }
}

/** How many colours a chart has, and so how many series it draws. */
internal const val CHART_INKS = 6

/** How many labels a radar has room for. */
private const val MAX_SPOKES = 12

/** How many places along the axis one chart draws. */
private const val MAX_PLACES = 120

/** How many points one scatter chart draws. */
private const val MAX_DOTS = 1000

/** The chart one of a report's components draws. Null without a value to draw. */
internal fun reportChart(element: CardElement): Chart? {
    val stacked = element.text("variant") == "stacked"
    val donut = element.text("variant") == "donut"
    val half = element.text("appearance") == "semiCircular"
    return when (element.name) {
        "PieChart" -> pie("Pie chart", parts(element), donut, half, Written.Both)
        "RadialChart" -> whole(Chart.Round.Rings, "Radial chart", parts(element), Written.Value)
        "SingleStackedBarChart" -> whole(Chart.Round.Bar, "Stacked bar", parts(element), Written.Both)
        "ScatterChart" -> scatter(
            element.elements("datasets", "ScatterSeries").map { set ->
                val dots = set.elements("points", "Point").mapNotNull { point ->
                    val x = chartNumber(point["x"])
                    val y = chartNumber(point["y"])
                    if (x.isNaN() || y.isNaN()) null else Dot(x, y, chartNumber(point["z"]).takeUnless(Double::isNaN))
                }
                set.text("name") to dots
            },
            element.text("xLabel"),
            element.text("yLabel"),
            element,
        )
        "RadarChart" -> radar(element)
        else -> {
            val (places, series) = namedSeries(element)
            val bars = (element["stackGroups"] as? CardValue.Fields)?.fields
            val look = when (element.name) {
                "HorizontalBarChart" -> if (stacked) Chart.Look.StackedRows else Chart.Look.Rows
                "LineChart" -> Chart.Look.Lines
                "AreaChart" -> Chart.Look.Areas
                else -> if (stacked || bars != null || series.size == 1) Chart.Look.Bars else Chart.Look.Rows
            }
            val curve = when (element.text("variant")) {
                "step" -> Curve.Steps
                "natural" -> Curve.Smooth
                else -> Curve.Straight
            }
            places(look, places, series, element, curve, bars.orEmpty())
        }
    }
}

/** A tool's `Chart`: one place on the axis, slice or point for each row of data. */
internal fun toolChart(element: CardElement): Chart? {
    val data = element.items("data").mapNotNull { (it as? CardValue.Fields)?.fields }
    val first = data.firstOrNull() ?: return null

    // Names go along the axis before numbers written as text.
    fun named(numbers: Boolean) = first.entries.firstOrNull { (_, v) -> v is CardValue.Text && (numbers || chartNumber(v).isNaN()) }?.key
    val across = element.text("x").ifEmpty { named(numbers = false) ?: named(numbers = true) ?: first.keys.firstOrNull() ?: return null }

    fun reads(key: String, numbers: Boolean) = data.any { row ->
        val value = row[key]
        if (numbers) value is CardValue.Num else !chartNumber(value).isNaN()
    }
    // Text that reads as a number, such as a year beside the sales, is a series of its own accord
    // only when nothing else is.
    val names = element.items("series").map { it.words() }.ifEmpty {
        listOf(true, false).firstNotNullOfOrNull { numbers -> first.keys.filter { it != across && reads(it, numbers) }.ifEmpty { null } }.orEmpty()
    }

    val labels = data.map { it[across]?.words().orEmpty() }
    fun column(name: String) = data.map { chartNumber(it[name]) }
    val stacked = element.on("stacked")
    val look = when (val type = element.text("type")) {
        "pie", "donut" -> {
            val name = names.firstOrNull() ?: return null
            val written = when (element.text("format")) {
                "percent" -> Written.Share
                "number" -> Written.Value
                else -> Written.Both
            }
            return pie(name, labels.zip(column(name)), donut = type == "donut", half = false, written)
        }
        "scatter" -> {
            val x = column(across)
            val sets = names.map { name ->
                name to x.zip(column(name)).filterNot { (a, b) -> a.isNaN() || b.isNaN() }.map { (a, b) -> Dot(a, b, null) }
            }
            return scatter(sets, across, "", element)
        }
        "bar" -> if (stacked || names.size == 1) Chart.Look.Bars else Chart.Look.Rows
        "area" -> if (stacked) Chart.Look.StackedAreas else Chart.Look.Areas
        else -> Chart.Look.Lines
    }
    return places(look, labels, names.map { it to column(it) }, element, Curve.Straight, emptyMap())
}

private fun places(
    look: Chart.Look,
    places: List<String>,
    all: List<Pair<String, List<Double>>>,
    element: CardElement,
    curve: Curve,
    bars: Map<String, CardValue>,
): Chart? {
    val count = maxOf(places.size, all.maxOfOrNull { (_, values) -> values.size } ?: 0)
    val shown = all.take(CHART_INKS)
    val barNames = shown.map { (name, _) -> bars[name]?.words().orEmpty() }.distinct()
    val series = shown.mapIndexed { n, (name, values) ->
        Series(name, values.take(MAX_PLACES), n, barNames.indexOf(bars[name]?.words().orEmpty()))
    }
    if (series.none { one -> one.values.any(Double::isFinite) }) return null
    return Chart.Places(
        look = look,
        places = List(count.coerceAtMost(MAX_PLACES)) { places.getOrNull(it).orEmpty() },
        series = series,
        // Grouped bars turn into rows, which name each place themselves.
        across = if (look == Chart.Look.Rows && element.name != "HorizontalBarChart") "" else element.text("xLabel"),
        up = element.text("yLabel"),
        height = plotHeight(element),
        curve = curve,
        cut = all.size > CHART_INKS || count > MAX_PLACES,
    )
}

private fun scatter(all: List<Pair<String, List<Dot>>>, across: String, up: String, element: CardElement): Chart? {
    var room = MAX_DOTS
    val sets = all.take(CHART_INKS).mapIndexed { n, (name, dots) -> Dots(name, dots.take(room), n).also { room -= it.dots.size } }
    if (sets.all { it.dots.isEmpty() }) return null
    return Chart.Scatter(sets, across, up, plotHeight(element), cut = all.sumOf { it.second.size } > sets.sumOf { it.dots.size })
}

/** Past the colours there are, the smallest parts are one. A value under zero is no part of anything. */
private fun pie(name: String, parts: List<Pair<String, Double>>, donut: Boolean, half: Boolean, written: Written): Chart? {
    var kept = parts.filter { (_, value) -> value > 0.0 }
    val cut = kept.size < parts.size
    if (kept.isEmpty()) return null
    if (kept.size > CHART_INKS) {
        val sorted = kept.sortedByDescending { it.second }
        val rest = sorted.drop(CHART_INKS - 1)
        kept = sorted.take(CHART_INKS - 1) + ("Other (${rest.size})" to rest.sumOf { it.second })
    }
    val look = when {
        donut -> if (half) Chart.Round.HalfDonut else Chart.Round.Donut
        else -> if (half) Chart.Round.HalfPie else Chart.Round.Pie
    }
    return Chart.Whole(look, name, kept.mapIndexed { n, (part, value) -> Slice(part, value, n) }, written, cut)
}

private fun whole(look: Chart.Round, name: String, parts: List<Pair<String, Double>>, written: Written): Chart? {
    val kept = parts.filter { (_, value) -> value >= 0.0 }
    val slices = kept.take(CHART_INKS).mapIndexed { n, (part, value) -> Slice(part, value, n) }
    if (slices.sumOf { it.value } <= 0.0) return null
    return Chart.Whole(look, name, slices, written, cut = kept.size > CHART_INKS)
}

private fun radar(element: CardElement): Chart? {
    val (places, all) = namedSeries(element)
    val count = places.size.coerceAtMost(MAX_SPOKES)
    val series = all.take(CHART_INKS).mapIndexed { n, (name, values) -> Series(name, List(count) { values.getOrNull(it) ?: Double.NaN }, n) }
    // Two spokes make no shape, and without a value over zero there is no scale.
    if (count < 3 || series.none { one -> one.values.any { it > 0.0 } }) return null
    return Chart.Radar(places.take(count), series, cut = all.size > CHART_INKS || places.size > MAX_SPOKES)
}

/**
 * The labels and the series of a report's chart. Also as a query gives them: `labels` the names of
 * the columns, and each of `series` a row with its label first.
 */
private fun namedSeries(element: CardElement): Pair<List<String>, List<Pair<String, List<Double>>>> {
    val labels = element.items("labels").map { it.words() }
    val rows = element.items("series").mapNotNull { (it as? CardValue.Items)?.items }
    if (rows.isEmpty()) {
        return labels to element.elements("series", "Series").map { one -> one.text("category") to one.items("values").map(::chartNumber) }
    }
    val columns = labels.withIndex().drop(1).map { (n, name) -> name to rows.map { chartNumber(it.getOrNull(n)) } }
    return rows.map { it.firstOrNull()?.words().orEmpty() } to columns
}

/** The names and values of a chart of one whole, or its `Slice`s. */
private fun parts(element: CardElement): List<Pair<String, Double>> {
    val slices = listOf("labels", "values").flatMap { element.elements(it, "Slice") }
    if (slices.isNotEmpty()) return slices.map { it.text("category") to chartNumber(it["value"]) }
    return element.items("labels").map { it.words() }.zip(element.items("values").map(::chartNumber))
}

private fun plotHeight(element: CardElement): Float = (element.number("height") ?: 180.0).coerceIn(120.0, 360.0).toFloat()

/** The components called [name] in a list prop. */
internal fun CardElement.elements(prop: String, name: String): List<CardElement> =
    items(prop).filterIsInstance<CardElement>().filter { it.name == name }

/**
 * A value on the axis: a number, or text that reads as one ("1,200", "$9.50", "45%", "2k").
 * Anything else is not a number, and leaves a gap.
 */
internal fun chartNumber(value: CardValue?): Double {
    val read = when (value) {
        is CardValue.Num -> value.value
        is CardValue.Text -> written(value.value)
        else -> null
    }
    return read?.takeIf { it.isFinite() && abs(it) <= Float.MAX_VALUE } ?: Double.NaN
}

private fun written(words: String): Double? {
    val bare = words.trim().filterNot { it in "\$€£¥₹,% " }.replace('−', '-')
    val factor = when (bare.lastOrNull()?.lowercaseChar()) {
        'k' -> 1e3
        'm' -> 1e6
        'b' -> 1e9
        else -> null
    }
    val digits = if (factor == null) bare else bare.dropLast(1)
    // Words such as "Infinity" parse as numbers too.
    if (digits.any { it !in "0123456789+-.eE" }) return null
    return digits.toDoubleOrNull()?.times(factor ?: 1.0)
}

/** Up to two decimals; from ten thousand up as `12.3K`, which fits beside an axis. */
internal fun chartText(value: Double): String =
    CardText.format(value, if (abs(value) < 10_000.0) "number" else "compact") ?: "–"

/** What a legend writes for [slice] of [whole]. */
internal fun Written.of(slice: Slice, whole: Double): String {
    val percent = slice.value / whole * 100.0
    val share = CardText.format(percent, "percent", if (percent < 10.0) 1 else 0).orEmpty()
    return when (this) {
        Written.Value -> chartText(slice.value)
        Written.Share -> share
        Written.Both -> "${chartText(slice.value)} · $share"
    }
}

/** What stands at place [n], in words: "Fri: New 38, Back 31". */
internal fun placeWords(places: List<String>, series: List<Series>, n: Int): String {
    val values = series.mapNotNull { one -> one.values.getOrNull(n)?.takeIf(Double::isFinite)?.let { "${one.name} ${chartText(it)}".trim() } }
    return listOf(places.getOrNull(n).orEmpty(), values.joinToString().ifEmpty { "no value" }).filter(String::isNotEmpty).joinToString(": ")
}

/** How many places a screen reader hears at once. A longer chart is stepped through. */
internal const val SPOKEN_PLACES = 12

/** The whole chart in words: every value of a short one, the ends of each series of a long one. */
internal fun chartWords(kind: String, places: List<String>, series: List<Series>): String {
    val names = series.map { it.name }.filter(String::isNotEmpty).joinToString()
    val head = if (names.isEmpty()) "$kind." else "$kind: $names."
    if (places.size <= SPOKEN_PLACES) return "$head ${places.indices.joinToString(". ") { placeWords(places, series, it) }}."
    val ends = series.mapNotNull { one ->
        val finite = one.values.indices.filter { one.values[it].isFinite() }
        if (finite.isEmpty()) return@mapNotNull null
        val (low, high) = finite.minBy { one.values[it] } to finite.maxBy { one.values[it] }
        fun at(n: Int) = chartText(one.values[n]) + places[n].let { if (it.isEmpty()) "" else " at $it" }
        "${one.name} from ${at(low)} to ${at(high)}".trim()
    }
    return "$head ${places.size} places. ${ends.joinToString(". ")}."
}
