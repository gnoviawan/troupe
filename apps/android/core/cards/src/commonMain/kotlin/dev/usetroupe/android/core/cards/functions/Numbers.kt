package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.Decimal
import dev.usetroupe.android.core.cards.lang.jsRound
import dev.usetroupe.android.core.cards.lang.jsTrim
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.expm1
import kotlin.math.floor
import kotlin.math.ln1p
import kotlin.math.pow
import kotlin.math.sqrt
import kotlin.math.truncate

/** Arithmetic, units and colours. */
internal fun Args.numberFunction(name: String): CardValue? = when (name) {
    "Pow" -> {
        val base = number("base")
        val exponent = number("exponent")
        // JavaScript has no answer for 1 to an unbounded power, and C says 1.
        finite(if (abs(base) == 1.0 && exponent.isInfinite()) Double.NaN else base.pow(exponent))
    }
    "Sqrt" -> number("number").let { if (it < 0.0) CardValue.Null else finite(sqrt(it)) }
    "Random" -> random(number("min"), number("max"), whole = value("integer") == CardValue.Bool(true))
    "Clamp" -> {
        val a = number("min")
        val b = number("max")
        finite(number("number").coerceAtLeast(minOf(a, b)).coerceAtMost(maxOf(a, b)))
    }
    "Percent" -> number("total").let { if (it == 0.0) CardValue.Num(0.0) else finite(number("part") / it * 100.0) }
    "Lerp" -> number("a").let { finite(it + (number("b") - it) * number("t")) }
    "Allocate" -> {
        val weights = list("weights").map { (it as? CardValue.Num)?.value ?: Double.NaN }
        if (weights.isEmpty() || weights.any { !(it >= 0.0) || it.isInfinite() }) throw CardFault("weights must be zero or more")
        allocate(number("total"), weights, optional("decimals"))
    }
    "Payment" -> payment(number("principal"), number("rate"), number("periods"), decimal = text("rateUnit") == "decimal")
    "Convert" -> convert(number("value"), words("from"), words("to"))
    "MixColor" -> {
        val to = channels(words("to"))
        val share = number("t").coerceIn(0.0, 1.0)
        val mixed = channels(words("from")).mapIndexed { n, from -> jsRound(from + (to[n] - from) * share).toInt().toString(16).padStart(2, '0') }
        CardValue.Text(mixed.joinToString("", prefix = "#"))
    }
    else -> null
}

private fun Args.random(a: Double, b: Double, whole: Boolean): CardValue {
    if (!(a - a == 0.0) || !(b - b == 0.0)) throw CardFault("min and max must be numbers")
    val low = minOf(a, b)
    val high = maxOf(a, b)
    if (!whole) return CardValue.Num(low + world.random() * (high - low))
    val first = ceil(low)
    val last = floor(high)
    if (first > last) throw CardFault("no whole number between min and max")
    return CardValue.Num(first + floor(world.random() * (last - first + 1.0)))
}

/** [value] without the digits that binary fractions add past the twelfth: 0.1 * 3 is 0.3. */
internal fun cleaned(value: Double): Double {
    if (value.isNaN() || value.isInfinite() || value == 0.0) return value
    val short = Decimal.exact(abs(value)).rounded(12).toDouble()
    return if (value < 0.0) -short else short
}

/**
 * [total] split by [weights], rounded so that the parts still add up to it: what is left over goes
 * to the largest remainders.
 */
private fun allocate(total: Double, weights: List<Double>, decimals: Double?): CardValue {
    val sum = weights.sum()
    if (sum == 0.0) return CardValue.Items(weights.map { CardValue.Num(0.0) })
    val places = decimals?.takeUnless { it.isNaN() || it.isInfinite() } ?: 2.0
    val scale = 10.0.pow(jsRound(places).coerceIn(0.0, 6.0).toInt())
    val units = jsRound(abs(total) * scale)
    val exact = weights.map { units * it / sum }
    val parts = exact.map { floor(it) }.toMutableList()
    var left = units - parts.sum()
    for (n in exact.indices.sortedByDescending { exact[it] - truncate(exact[it]) }) {
        if (!(left > 0.0)) break
        parts[n] += 1.0
        left -= 1.0
    }
    return CardValue.Items(parts.map { CardValue.Num((if (total < 0.0) -it else it) / scale) })
}

private fun payment(principal: Double, rate: Double, periods: Double, decimal: Boolean): CardValue {
    if (!(periods > 0.0)) throw CardFault("periods must be positive")
    val each = if (decimal) rate else rate / 100.0
    if (each <= -1.0) throw CardFault("rate must exceed -100%")
    return finite(if (each == 0.0) principal / periods else principal * each / -expm1(-periods * ln1p(each)))
}

/** [size] is how many of the kind's base unit (m, kg, l, m/s, m²) one is. */
private class Measure(val kind: String, val size: Double)

private val UNITS: Map<String, Measure> = buildMap {
    fun of(kind: String, vararg units: Pair<String, Double>) = units.forEach { (name, size) -> put(name, Measure(kind, size)) }
    of("length", "mm" to 0.001, "cm" to 0.01, "m" to 1.0, "km" to 1000.0, "in" to 0.0254, "ft" to 0.3048, "yd" to 0.9144, "mi" to 1609.344)
    of("mass", "mg" to 1e-6, "g" to 0.001, "kg" to 1.0, "oz" to 0.028349523125, "lb" to 0.45359237, "st" to 6.35029318)
    of(
        "volume",
        "ml" to 0.001,
        "l" to 1.0,
        "tsp" to 0.00492892159375,
        "tbsp" to 0.0147867647812,
        "floz" to 0.0295735295625,
        "cup" to 0.2365882365,
        "pt" to 0.473176473,
        "qt" to 0.946352946,
        "gal" to 3.785411784,
    )
    of("speed", "m/s" to 1.0, "km/h" to 1.0 / 3.6, "mph" to 0.44704, "kn" to 0.514444)
    of("area", "m2" to 1.0, "km2" to 1e6, "ft2" to 0.09290304, "ha" to 10000.0, "acre" to 4046.8564224)
}

private fun convert(value: Double, from: String, to: String): CardValue {
    val a = jsTrim(from).lowercase()
    val b = jsTrim(to).lowercase()
    val celsius = when (a) {
        "c" -> value
        "f" -> (value - 32.0) * 5.0 / 9.0
        "k" -> value - 273.15
        else -> null
    }
    if (celsius != null) {
        when (b) {
            "c" -> return finite(celsius)
            "f" -> return finite(celsius * 9.0 / 5.0 + 32.0)
            "k" -> return finite(celsius + 273.15)
        }
    }
    val one = UNITS[a]
    val other = UNITS[b]
    if (one == null || other == null || one.kind != other.kind) throw CardFault("cannot convert $from to $to")
    return finite(value * one.size / other.size)
}

/** The three channels of `#rgb` or `#rrggbb`, with or without the `#`. */
private fun channels(color: String): List<Double> {
    val hex = jsTrim(color).removePrefix("#")
    if ((hex.length != 3 && hex.length != 6) || hex.any { it !in '0'..'9' && it !in 'a'..'f' && it !in 'A'..'F' }) {
        throw CardFault("not a hex color: $color")
    }
    return if (hex.length == 3) hex.map { (it.digitToInt(16) * 17).toDouble() } else hex.chunked(2).map { it.toInt(16).toDouble() }
}
