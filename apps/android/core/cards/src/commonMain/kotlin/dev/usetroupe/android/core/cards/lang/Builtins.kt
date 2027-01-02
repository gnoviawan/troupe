package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.weight
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.pow

/** Runs the built-in function [name] (spec 3.4) on its args. The evaluator runs `@Each` itself. */
internal fun builtin(name: String, args: Map<String, CardValue>, budget: Budget): CardValue {
    val array = args["array"] ?: CardValue.Null
    val items = (array as? CardValue.Items)?.items
    return when (name) {
        "Count" -> CardValue.Num((items?.size ?: 0).toDouble())
        "First" -> items?.firstOrNull() ?: CardValue.Null
        "Last" -> items?.lastOrNull() ?: CardValue.Null
        "Sum", "Avg", "Min", "Max" -> {
            val numbers = (args["numbers"] as? CardValue.Items)?.items.orEmpty()
            if (!budget.work(numbers.size)) return CardValue.Null
            CardValue.Num(if (numbers.isEmpty()) 0.0 else reduced(name, numbers))
        }
        "Sort" -> if (items == null) array else CardValue.Items(sorted(items, args, budget))
        "Filter" -> CardValue.Items(filtered(items.orEmpty(), args, budget))
        "Round" -> {
            val factor = 10.0.pow(toNumber(args["decimals"] ?: CardValue.Null))
            each(args["number"], budget) { jsRound(it * factor) / factor }
        }
        "Abs" -> each(args["number"], budget, ::abs)
        "Floor" -> each(args["number"], budget, ::floor)
        "Ceil" -> each(args["number"], budget, ::ceil)
        else -> CardValue.Null
    }
}

private fun reduced(name: String, numbers: List<CardValue>): Double {
    var out = toNumber(numbers[0])
    for (at in 1 until numbers.size) {
        val n = toNumber(numbers[at])
        out = when (name) {
            "Min" -> if (out.isNaN() || n.isNaN()) Double.NaN else if (n < out) n else out
            "Max" -> if (out.isNaN() || n.isNaN()) Double.NaN else if (n > out) n else out
            else -> out + n
        }
    }
    return if (name == "Avg") out / numbers.size else out
}

/** A number, or each item of a list, also of the lists in it. */
private fun each(value: CardValue?, budget: Budget, of: (Double) -> Double): CardValue {
    if (value !is CardValue.Items) return CardValue.Num(of(toNumber(value ?: CardValue.Null)))
    if (!budget.work(value.items.size)) return CardValue.Null
    return CardValue.Items(value.items.map { each(it, budget, of) })
}

/** `customer.name` into an item. The item itself without a path. */
private class Path(value: CardValue?) {
    private val keys = shown(value).takeIf { it.isNotEmpty() }?.split('.')

    fun of(item: CardValue): CardValue {
        var at = item
        for (key in keys ?: return item) {
            at = when (at) {
                is CardValue.Fields -> at[key]
                is CardValue.Items -> placeOf(key)?.let { place -> at.items.getOrNull(place) }
                else -> null
            } ?: return CardValue.Null
        }
        return at
    }
}

/** As text, with nothing for null. */
private fun shown(value: CardValue?): String = if (value == null || value == CardValue.Null) "" else jsText(value)

private fun filtered(items: List<CardValue>, args: Map<String, CardValue>, budget: Budget): List<CardValue> {
    val path = Path(args["field"])
    val value = args["value"] ?: CardValue.Null
    val operator = args["operator"]?.takeUnless { it == CardValue.Null }?.let(::jsText) ?: "=="
    val text = if (operator == "contains") shown(value) else ""
    return items.filter { item ->
        val held = path.of(item)
        if (!budget.work(1 + held.weight + if (held is CardValue.Items) value.weight else 0)) return@filter false
        when (operator) {
            "==" -> looseEquals(held, value)
            "!=" -> !looseEquals(held, value)
            ">" -> toNumber(held) > toNumber(value)
            "<" -> toNumber(held) < toNumber(value)
            ">=" -> toNumber(held) >= toNumber(value)
            "<=" -> toNumber(held) <= toNumber(value)
            "contains" -> text in shown(held)
            else -> false
        }
    }
}

/** What an item is sorted by. */
private class Key(val item: CardValue, val value: CardValue) {
    val numeric: Boolean = when (value) {
        is CardValue.Num -> true
        is CardValue.Text -> value.value.isNotEmpty() && !jsNumber(value.value).isNaN()
        else -> false
    }
    val number: Double = toNumber(value)
    val text: Collated by lazy(LazyThreadSafetyMode.NONE) { Collated(shown(value)) }

    fun compareTo(other: Key): Double {
        if (!numeric || !other.numeric) return text.compareTo(other.text).toDouble()
        return (number - other.number).let { if (it.isNaN()) 0.0 else it }
    }
}

private fun sorted(items: List<CardValue>, args: Map<String, CardValue>, budget: Budget): List<CardValue> {
    val path = Path(args["field"])
    val keys = items.map { Key(it, path.of(it)) }
    var weight = 0L
    for (key in keys) weight += 1 + key.value.weight
    // A comparison reads both keys, and there are about sixteen for an item of a long list.
    if (!budget.work((weight * 16).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())) return emptyList()
    val sign = if (shown(args["direction"]) == "desc") -1.0 else 1.0
    return mergeSorted(keys) { a, b -> sign * a.compareTo(b) > 0.0 }.map { it.item }
}

/** Stable, and safe with an order that contradicts itself, as numbers among words can. */
private fun <T> mergeSorted(items: List<T>, after: (T, T) -> Boolean): List<T> {
    if (items.size < 2) return items
    val left = mergeSorted(items.subList(0, items.size / 2), after)
    val right = mergeSorted(items.subList(items.size / 2, items.size), after)
    val out = ArrayList<T>(items.size)
    var l = 0
    var r = 0
    while (l < left.size && r < right.size) out += if (after(left[l], right[r])) right[r++] else left[l++]
    while (l < left.size) out += left[l++]
    while (r < right.size) out += right[r++]
    return out
}

/**
 * Text to compare close to `localeCompare` in the root locale: spaces and punctuation, then digits,
 * then letters whatever their case and accents. Accents and then case, small first, break ties.
 */
internal class Collated(private val text: String) : Comparable<Collated> {
    private val folded: String = decomposed(text).let { plain -> buildString { for (c in plain) append(c.lowercase()) } }
    private val letters: String = folded.filterNot { it in '\u0300'..'\u036F' }

    override fun compareTo(other: Collated): Int {
        for (at in 0 until minOf(letters.length, other.letters.length)) {
            val a = letters[at]
            val b = other.letters[at]
            if (a != b) return (rank(a) compareTo rank(b)).let { if (it != 0) it else a compareTo b }
        }
        val byLetters = letters.length compareTo other.letters.length
        if (byLetters != 0) return byLetters
        val byAccents = folded compareTo other.folded
        return if (byAccents != 0) byAccents else other.text compareTo text
    }

    private fun rank(c: Char): Int = when (c.category) {
        CharCategory.DECIMAL_DIGIT_NUMBER, CharCategory.OTHER_NUMBER -> 1
        CharCategory.LETTER_NUMBER, CharCategory.COMBINING_SPACING_MARK -> 2
        else -> if (c.isLetter()) 2 else 0
    }
}

/** [text] with each accent as a character of its own (Unicode's NFD). */
internal expect fun decomposed(text: String): String
