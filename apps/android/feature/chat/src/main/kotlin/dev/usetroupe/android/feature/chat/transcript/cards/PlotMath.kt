package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/*
 * Where a chart puts its marks and the words beside them. The numbers are the desktop's
 * (`apps/rune/crates/ui/src/markdown/cards/plot.rs` and `round.rs`), so a card looks alike on both.
 */

/** An axis: whole steps with room for every value. */
internal data class Scale(val ticks: List<Double>) {
    private val low = ticks.first()
    private val high = ticks.last()

    /** How far along the axis [value] is, from 0 to 1. */
    fun share(value: Double): Float = ((value - low) / (high - low)).toFloat()

    companion object {
        /** Room for [values], from zero when [zero]. */
        fun over(values: List<Double>, zero: Boolean): Scale {
            val finite = values.filter(Double::isFinite)
            var low = finite.minOrNull() ?: 0.0
            var high = finite.maxOrNull() ?: 0.0
            if (zero) {
                low = min(low, 0.0)
                high = max(high, 0.0)
            }
            // Steps too small for the numbers beside them would all read as the same number.
            val most = max(abs(low), abs(high))
            if (high - low <= max(1e-7, most * 1e-6)) {
                val room = max(most * 1e-3, 1.0)
                if (zero && low >= 0.0) {
                    low = 0.0
                    high = max(high, 1.0)
                } else {
                    low -= room
                    high += room
                }
            }
            val raw = (high - low) / 4.0
            val power = 10.0.pow(floor(log10(raw)))
            val step = listOf(1.0, 2.0, 2.5, 5.0, 10.0).map { it * power }.firstOrNull { raw <= it * 1.0001 } ?: raw
            val first = floor(low / step + 1e-4)
            val last = ceil(high / step - 1e-4)
            return Scale(List((last - first).coerceIn(1.0, 12.0).toInt() + 1) { (first + it) * step })
        }
    }
}

/** Where a value's mark starts and ends on the axis. A missing value has no [to]. */
internal data class Span(val from: Double, val to: Double)

/**
 * Each series' marks at each place: from zero, or on the one before in its bar. A missing value has
 * no end, and what stands on it stands where it would have. What falls under zero hangs from it.
 */
internal fun layers(series: List<Series>, places: Int, stacked: Boolean): List<List<Span>> {
    val bars = (series.maxOfOrNull { it.bar } ?: 0) + 1
    val over = Array(bars) { DoubleArray(places) }
    val under = Array(bars) { DoubleArray(places) }
    return series.map { one ->
        List(places) { n ->
            val value = one.values.getOrNull(n)?.takeIf(Double::isFinite) ?: Double.NaN
            if (!stacked) return@List Span(0.0, value)
            val side = if (value < 0.0) under[one.bar] else over[one.bar]
            val from = side[n]
            if (value.isNaN()) return@List Span(from, value)
            side[n] += value
            Span(from, side[n])
        }
    }
}

/** How a line goes from one value to the next. */
internal enum class Curve {
    Straight,

    /** Bends without passing the values at either end of a step. */
    Smooth,

    /** Level, with a jump halfway. */
    Steps,
    ;

    fun through(points: List<Offset>): List<Offset> = buildList {
        points.firstOrNull()?.let(::add)
        for ((from, to) in points.zipWithNext()) {
            when (this@Curve) {
                Straight -> Unit
                Smooth -> for (n in 1 until BENDS) {
                    val at = n / BENDS.toFloat()
                    add(Offset(from.x + (to.x - from.x) * at, from.y + (to.y - from.y) * at * at * (3f - 2f * at)))
                }
                Steps -> {
                    val half = (from.x + to.x) / 2f
                    add(Offset(half, from.y))
                    add(Offset(half, to.y))
                }
            }
            add(to)
        }
    }

    private companion object {
        /** Enough that a bend looks round at a phone's density. */
        const val BENDS = 16
    }
}

/** The slices of a round chart as shares of a turn from the top, with [gap] left between two. */
internal fun sliceTurns(values: List<Double>, half: Boolean, gap: Float): List<Span> {
    val whole = values.sum()
    // Half a pie is a quarter turn to either side of the top.
    val turn = if (half) 0.5 else 1.0
    val between = if (values.size > 1) gap.toDouble() else 0.0
    var at = if (half) -0.25 else 0.0
    return values.map { value ->
        val start = at
        at += value / whole * turn
        Span(start, max(at - between, start + between * 0.25))
    }
}

/** The names under an axis: every how many places one stands, and whether it may take two lines. */
internal data class NameSteps(val every: Int, val wraps: Boolean)

/**
 * How the names of [count] equal places, [band] wide each, fit side by side. [widest] is the width
 * of the longest name on one line and [word] that of the longest word. Names are left out before
 * they would touch. When that leaves less than three, they are cut short instead, but never inside a
 * word that has room.
 */
