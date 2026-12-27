package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardWorld
import dev.usetroupe.android.core.cards.lang.Budget
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.isJsSpace
import dev.usetroupe.android.core.cards.lang.jsNumberText
import dev.usetroupe.android.core.cards.lang.jsText
import dev.usetroupe.android.core.cards.lang.placeOf
import dev.usetroupe.android.core.cards.weight

// The functions a card's program calls to work its numbers, text, dates and rows out, each named and
// typed in lists/tool.json. A program gives the same results here as in the desktop app.

/** The longest list a function returns. */
private const val MAX_ITEMS = 10_000

/** Runs `@name(args)`. The args are checked by then. Throws a [CardFault] when it has no answer. */
internal fun callFunction(world: CardWorld, name: String, args: Map<String, CardValue>, budget: Budget): CardValue {
    val given = Args(args, world, budget)
    for (value in args.values) given.spend((value as? CardValue.Items)?.items?.size ?: ((value as? CardValue.Text)?.value?.length ?: 1))
    return given.listFunction(name)
        ?: given.numberFunction(name)
        ?: given.textFunction(name)
        ?: given.dateFunction(name)
        ?: given.dataFunction(name)
        ?: throw CardFault("no implementation of @$name")
}

internal class Args(private val given: Map<String, CardValue>, val world: CardWorld, private val budget: Budget) {
    fun optional(name: String): Double? = (given[name] as? CardValue.Num)?.value

    fun number(name: String): Double = optional(name) ?: throw CardFault("$name is not a number")

    fun text(name: String): String? = (given[name] as? CardValue.Text)?.value

    fun words(name: String): String = text(name) ?: throw CardFault("$name is not text")

    fun list(name: String): List<CardValue> = (given[name] as? CardValue.Items)?.items ?: throw CardFault("$name is not a list")

    fun value(name: String): CardValue = given[name] ?: CardValue.Null

    /** Counts work beyond a look at each item. */
    fun spend(units: Int) {
        if (!budget.work(units)) throw CardFault("the page took too long")
    }

    /** [jsText], counted. */
    fun textOf(value: CardValue): String {
        spend(value.weight)
        return jsText(value)
    }

    /** Equal by value. A number equals its text, since an id from an input is often text. */
    fun same(a: CardValue, b: CardValue): Boolean {
        spend(minOf(a.weight, b.weight))
        return alike(a, b)
    }

    private fun alike(a: CardValue, b: CardValue): Boolean = when {
        a is CardValue.Num && b is CardValue.Num -> a.value == b.value
        a is CardValue.Num && b is CardValue.Text -> jsNumberText(a.value) == b.value
        a is CardValue.Text && b is CardValue.Num -> a.value == jsNumberText(b.value)
        a is CardValue.Items && b is CardValue.Items ->
            a.items.size == b.items.size && a.items.indices.all { alike(a.items[it], b.items[it]) }
        a is CardValue.Fields && b is CardValue.Fields ->
            a.fields.size == b.fields.size && a.fields.all { (name, value) -> b[name]?.let { alike(value, it) } == true }
        else -> a == b
    }

    /** Whether [field] of [item] is there and equals [value]. */
    fun matches(item: CardValue, field: Field, value: CardValue): Boolean = field.of(item)?.let { same(it, value) } == true
}

internal fun finite(value: Double): CardValue =
    if (value.isNaN() || value.isInfinite()) throw CardFault("the result is not a finite number") else CardValue.Num(value)

/** Refuses a list of [count] items when that is too many. */
internal fun within(count: Int) {
    if (count > MAX_ITEMS) throw CardFault("more than $MAX_ITEMS items")
}

/** A field of an item, with dots for one inside another. Empty for the item itself. */
internal class Field(val path: String) {
    private val keys = if (path.isEmpty()) emptyList() else path.split('.')

    fun of(item: CardValue): CardValue? {
        var at = item
        for ((index, key) in keys.withIndex()) {
            at = when (val held = at) {
                is CardValue.Fields -> held[key] ?: return null
                is CardValue.Items -> {
                    if (key == "length") {
                        return if (index == keys.lastIndex) CardValue.Num(held.items.size.toDouble()) else null
                    }
                    placeOf(key)?.takeIf { it.toString() == key }?.let { held.items.getOrNull(it) } ?: return null
                }
                else -> return null
            }
        }
        return at
    }
}

internal val CardValue.isObject: Boolean
    get() = this is CardValue.Items || this is CardValue.Fields || this is CardElement

/** The characters of a text. One outside the first plane of Unicode is a pair of `Char`s. */
internal fun characters(text: String): List<String> {
    val out = ArrayList<String>(text.length)
    var at = 0
    while (at < text.length) {
        val end = if (text[at].isHighSurrogate() && at + 1 < text.length && text[at + 1].isLowSurrogate()) at + 2 else at + 1
        out += text.substring(at, end)
        at = end
    }
    return out
}

internal fun digits(text: String): Double? = if (text.isNotEmpty() && text.all { it in '0'..'9' }) text.toDouble() else null

/** The words between white space and [also]. */
internal fun wordsOf(text: String, also: Char? = null): List<String> {
    val out = ArrayList<String>()
    var start = -1
    for (at in 0..text.length) {
        val inside = at < text.length && !isJsSpace(text[at]) && text[at] != also
        if (inside && start < 0) start = at
        if (!inside && start >= 0) {
            out += text.substring(start, at)
            start = -1
        }
    }
    return out
}
