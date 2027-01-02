package dev.usetroupe.android.core.cards.lang

import kotlin.math.abs
import kotlin.math.roundToLong

/**
 * A number above zero as decimal digits: `0.` and [digits], times ten to the [point]. Platforms do
 * not agree on the shortest text of a Double and common Kotlin cannot write its exact digits, so
 * both are worked out here.
 */
internal class Decimal(val digits: String, val point: Int) {
    /** The first [count] digits, a half rounded away from zero. [count] may be zero or less. */
    fun rounded(count: Int): Decimal {
        if (count >= digits.length) return this
        if (count < 0) return Decimal("0", 1)
        if (digits[count] < '5') return if (count == 0) Decimal("0", 1) else Decimal(digits.substring(0, count), point)
        return above(count)
    }

    /** The first [count] digits, one up in the last. */
    fun above(count: Int): Decimal {
        val kept = digits.substring(0, count).toCharArray()
        for (at in kept.indices.reversed()) {
            if (kept[at] != '9') {
                kept[at] = kept[at] + 1
                return Decimal(kept.concatToString(), point)
            }
            kept[at] = '0'
        }
        return Decimal("1" + kept.concatToString(), point + 1)
    }

    fun toDouble(): Double = "0.${digits}e$point".toDouble()

    /** All the digits with no exponent: `0.00012`, `1200`. */
    fun plain(): String = when {
        point <= 0 -> "0." + "0".repeat(-point) + digits
        point >= digits.length -> digits + "0".repeat(point - digits.length)
        else -> digits.substring(0, point) + "." + digits.substring(point)
    }

    companion object {
        /** Every digit of [value], which is above zero and finite. */
        fun exact(value: Double): Decimal {
            val bits = value.toRawBits()
            val raw = ((bits ushr 52) and 0x7FF).toInt()
            var mantissa = (bits and 0xFFFFFFFFFFFFFL) or (if (raw == 0) 0L else 0x10000000000000L)
            var exponent = (if (raw == 0) 1 else raw) - 1075
            val twos = mantissa.countTrailingZeroBits()
            mantissa = mantissa shr twos
            exponent += twos
            val number = Limbs(mantissa)
            if (exponent >= 0) number.scale(2, 29, exponent) else number.scale(5, 12, -exponent)
            val digits = number.toString()
            return Decimal(digits.trimEnd('0'), digits.length - maxOf(0, -exponent))
        }

        /** The fewest digits that read back as [value], which is above zero and finite. */
        fun shortest(value: Double): Decimal {
            // A short decimal is `count / power` exactly, and the first power that works is the shortest.
            var power = 1.0
            for (places in 0..22) {
                val scaled = value * power
                if (scaled >= EXACT_COUNTS) break
                val count = scaled.roundToLong()
                if (count > 0 && count / power == value) {
                    val digits = count.toString()
                    return Decimal(digits.trimEnd('0'), digits.length - places)
                }
                power *= 10.0
            }
            val all = exact(value)
            for (count in 1..17) {
                val near = all.rounded(count)
                if (near.toDouble() == value) return near.trimmed()
                // Below a power of two the numbers lie closer together than above it.
                if (count < all.digits.length) {
                    val above = all.above(count)
                    if (above.toDouble() == value) return above.trimmed()
                }
            }
            return all.rounded(17).trimmed()
        }

        /** Two to the 51st: a product below it is off by less than a half. */
        private const val EXACT_COUNTS = 2_251_799_813_685_248.0
    }

    private fun trimmed(): Decimal = Decimal(digits.trimEnd('0'), point)
}

/** A whole number of any size, nine decimal digits to a limb, the lowest first. */
private class Limbs(value: Long) {
    private var limbs = IntArray(8)
    private var size = 0

    init {
        var rest = value
        while (rest > 0) {
            limbs[size++] = (rest % LIMB).toInt()
            rest /= LIMB
        }
    }

    /** Multiplies by [base] to the [power], [step] of them at a time. */
    fun scale(base: Int, step: Int, power: Int) {
        var whole = 1
        repeat(step) { whole *= base }
        repeat(power / step) { multiply(whole) }
        var rest = 1
        repeat(power % step) { rest *= base }
        multiply(rest)
    }

    private fun multiply(by: Int) {
        var carry = 0L
        for (at in 0 until size) {
            val next = limbs[at].toLong() * by + carry
            limbs[at] = (next % LIMB).toInt()
            carry = next / LIMB
        }
        if (carry > 0) {
            if (size == limbs.size) limbs = limbs.copyOf(size * 2)
            limbs[size++] = carry.toInt()
        }
    }

    override fun toString(): String = buildString {
        append(limbs[size - 1])
        for (at in size - 2 downTo 0) append(limbs[at].toString().padStart(9, '0'))
    }

    private companion object {
        const val LIMB = 1_000_000_000L
    }
}

/** [value] to [places] decimals, a half away from zero, as JavaScript's `toFixed` writes it. */
internal fun fixedText(value: Double, places: Int): String {
    val zero = if (places > 0) "0." + "0".repeat(places) else "0"
    if (value == 0.0) return zero
    val exact = Decimal.exact(abs(value))
    val rounded = exact.rounded(exact.point + places)
    if (rounded.digits == "0") return zero
    val text = rounded.plain()
    val shown = if (places == 0) text else {
        val dot = text.indexOf('.')
        if (dot < 0) text + "." + "0".repeat(places) else text.padEnd(dot + 1 + places, '0')
    }
    return if (value < 0.0) "-$shown" else shown
}
