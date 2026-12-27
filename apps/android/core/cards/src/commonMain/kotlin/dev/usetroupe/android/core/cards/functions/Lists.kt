package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.jsNumberText
import dev.usetroupe.android.core.cards.lang.jsonText
import dev.usetroupe.android.core.cards.lang.wellFormed
import dev.usetroupe.android.core.cards.weight
import kotlin.math.ceil
import kotlin.math.truncate

/** Lists held in `$state`: copies with items added, dropped, changed, cut and mixed. */
internal fun Args.listFunction(name: String): CardValue? = when (name) {
    "Append" -> joined(list("list"), listOf(value("item")))
    "Prepend" -> joined(listOf(value("item")), list("list"))
    "Concat" -> joined(list("list"), list("more"))
    "Remove" -> {
        val field = Field(words("field"))
        val value = value("value")
        CardValue.Items(list("list").filterNot { matches(it, field, value) })
    }
    "RemoveAt" -> {
        val list = list("list")
        val index = truncate(number("index"))
        val at = if (index < 0.0) list.size + index else index
        CardValue.Items(list.filterIndexed { n, _ -> n.toDouble() != at })
    }
    "Update" -> updated(Field(words("field")), value("value"), words("setField"), value("setValue"))
    "Toggle" -> {
        val list = list("list")
        val item = value("item")
        val rest = list.filterNot { same(it, item) }
        if (rest.size < list.size) CardValue.Items(rest) else joined(list, listOf(item))
    }
    "Includes" -> {
        val item = value("item")
        val text = text("list")
        CardValue.Bool(
            when {
                text == null -> list("list").any { same(it, item) }
                item == CardValue.Null -> false
                else -> textOf(item) in text
            },
        )
    }
    "Find" -> {
        val field = Field(words("field"))
        val value = value("value")
        list("list").firstOrNull { matches(it, field, value) } ?: CardValue.Null
    }
    "IndexOf" -> {
        val item = value("item")
        CardValue.Num(list("list").indexOfFirst { same(it, item) }.toDouble())
    }
    "Take" -> {
        val list = list("list")
        val n = truncate(number("n"))
        val range = if (n >= 0.0) span(list.size, 0.0, n) else span(list.size, n, null)
        CardValue.Items(list.slice(range))
    }
    "Slice" -> {
        val start = number("start")
        val end = optional("end")
        when (val text = text("list")) {
            null -> list("list").let { CardValue.Items(it.slice(span(it.size, start, end))) }
            else -> CardValue.Text(wellFormed(text.substring(span(text.length, start, end))))
        }
    }
    "Unique" -> {
        val seen = HashSet<String>()
        CardValue.Items(list("list").filter { seen.add(if (it.isObject) identity(it) else "=" + textOf(it)) })
    }
    "Reverse" -> CardValue.Items(list("list").reversed())
    "Range" -> range(number("start"), number("end"), optional("step") ?: 1.0)
    "Pick" -> list("list").let { if (it.isEmpty()) CardValue.Null else it[drawn(it.size)] }
    "Shuffle" -> {
        val list = list("list").toMutableList()
        for (n in list.lastIndex downTo 1) {
            val other = drawn(n + 1)
            list[n] = list[other].also { list[other] = list[n] }
        }
        CardValue.Items(list)
    }
    "Flatten" -> {
        val out = ArrayList<CardValue>()
        for (item in list("list")) {
            if (item is CardValue.Items) {
                within(out.size + item.items.size)
                out += item.items
            } else {
                out += item
            }
        }
        within(out.size)
        CardValue.Items(out)
    }
    "Chunk" -> {
        val list = list("list")
        val size = truncate(number("size"))
        if (!(size >= 1.0)) throw CardFault("size must be 1 or more")
        CardValue.Items(list.chunked(size.toInt()) { CardValue.Items(it.toList()) })
    }
    else -> null
}

private fun Args.updated(field: Field, value: CardValue, name: String, to: CardValue): CardValue = CardValue.Items(
    list("list").map { item ->
        if (item is CardValue.Fields && matches(item, field, value)) {
            spend(item.fields.size)
            CardValue.Fields(item.fields + (name to to))
        } else {
            item
        }
    },
)

/** A place among [count], at random. */
private fun Args.drawn(count: Int): Int = (world.random() * count).toInt().coerceAtMost(count - 1)

private fun joined(first: List<CardValue>, second: List<CardValue>): CardValue {
    within(first.size + second.size)
    return CardValue.Items(first + second)
}

/** A text that two lists or objects share exactly when they are the same by [Args.same]. */
private fun Args.identity(value: CardValue): String {
    spend(value.weight)
    return buildString { appendIdentity(value) }
}

private fun StringBuilder.appendIdentity(value: CardValue) {
    fun word(text: String) = append(text.length).append(':').append(text)
    when (value) {
        is CardValue.Text -> word(value.value)
        is CardValue.Num -> word(jsNumberText(value.value))
        is CardValue.Items -> {
            append('[')
            for (item in value.items) appendIdentity(item)
            append(']')
        }
        is CardValue.Fields -> {
            append('{')
            for ((name, held) in value.fields.entries.sortedBy { it.key }) {
                word(name)
                appendIdentity(held)
            }
            append('}')
        }
        is CardElement -> append('<').append(value.jsonText()).append('>')
        else -> append('=').append(value.jsonText())
    }
}

/** Where [start] up to [end] falls in [size] items. A negative place counts from the end. */
private fun span(size: Int, start: Double, end: Double?): IntRange {
    fun at(place: Double): Int {
        val whole = truncate(place)
        return if (whole < 0.0) (size + whole).coerceAtLeast(0.0).toInt() else whole.toInt().coerceAtMost(size)
    }
    val from = at(start)
    return from until maxOf(from, end?.let(::at) ?: size)
}

private fun range(start: Double, end: Double, step: Double): CardValue {
    if (step == 0.0 || step.isNaN() || step.isInfinite()) throw CardFault("step must be a non-zero number")
    // Not a number and less than zero are both none.
    val count = ceil((end - start) / step).toInt().coerceAtLeast(0)
    within(count)
    val whole = truncate(start) == start && truncate(step) == step
    return CardValue.Items(List(count) { at -> (start + at * step).let { CardValue.Num(if (whole) it else cleaned(it)) } })
}
