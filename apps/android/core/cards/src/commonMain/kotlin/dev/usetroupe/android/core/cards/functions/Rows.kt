package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.fixedText
import dev.usetroupe.android.core.cards.lang.jsNumber
import dev.usetroupe.android.core.cards.lang.jsNumberText
import dev.usetroupe.android.core.cards.lang.jsText
import dev.usetroupe.android.core.cards.lang.jsTrim
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.sqrt
import kotlin.math.truncate

/** Rows summed, grouped and shaped for charts. */
internal fun Args.dataFunction(name: String): CardValue? {
    val field = Field(text("field").orEmpty())
    // A field without a kind of total is summed, and rows without a field are counted.
    val how = text("agg") ?: if (field.path.isEmpty()) "count" else "sum"
    return when (name) {
        "GroupBy" -> CardValue.Items(groups(list("rows"), Field(words("key"))).map { pair(it.key, total(it.rows, field, how)) })
        "Pivot" -> pivot(Field(words("rowKey")), Field(words("colKey")), field, how)
        "Top" -> {
            val rows = list("rows").map { it to at(it, field) }
            val (counted, others) = rows.partition { it.second != null }
            val sorted = if (text("direction") == "asc") counted.sortedBy { it.second } else counted.sortedByDescending { it.second }
            CardValue.Items((sorted + others).take(number("n").coerceAtLeast(0.0).toInt()).map { it.first })
        }
        "Between" -> {
            val min = value("min").takeUnless { it == CardValue.Null }
            val max = value("max").takeUnless { it == CardValue.Null }
            CardValue.Items(
                list("rows").filter { row ->
                    val held = field.of(row)?.takeUnless { it == CardValue.Null } ?: return@filter false
                    (min == null || compared(held, min) >= 0) && (max == null || compared(held, max) <= 0)
                },
            )
        }
        "Bucket" -> bucket(Field(words("dateField")), words("unit"), field, how)
        "Cumulative" -> {
            var sum = 0.0
            withField(field) { rows -> rows.map { row -> (at(row, field) ?: 0.0).let { sum += it; sum } } }
        }
        "MovingAvg" -> {
            val window = truncate(number("window"))
            if (!(window >= 1.0)) throw CardFault("window must be at least 1")
            withField(field) { rows ->
                val values = rows.map { at(it, field) ?: 0.0 }
                values.indices.map { n ->
                    val span = values.subList((n + 1L - window.toLong()).coerceAtLeast(0L).toInt(), n + 1)
                    spend(span.size)
                    span.sum() / span.size
                }
            }
        }
        "Change" -> {
            val previous = number("previous")
            if (previous == 0.0) CardValue.Null else finite((number("current") - previous) / abs(previous) * 100.0)
        }
        "Histogram" -> histogram(numbers(list("values")), truncate(number("bins")), optional("min"), optional("max"))
        "Stats" -> stats(numbers(list("values")).sorted())
        else -> null
    }
}

private fun pair(key: CardValue, value: Double) = CardValue.Fields(mapOf("key" to key, "value" to CardValue.Num(value)))

private fun finiteOrNull(value: Double): Double? = value.takeUnless { it.isNaN() || it.isInfinite() }

/** A value that counts as a number: one, or text that is one. */
private fun number(value: CardValue?): Double? = when (value) {
    is CardValue.Num -> finiteOrNull(value.value)
    is CardValue.Text -> if (jsTrim(value.value).isEmpty()) null else finiteOrNull(jsNumber(value.value))
    else -> null
}

private fun at(row: CardValue, field: Field): Double? = number(field.of(row))

private fun numbers(values: List<CardValue>): List<Double> = values.mapNotNull { (it as? CardValue.Num)?.let { n -> finiteOrNull(n.value) } }

private class Group(val key: CardValue) {
    val rows = ArrayList<CardValue>()
}

/** Rows by [key], in the order the keys first appear. */
private fun Args.groups(rows: List<CardValue>, key: Field): Collection<Group> {
    val out = LinkedHashMap<String, Group>()
    for (row in rows) {
        val held = key.of(row)
        val name = when {
            held is CardValue.Num -> held
            held == null || held == CardValue.Null || held == CardValue.Text("") -> CardValue.Text("Unknown")
            else -> CardValue.Text(textOf(held))
        }
        val place = if (name is CardValue.Num) "n${jsNumberText(name.value)}" else "t${jsText(name)}"
        out.getOrPut(place) { Group(name) }.rows += row
    }
    return out.values
}

private fun Args.pivot(row: Field, column: Field, field: Field, how: String): CardValue {
    val rows = list("rows")
    val columns = groups(rows, column).map { jsText(it.key) }
    return CardValue.Items(
        groups(rows, row).map { group ->
            spend(columns.size * 8)
            val out = LinkedHashMap<String, CardValue>()
            out["key"] = group.key
            for (name in columns) out[name] = CardValue.Num(0.0)
            for (cell in groups(group.rows, column)) out[jsText(cell.key)] = CardValue.Num(total(cell.rows, field, how))
            CardValue.Fields(out)
        },
    )
}

