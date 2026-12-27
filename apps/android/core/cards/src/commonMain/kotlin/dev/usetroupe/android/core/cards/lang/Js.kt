package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardPlan
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.isWhole
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.math.abs
import kotlin.math.floor

// The JavaScript rules the language keeps (spec 3.1), so that a card has the same values in every app.

/** JavaScript's white space and line ends. */
internal fun isJsSpace(c: Char): Boolean = when (c) {
    '\t', '\n', '\u000B', '\u000C', '\r', ' ', '\u00A0', '\u1680', '\u2028', '\u2029', '\u202F', '\u205F', '\u3000', '\uFEFF' -> true
    else -> c in '\u2000'..'\u200A'
}

internal fun jsTrim(text: String): String = text.trim(::isJsSpace)

/** `Number("…")`: not-a-number when the text is not one. */
internal fun jsNumber(text: String): Double {
    val t = jsTrim(text)
    when (t) {
        "" -> return 0.0
        "Infinity", "+Infinity" -> return Double.POSITIVE_INFINITY
        "-Infinity" -> return Double.NEGATIVE_INFINITY
    }
    if (t.length > 2 && t[0] == '0') {
        val radix = when (t[1]) {
            'x', 'X' -> 16
            'o', 'O' -> 8
            'b', 'B' -> 2
            else -> 0
        }
        if (radix != 0) {
            var n = 0.0
            for (at in 2 until t.length) {
                val digit = asciiDigit(t[at], radix)
                if (digit < 0) return Double.NaN
                n = n * radix + digit
            }
            return n
        }
    }
    return if (decimalPrefix(t) == t.length) t.toDouble() else Double.NaN
}

private fun asciiDigit(c: Char, radix: Int): Int {
    val digit = when (c) {
        in '0'..'9' -> c - '0'
        in 'a'..'f' -> c - 'a' + 10
        in 'A'..'F' -> c - 'A' + 10
        else -> return -1
    }
    return if (digit < radix) digit else -1
}

/** How much of [text] is a decimal number, from its start: `[+-] digits [. digits] [e digits]`. */
private fun decimalPrefix(text: String): Int {
    var i = 0
    fun digits(): Int {
        val start = i
        while (i < text.length && text[i] in '0'..'9') i++
        return i - start
    }
    if (i < text.length && (text[i] == '+' || text[i] == '-')) i++
    val whole = digits()
    var fraction = 0
    if (i < text.length && text[i] == '.') {
        i++
        fraction = digits()
    }
    if (whole == 0 && fraction == 0) return 0
    val end = i
    if (i < text.length && (text[i] == 'e' || text[i] == 'E')) {
        i++
        if (i < text.length && (text[i] == '+' || text[i] == '-')) i++
        if (digits() > 0) return i
    }
    return end
}

/** [text] when all of it is a decimal number, as a person types one. */
internal fun decimalOf(text: String): Double? {
    val t = jsTrim(text)
    return if (t.isNotEmpty() && decimalPrefix(t) == t.length) t.toDouble().takeUnless { it.isInfinite() } else null
}

/** `parseFloat`: the longest number at the start of [text], else not-a-number. */
internal fun jsParseFloat(text: String): Double {
    val t = text.trimStart(::isJsSpace)
    if (t.startsWith("Infinity") || t.startsWith("+Infinity")) return Double.POSITIVE_INFINITY
    if (t.startsWith("-Infinity")) return Double.NEGATIVE_INFINITY
    val end = decimalPrefix(t)
    return if (end == 0) Double.NaN else t.substring(0, end).toDouble()
}

/** `String(number)`: the shortest digits that read back the same, laid out as JavaScript does. */
internal fun jsNumberText(value: Double): String {
    if (value.isNaN()) return "NaN"
    if (value == 0.0) return "0"
    if (value.isInfinite()) return if (value > 0.0) "Infinity" else "-Infinity"
    if (value.isWhole()) return value.toLong().toString()
    val sign = if (value < 0.0) "-" else ""
    val decimal = Decimal.shortest(abs(value))
    val point = decimal.point
    if (point in -5..21) return sign + decimal.plain()
    val digits = decimal.digits
    val mantissa = if (digits.length == 1) digits else digits.substring(0, 1) + "." + digits.substring(1)
    val exponent = point - 1
    return "$sign${mantissa}e${if (exponent >= 0) "+" else "-"}${abs(exponent)}"
}

/** The spec's `toNumber`: text that is not a number is 0, and so is everything but a number, text or a flag. */
internal fun toNumber(value: CardValue): Double = when (value) {
    is CardValue.Num -> value.value
    is CardValue.Text -> jsNumber(value.value).let { if (it.isNaN()) 0.0 else it }
    is CardValue.Bool -> if (value.value) 1.0 else 0.0
    else -> 0.0
}

/** `String(value)`: null is "null", and a list joins its items with commas. */
internal fun jsText(value: CardValue): String = when (value) {
    CardValue.Null -> "null"
    is CardValue.Bool -> value.value.toString()
    is CardValue.Num -> jsNumberText(value.value)
    is CardValue.Text -> value.value
    is CardValue.Items -> buildString { appendItems(value) }
    else -> "[object Object]"
}

