package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.Decimal
import dev.usetroupe.android.core.cards.lang.isJsSpace
import kotlin.math.abs
import kotlin.math.truncate

// Numbers as English text, as `Intl.NumberFormat("en-US")` writes them: grouped digits, a currency's
// symbol and decimals, and the compact `1.2M`. Halves round away from zero on the number's shortest
// decimal form, so 1.005 to two decimals is 1.01.

/** How many decimals a number keeps. */
internal class Decimals(val min: Int, val max: Int)

/** [value] as text. [decimals] is the most it shows, and a currency always shows that many. */
internal fun format(value: Double, kind: String, decimals: Double?, currency: String?): String {
    if (value.isNaN() || value.isInfinite()) throw CardFault("value is not a finite number")
    // Not a number counts as zero, as in the desktop app.
    val asked = decimals?.let { if (it.isNaN()) 0 else truncate(it).coerceIn(0.0, 10.0).toInt() }
    fun most(default: Int) = Decimals(0, asked ?: default)
    return when (kind) {
        "currency" -> currencyCode(currency ?: "USD").let { code ->
            val places = asked ?: decimalsOf(code)
            val exact = Decimals(places, places)
            signed(value, symbol(code) + rounded(value, 0, exact.max).written(exact, groupedFrom = 4))
        }
        "percent" -> plainText(value, most(1)) + "%"
        "compact" -> compact(value, most(1), currency?.takeIf { it.isNotEmpty() }?.let(::currencyCode))
        else -> plainText(value, most(2))
    }
}

internal fun plainText(value: Double, decimals: Decimals): String =
    signed(value, rounded(value, 0, decimals.max).written(decimals, groupedFrom = 4))

private class Digits(val whole: String, val rest: String) {
    /** [groupedFrom]: the whole digits a number needs before it is grouped. */
    fun written(decimals: Decimals, groupedFrom: Int): String = buildString {
        whole.forEachIndexed { at, digit ->
            if (at > 0 && whole.length >= groupedFrom && (whole.length - at) % 3 == 0) append(',')
            append(digit)
        }
        val shown = rest.trimEnd('0').padEnd(decimals.min, '0')
        if (shown.isNotEmpty()) append('.').append(shown)
    }
}

/** The size of [value] over ten to the [shift], to [places] decimals. */
private fun rounded(value: Double, shift: Int, places: Int): Digits {
    if (value == 0.0) return Digits("0", "")
    val decimal = Decimal.shortest(abs(value)).let { Decimal(it.digits, it.point - shift) }
    val text = decimal.rounded(decimal.point + places).plain()
    return Digits(text.substringBefore('.'), text.substringAfter('.', ""))
}

/** [text] with its sign. A number that rounds to zero has none. */
private fun signed(value: Double, text: String): String = if (value < 0.0 && text.any { it in '1'..'9' }) "-$text" else text

private fun compact(value: Double, decimals: Decimals, currency: String?): String {
    val whole = if (value == 0.0) 1 else Decimal.shortest(abs(value)).point.coerceAtLeast(1)
    var group = ((whole - 1) / 3).coerceAtMost(4)
    var short = rounded(value, group * 3, decimals.max)
    if (short.whole.length > 3 && group < 4) {
        group++
        short = rounded(value, group * 3, decimals.max)
    }
    return signed(value, currency?.let(::symbol).orEmpty() + short.written(decimals, groupedFrom = 5) + listOf("", "K", "M", "B", "T")[group])
}

private fun decimalsOf(code: String): Int = when (code) {
    "BIF", "CLP", "DJF", "GNF", "ISK", "JPY", "KMF", "KRW", "PYG", "RWF", "UGX", "VND", "VUV", "XAF", "XOF", "XPF" -> 0
    "BHD", "IQD", "JOD", "KWD", "LYD", "OMR", "TND" -> 3
    else -> 2
}

/** What stands before an amount: the currency's sign, else its code and a no-break space. */
private fun symbol(code: String): String = when (code) {
    "USD" -> "$"
    "EUR" -> "€"
    "GBP" -> "£"
    "JPY" -> "¥"
    "INR" -> "₹"
    "KRW" -> "₩"
    "AUD" -> "A$"
    "BRL" -> "R$"
    "CAD" -> "CA$"
    "CNY" -> "CN¥"
    "HKD" -> "HK$"
    "ILS" -> "₪"
    "MXN" -> "MX$"
    "NZD" -> "NZ$"
    "PHP" -> "₱"
    "TWD" -> "NT$"
    "VND" -> "₫"
    "XAF" -> "FCFA\u00A0"
    "XCD" -> "EC$"
    "XXX" -> "¤"
    "XOF" -> "F\u00A0CFA\u00A0"
    "XPF" -> "CFPF\u00A0"
    else -> "$code\u00A0"
}

private val CURRENCY_NAMES = mapOf(
    "USD" to setOf("$", "DOLLAR", "DOLLARS"),
    "EUR" to setOf("€", "EURO", "EUROS"),
    "GBP" to setOf("£", "POUND", "POUNDS"),
    "JPY" to setOf("¥", "YEN"),
    "INR" to setOf("₹", "RUPEE", "RUPEES"),
    "KRW" to setOf("₩", "WON"),
)

/** The currency an agent named: a code, a sign or an English word. US dollars when it is none. */
private fun currencyCode(named: String): String {
    val upper = named.trim(::isJsSpace).uppercase()
    val words = wordsOf(upper)
    // Names first: YEN and WON are three letters too.
    CURRENCY_NAMES.entries.firstOrNull { (_, names) -> words.any { it in names } }?.let { return it.key }
    return if (upper.length == 3 && upper.all { it in 'A'..'Z' }) upper else "USD"
}