internal fun nameSteps(count: Int, band: Float, widest: Float, word: Float, gap: Float): NameSteps {
    fun firstWith(wide: Float) = (1..count).firstOrNull { it * band - gap >= wide }
    val room = band - gap
    if (widest <= room) return NameSteps(1, wraps = false)
    // Words rarely fill a line, so two lines hold less than twice the room.
    if (word <= room && widest <= room * 1.7f) return NameSteps(1, wraps = true)
    firstWith(widest)?.takeIf { it * 2 < count }?.let { return NameSteps(it, wraps = false) }
    return firstWith(word)?.let { NameSteps(it, wraps = true) } ?: NameSteps(count, wraps = false)
}

/** Where a name [wide] under place [n] starts: under the middle of its place, or moved to stay between [from] and [to]. */
internal fun nameLeft(n: Int, band: Float, wide: Float, from: Float, to: Float): Float =
    ((n + 0.5f) * band - wide / 2f).coerceIn(from, max(to - wide, from))

/**
 * The places that keep their name when one in [every] does: from the first one on that leaves the
 * most names, [wide] at the most, between [from] and [to] with [gap] between them.
 */
internal fun namedPlaces(count: Int, band: Float, wide: Float, every: Int, gap: Float, from: Float, to: Float): List<Int> {
    if (every == 1) return (0 until count).toList()
    return (0 until every).map { first ->
        val kept = ArrayList<Int>()
        for (n in first until count step every) {
            val clear = kept.isEmpty() || nameLeft(kept.last(), band, wide, from, to) + wide + gap <= nameLeft(n, band, wide, from, to)
            if (clear) kept += n
        }
        kept
    }.maxBy { it.size }
}

/** The least step from [anchor] at which none of [spans], in order, comes nearer than [gap] to the next. */
internal fun tickStep(spans: List<ClosedFloatingPointRange<Float>>, anchor: Int, gap: Float): Int =
    (1..spans.size).first { step ->
        spans.filterIndexed { n, _ -> (n - anchor) % step == 0 }.zipWithNext().all { (a, b) -> a.endInclusive + gap <= b.start }
    }

/** The point at [reach] on spoke [n] of [count] around zero, the first one straight up. */
internal fun onSpoke(n: Int, count: Int, reach: Float): Offset {
    val angle = 2.0 * PI * n / count
    return Offset((reach * sin(angle)).toFloat(), (-reach * cos(angle)).toFloat())
}

/** How much of a name is past its spoke's end, from 0 for half of it to 1 for all, where the spoke points [aside]. */
private fun lean(aside: Float): Float = (aside * 1.4f).coerceIn(-1f, 1f)

/** How far a spoke of a radar reaches in [width] with the names, [wide] each, [gap] past its end. */
internal fun spokeReach(width: Float, wide: List<Float>, gap: Float): Float =
    wide.indices.minOf { n ->
        val aside = abs(onSpoke(n, wide.size, 1f).x)
        if (aside <= CENTRED) Float.MAX_VALUE else (width - wide[n] * (1f + lean(aside))) / 2f / aside - gap
    }

/**
 * Where the names of a radar's spokes stand around its centre. One beside the web starts or ends at
 * its spoke, one over or under it is centred. They keep clear of each other by moving up or down.
 */
internal fun spokeNames(sizes: List<Size>, reach: Float, gap: Float): List<Rect> {
    val count = sizes.size
    val points = List(count) { onSpoke(it, count, reach) }
    val out = Array(count) { n ->
        val (point, size) = points[n] to sizes[n]
        val aside = if (reach > 0f) point.x / reach else 0f
        var left = point.x - size.width / 2f * (1f - lean(aside))
        // The two sides never cross the middle.
        if (aside > CENTRED) left = max(left, gap / 2f)
        if (aside < -CENTRED) left = min(left, -gap / 2f - size.width)
        Rect(Offset(left, point.y - size.height / 2f), size)
    }
    /** Moves [n] up or down until it is clear of [other]. */
    fun clear(n: Int, other: Int, up: Boolean) {
        val over = if (up) out[n].bottom - out[other].top else out[other].bottom - out[n].top
        if (over > 0f) out[n] = out[n].translate(0f, if (up) -over else over)
    }

    val sides = listOf(
        (0 until count).filter { points[it].x > CENTRED * reach },
        (0 until count).filter { points[it].x < -CENTRED * reach },
    )
    for (side in sides) {
        val down = side.sortedBy { points[it].y }
        // The one furthest aside stays, and the others make room above and below it.
        val stays = down.indices.minByOrNull { abs(points[down[it]].y) } ?: continue
        for (at in stays - 1 downTo 0) clear(down[at], down[at + 1], up = true)
        for (at in stays + 1..down.lastIndex) clear(down[at], down[at - 1], up = false)
    }
    val beside = sides.flatten()
    for (n in (0 until count) - beside.toSet()) {
        for (other in beside) {
            val sameHalf = points[other].y * points[n].y >= 0f
            if (sameHalf && out[n].left < out[other].right && out[n].right > out[other].left) clear(n, other, up = points[n].y < 0f)
        }
    }
    return out.toList()
}

/** How near the middle, as a share of the reach, a spoke counts as straight up or down. */
private const val CENTRED = 0.01f
