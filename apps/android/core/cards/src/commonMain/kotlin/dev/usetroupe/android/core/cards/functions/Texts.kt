package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.isJsSpace
import dev.usetroupe.android.core.cards.lang.jsNumberText
import dev.usetroupe.android.core.cards.lang.jsRound
import dev.usetroupe.android.core.cards.lang.jsTrim
import dev.usetroupe.android.core.cards.lang.jsonText
import dev.usetroupe.android.core.cards.lang.wellFormed
import dev.usetroupe.android.core.cards.weight
import kotlin.math.abs
import kotlin.math.floor

/** Numbers and lists as text, and text changed. */
internal fun Args.textFunction(name: String): CardValue? = when (name) {
    "Format" -> CardValue.Text(format(number("value"), text("kind") ?: "number", optional("decimals"), text("currency")))
    "Join" -> {
        val field = Field(text("field").orEmpty())
        val shown = list("list").mapNotNull { item -> field.of(item)?.takeUnless { it == CardValue.Null } }
        val texts = shown.map { value ->
            if (!value.isObject) return@map textOf(value)
            spend(value.weight)
            value.jsonText()
        }
        CardValue.Text(texts.joinToString(text("sep") ?: ", ").also { spend(it.length) })
    }
    "Plural" -> {
        val n = number("n")
        val word = words("word")
        CardValue.Text("${counted(n)} ${if (abs(n) == 1.0) word else text("plural") ?: "${word}s"}")
    }
    "Pad" -> {
        val text = textOf(value("value"))
        val missing = number("length").coerceIn(0.0, 1000.0).toInt() - text.length
        val filler = text("char")?.takeIf { it.isNotEmpty() } ?: "0"
        CardValue.Text(if (missing > 0) wellFormed(filler.repeat(missing / filler.length + 1).take(missing)) + text else text)
    }
    "Upper" -> CardValue.Text(words("text").uppercase())
    "Lower" -> CardValue.Text(words("text").lowercase())
    "Trim" -> CardValue.Text(jsTrim(words("text")))
    "Capitalize" -> CardValue.Text(capitalized(words("text")))
    "Split" -> {
        val text = words("text")
        val separator = text("sep") ?: ","
        val parts = (if (separator.isEmpty()) characters(text) else text.split(separator)).map(::jsTrim).filter { it.isNotEmpty() }
        within(parts.size)
        CardValue.Items(parts.map { CardValue.Text(it) })
    }
    "Replace" -> {
        val text = words("text")
        val find = words("find")
        CardValue.Text(if (find.isEmpty()) text else replaced(text, find, words("replacement")))
    }
    "Duration" -> CardValue.Text(duration(number("seconds"), clock = text("style") == "clock"))
    "Default" -> {
        val value = value("value")
        val none = value == CardValue.Null || value == CardValue.Text("") || (value is CardValue.Num && value.value.isNaN())
        if (none) value("fallback") else value
    }
    else -> null
}

private fun Args.replaced(text: String, find: String, with: String): String {
    var found = 0
    var at = text.indexOf(find)
    while (at >= 0) {
        found++
        at = text.indexOf(find, at + find.length)
    }
    // Few letters can ask for very many.
    spend((found.toLong() * with.length).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
    return text.replace(find, with)
}

/** A count as `@Plural` writes it. */
private fun counted(n: Double): String = if (n.isInfinite()) "∞" else plainText(if (n.isNaN()) 0.0 else n, Decimals(0, 2))

/** Each word with a capital first letter. */
private fun capitalized(text: String): String = buildString(text.length) {
    var starts = true
    for (character in characters(text)) {
        val c = character[0]
        append(if (starts && (c.isLetter() || c.isSurrogate())) character.uppercase() else character)
        starts = isJsSpace(c) || c in "-(/\""
    }
}

private fun duration(seconds: Double, clock: Boolean): String {
    if (seconds.isNaN() || seconds.isInfinite()) throw CardFault("seconds is not a finite number")
    val sign = if (seconds < 0.0) "-" else ""
    val total = jsRound(abs(seconds))
    val hours = floor(total / 3600.0)
    val h = jsNumberText(hours)
    val m = floor(total % 3600.0 / 60.0).toInt()
    val s = (total % 60.0).toInt()
    fun two(n: Int) = n.toString().padStart(2, '0')
    return sign + when {
        clock && hours > 0.0 -> "$h:${two(m)}:${two(s)}"
        clock -> "$m:${two(s)}"
        hours > 0.0 -> if (m == 0) "${h}h" else "${h}h ${m}m"
        m == 0 -> "${s}s"
        s == 0 -> "${m}m"
        else -> "${m}m ${two(s)}s"
    }
}
