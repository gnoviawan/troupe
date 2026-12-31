package dev.usetroupe.android.core.design

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.tan

/** A room, in the units of whoever asks. */
internal class Box(val left: Double, val top: Double, val right: Double, val bottom: Double) {
    /** How far its farthest corner lies, to one side. */
    val reach: Double get() = largest(abs(left), abs(top), abs(right), abs(bottom))

    fun wider(by: Double) = Box(minOf(left, right) - by, minOf(top, bottom) - by, maxOf(left, right) + by, maxOf(top, bottom) + by)

    /** Both, and all between them. */
    fun with(other: Box?) = if (other == null) this else Box(minOf(left, other.left), minOf(top, other.top), maxOf(right, other.right), maxOf(bottom, other.bottom))
}

/** Where a point of the file lies in the picture, which is 1 on its long edge. */
internal class Matrix(val a: Double, val b: Double, val c: Double, val d: Double, val e: Double, val f: Double) {
    /** What [inner] does, and then this. */
    operator fun times(inner: Matrix) = Matrix(
        a * inner.a + c * inner.b, b * inner.a + d * inner.b,
        a * inner.c + c * inner.d, b * inner.c + d * inner.d,
        a * inner.e + c * inner.f + e, b * inner.e + d * inner.f + f,
    )

    /** At most this much longer does a line become. */
    val scale: Double get() = hypot(hypot(a, b), hypot(c, d))

    /** The room that [box] takes in the picture. */
    fun of(box: Box): Box {
        val x = listOf(a * box.left, a * box.right).flatMap { across -> listOf(c * box.top, c * box.bottom).map { across + it + e } }
        val y = listOf(b * box.left, b * box.right).flatMap { across -> listOf(d * box.top, d * box.bottom).map { across + it + f } }
        return Box(x.min(), y.min(), x.max(), y.max())
    }

    fun written() = "matrix($a $b $c $d $e $f)"

    companion object {
        val Same = Matrix(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)

        fun moved(x: Double, y: Double) = Matrix(1.0, 0.0, 0.0, 1.0, x, y)

        fun scaled(x: Double, y: Double = x) = Matrix(x, 0.0, 0.0, y, 0.0, 0.0)

        /** What `transform` says, or null when it is not to be read. */
        fun read(transform: String, meter: SvgMeter): Matrix? {
            meter.spend(transform.length * NUMBER_WORK)
            var all = Same
            var from = 0
            while (true) {
                val open = transform.indexOf('(', from)
                if (open < 0) return all.takeIf { transform.substring(from).isBlank() }
                val close = transform.indexOf(')', open)
                if (close < 0) return null
                val n = numbers(transform.substring(open + 1, close), meter)
                all *= when (transform.substring(from, open).trim(' ', ',', '\n', '\t', '\r')) {
                    "matrix" -> if (n.size == 6) Matrix(n[0], n[1], n[2], n[3], n[4], n[5]) else return null
                    "translate" -> if (n.size in 1..2) moved(n[0], n.getOrElse(1) { 0.0 }) else return null
                    "scale" -> if (n.size in 1..2) scaled(n[0], n.getOrElse(1) { n[0] }) else return null
                    "rotate" -> when (n.size) {
                        1 -> turned(n[0])
                        3 -> moved(n[1], n[2]) * turned(n[0]) * moved(-n[1], -n[2])
                        else -> return null
                    }
                    "skewX" -> if (n.size == 1) Matrix(1.0, 0.0, tan(n[0] * PI / 180), 1.0, 0.0, 0.0) else return null
                    "skewY" -> if (n.size == 1) Matrix(1.0, tan(n[0] * PI / 180), 0.0, 1.0, 0.0, 0.0) else return null
                    else -> return null
                }
                from = close + 1
            }
        }

        private fun turned(degrees: Double): Matrix {
            val angle = degrees * PI / 180
            return Matrix(cos(angle), sin(angle), -sin(angle), cos(angle), 0.0, 0.0)
        }
    }
}

/** The largest one; not a number when one of them is none, so no comparison lets it pass. */
internal fun largest(vararg values: Double): Double = values.fold(0.0) { most, value -> max(most, value) }

private val NUMBER = Regex("""[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?""")

/** Skia counts with half as many digits. Beyond this it would draw something else than what was looked at. */
private const val MOST_NUMBER = 1e9

private fun read(number: String): Double = number.toDouble().also { if (abs(it) > MOST_NUMBER) throw TooMuch() }

internal fun numbers(text: String, meter: SvgMeter): List<Double> {
    meter.spend(text.length * NUMBER_WORK)
    return NUMBER.findAll(text).map { read(it.value) }.toList()
}

/** A length such as `12`, `12px`, `50%` or `1em` in units of the file. Null when it is none. */
internal fun length(text: String, whole: Double, letter: Double, meter: SvgMeter): Double? {
    meter.spend(text.length * NUMBER_WORK)
    val value = text.trim()
    val number = NUMBER.matchAt(value, 0)?.value ?: return null
    return read(number) * when (value.substring(number.length).trim()) {
        "", "px" -> 1.0
        "%" -> whole / 100
        "em", "rem" -> letter
        "ex" -> letter / 2
        "pt" -> 4.0 / 3
        "pc" -> 16.0
        "in" -> 96.0
        "cm" -> 96 / 2.54
        "mm" -> 96 / 25.4
        else -> return null
    }
}
