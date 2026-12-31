package dev.usetroupe.android.core.model.platform

/** `String.format(Locale.ROOT, "%.<places>f", value)`: 0.25 with one place is `0.3`. [value] is finite. */
expect fun fixed(value: Double, places: Int): String

/** Rounds a number as `Double.toString` writes it, such as `-0.25` or `1.5E-7`, to [places]; a 5 goes up. */
internal fun roundDigits(number: String, places: Int): String {
    val sign = if (number.startsWith('-')) "-" else ""
    val mantissa = number.removePrefix("-").substringBefore('E')
    val whole = mantissa.substringBefore('.')
    // Where the point stands once the exponent is spent. Zeros in front make room for a point further left.
    val point = whole.length + number.substringAfter('E', "0").toInt()
    val front = (1 - point).coerceAtLeast(0)
    val end = front + point + places
    val digits = ("0".repeat(front) + whole + mantissa.substringAfter('.', "")).padEnd(end + 1, '0')
    val kept = digits.take(end)
    // The last digit that is no 9 grows, and the nines after it start again.
    val grows = kept.indexOfLast { it != '9' }
    val rounded = when {
        digits[end] < '5' -> kept
        grows < 0 -> "1" + "0".repeat(end)
        else -> kept.take(grows) + (kept[grows] + 1) + "0".repeat(end - grows - 1)
    }
    return sign + rounded.dropLast(places) + if (places == 0) "" else "." + rounded.takeLast(places)
}