private fun StringBuilder.appendItems(list: CardValue.Items) {
    list.items.forEachIndexed { at, item ->
        if (at > 0) append(',')
        when (item) {
            CardValue.Null -> {}
            is CardValue.Items -> appendItems(item)
            else -> append(jsText(item))
        }
    }
}

internal fun truthy(value: CardValue): Boolean = when (value) {
    CardValue.Null -> false
    is CardValue.Bool -> value.value
    is CardValue.Num -> value.value != 0.0 && !value.value.isNaN()
    is CardValue.Text -> value.value.isNotEmpty()
    else -> true
}

/** `==`. Two lists or objects are never equal, since JavaScript compares them by identity. */
internal fun looseEquals(a: CardValue, b: CardValue): Boolean = when {
    a == CardValue.Null || b == CardValue.Null -> a == b
    a is CardValue.Num && b is CardValue.Num -> a.value == b.value
    a is CardValue.Text && b is CardValue.Text -> a.value == b.value
    a is CardValue.Bool && b is CardValue.Bool -> a.value == b.value
    a is CardValue.Num && b is CardValue.Text -> a.value == jsNumber(b.value)
    a is CardValue.Text && b is CardValue.Num -> jsNumber(a.value) == b.value
    a is CardValue.Bool -> looseEquals(CardValue.Num(toNumber(a)), b)
    b is CardValue.Bool -> looseEquals(a, CardValue.Num(toNumber(b)))
    a is CardValue.Num || a is CardValue.Text -> looseEquals(a, CardValue.Text(jsText(b)))
    b is CardValue.Num || b is CardValue.Text -> looseEquals(CardValue.Text(jsText(a)), b)
    else -> false
}

/** `Math.round`: a half goes up. */
internal fun jsRound(value: Double): Double {
    if (value.isNaN() || value.isInfinite() || value == 0.0) return value
    val floor = floor(value)
    return if (value - floor >= 0.5) floor + 1.0 else floor
}

/** [text] as a place in a list, as `a.0` writes it. */
internal fun placeOf(text: String): Int? {
    val digits = text.removePrefix("+")
    return if (digits.isNotEmpty() && digits.all { it in '0'..'9' }) digits.toIntOrNull() else null
}

/** How deep a value may nest. A deeper one is dropped, so that no walk over a value can run out of stack. */
internal const val MAX_LEVELS = 128

/** From JSON. What nests too deep is null. */
internal fun CardValue.Companion.of(json: JsonElement, levels: Int = MAX_LEVELS): CardValue = when (json) {
    JsonNull -> CardValue.Null
    is JsonPrimitive -> when {
        json.isString -> CardValue.Text(json.content)
        json.content == "true" -> CardValue.Bool(true)
        json.content == "false" -> CardValue.Bool(false)
        else -> CardValue.Num(json.content.toDoubleOrNull() ?: 0.0)
    }
    is JsonArray -> if (levels == 0) CardValue.Null else CardValue.Items(json.map { of(it, levels - 1) })
    is JsonObject -> if (levels == 0) CardValue.Null else CardValue.Fields(json.mapValues { of(it.value, levels - 1) })
}

/** As `JSON.stringify` has it: a number that is not finite is null, a component its type and props. */
internal fun CardValue.toJson(): JsonElement = when (this) {
    CardValue.Null, is CardValue.Unresolved -> JsonNull
    is CardValue.Bool -> JsonPrimitive(value)
    is CardValue.Num -> when {
        value.isWhole() -> JsonPrimitive(value.toLong())
        value.isNaN() || value.isInfinite() -> JsonNull
        else -> JsonPrimitive(value)
    }
    is CardValue.Text -> JsonPrimitive(value)
    is CardValue.Items -> JsonArray(items.map { it.toJson() })
    is CardValue.Fields -> JsonObject(fields.mapValues { it.value.toJson() })
    is CardElement -> JsonObject(
        mapOf("type" to JsonPrimitive(name), "props" to JsonObject(props.mapValues { it.value.toJson() })),
    )
    is CardPlan -> JsonObject(mapOf("steps" to JsonPrimitive(steps.size)))
    is CardValue.Bind -> JsonObject(mapOf("\$binding" to JsonPrimitive(name)))
}

/** `JSON.stringify(value)`, with numbers as JavaScript writes them. */
internal fun CardValue.jsonText(): String = buildString { appendJson(toJson()) }

private fun StringBuilder.appendJson(json: JsonElement) {
    when (json) {
        is JsonPrimitive -> {
            val number = if (json.isString) null else json.content.toDoubleOrNull()
            append(if (number == null) json.toString() else jsNumberText(number))
        }
        is JsonArray -> {
            append('[')
            json.forEachIndexed { at, item ->
                if (at > 0) append(',')
                appendJson(item)
            }
            append(']')
        }
        is JsonObject -> {
            append('{')
            var first = true
            for ((name, value) in json) {
                if (!first) append(',')
                first = false
                append(JsonPrimitive(name).toString()).append(':')
                appendJson(value)
            }
            append('}')
        }
    }
}