private fun total(rows: List<CardValue>, field: Field, how: String): Double {
    if (how == "count") return rows.size.toDouble()
    val values = rows.mapNotNull { at(it, field) }
    if (values.isEmpty()) return 0.0
    return when (how) {
        "avg" -> values.sum() / values.size
        "min" -> values.min()
        "max" -> values.max()
        else -> values.sum()
    }
}

/** Numbers by value, dates by day, anything else as text. */
private fun Args.compared(a: CardValue, b: CardValue): Int {
    val x = number(a)
    val y = number(b)
    if (x != null && y != null) return x compareTo y
    val dated = isDated(a) to isDated(b)
    if ((dated.first || dated.second) && (dated.first || x != null) && (dated.second || y != null)) {
        val day = dayOf(world, a)
        val other = dayOf(world, b)
        if (day != null && other != null) return day compareTo other
    }
    return textOf(a) compareTo textOf(b)
}

/** Whether it starts as `2026-10-09` does. */
private fun isDated(value: CardValue): Boolean {
    val head = jsTrim((value as? CardValue.Text)?.value ?: return false).take(10)
    return head.length == 10 && head.withIndex().all { (n, c) -> if (n == 4 || n == 7) c == '-' else c in '0'..'9' }
}

private fun Args.bucket(date: Field, unit: String, field: Field, how: String): CardValue {
    val periods = HashMap<Double, ArrayList<CardValue>>()
    for (row in list("rows")) {
        val day = date.of(row)?.let { dayOf(world, it) } ?: continue
        periods.getOrPut(startOf(day, unit)) { ArrayList() } += row
    }
    if (periods.isEmpty()) return CardValue.Items(emptyList())
    val last = periods.keys.max()
    var start = periods.keys.min()
    val out = ArrayList<CardValue>()
    while (start <= last) {
        spend(1)
        val label = CardValue.Text(iso(start).let { if (unit == "month") it.take(7) else it })
        val rows = periods[start]
        if (rows != null) {
            out += pair(label, total(rows, field, how))
        } else if (how == "sum" || how == "count") {
            out += pair(label, 0.0)
        }
        within(out.size)
        start = nextPeriod(start, unit)
    }
    return CardValue.Items(out)
}

/** Copies of the rows with [field] holding other values, or those values alone for a list of numbers. */
private fun Args.withField(field: Field, of: (List<CardValue>) -> List<Double>): CardValue {
    val rows = list("rows")
    val values = of(rows)
    if (field.path.isEmpty()) return CardValue.Items(values.map { CardValue.Num(it) })
    return CardValue.Items(
        rows.mapIndexed { n, row ->
            val fields = when (row) {
                is CardValue.Fields -> row.fields
                is CardValue.Items -> row.items.withIndex().associate { (at, item) -> at.toString() to item }
                is CardValue.Text -> characters(row.value).withIndex().associate { (at, c) -> at.toString() to CardValue.Text(c) }
                else -> emptyMap()
            }
            spend(fields.size * 4)
            CardValue.Fields(fields + (field.path to CardValue.Num(values[n])))
        },
    )
}

private fun histogram(values: List<Double>, bins: Double, min: Double?, max: Double?): CardValue {
    if (bins !in 1.0..500.0) throw CardFault("bins must be from 1 to 500")
    val low = min ?: values.minOrNull() ?: 0.0
    val high = (max ?: values.maxOrNull() ?: 1.0).let { if (it <= low) low + 1.0 else it }
    val width = (high - low) / bins
    val decimals = (1.0 - floor(log10(width))).coerceAtLeast(0.0)
    if (!(width > 0.0) || width.isInfinite() || !(decimals <= 100.0)) throw CardFault("the range cannot be cut into bins")
    val counts = IntArray(bins.toInt())
    for (value in values) {
        if (value in low..high) counts[((value - low) / width).toInt().coerceAtMost(counts.lastIndex)]++
    }
    return CardValue.Items(
        counts.mapIndexed { n, count ->
            val start = fixedText(low + n * width, decimals.toInt()).toDouble()
            pair(CardValue.Text(jsNumberText(start)), count.toDouble())
        },
    )
}

/** [sorted] is in order. */
private fun stats(sorted: List<Double>): CardValue {
    val count = sorted.size
    if (count == 0) return CardValue.Fields(STATS.associateWith { CardValue.Num(0.0) })
    val mean = sorted.sum() / count
    val middle = count / 2
    val median = if (count % 2 == 1) sorted[middle] else (sorted[middle - 1] + sorted[middle]) / 2.0
    val spread = sorted.sumOf { (it - mean) * (it - mean) } / count
    val out = listOf(count.toDouble(), sorted.first(), sorted.last(), mean, median, sqrt(spread))
    return CardValue.Fields(STATS.zip(out.map { CardValue.Num(it) }).toMap())
}

private val STATS = listOf("count", "min", "max", "mean", "median", "stdev")
