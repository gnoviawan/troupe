package dev.usetroupe.android.core.cards.forms

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.lang.isJsSpace
import dev.usetroupe.android.core.cards.lang.jsNumberText
import dev.usetroupe.android.core.cards.lang.jsParseFloat
import dev.usetroupe.android.core.cards.lang.jsText
import dev.usetroupe.android.core.cards.lang.jsTrim
import dev.usetroupe.android.core.cards.lang.toNumber

/**
 * What is wrong with [value] by a field's [rules], `{required: true, email: true, maxLength: 80}`
 * (spec 5.4), in the words of the first rule that fails. Null when it passes them all.
 */
internal fun problemOf(value: CardValue, rules: CardValue?): String? {
    for ((kind, arg) in (rules as? CardValue.Fields)?.fields.orEmpty()) {
        if (arg == CardValue.Null || arg == CardValue.Bool(false)) continue
        // `required: true` has no argument, and so no bound.
        val bound = if (arg == CardValue.Bool(true)) Double.NaN else toNumber(arg)
        broken(kind, value, arg, bound)?.let { return it }
    }
    return null
}

private fun broken(kind: String, value: CardValue, arg: CardValue, bound: Double): String? {
    val empty = value.isEmpty()
    if (kind == "required") {
        val unticked = value is CardValue.Fields && value.fields.values.all { it == CardValue.Bool(false) }
        return if (empty) "This field is required" else if (unticked) "At least one option is required" else null
    }
    if (empty) return null
    val text = (value as? CardValue.Text)?.value
    return when (kind) {
        "email" -> "Please enter a valid email".takeUnless { text != null && isEmail(text) }
        "url" -> "Please enter a valid URL".takeUnless { text != null && isUrl(text) }
        "numeric" -> "Must be a number".takeUnless {
            if (value is CardValue.Num) !value.value.isNaN() else text != null && !jsParseFloat(text).isNaN()
        }
        "min", "max" -> {
            val number = if (value is CardValue.Num) value.value else jsParseFloat(jsText(value))
            when {
                number.isNaN() -> null
                kind == "min" -> "Must be at least ${jsNumberText(bound)}".takeUnless { number >= bound }
                else -> "Must be no more than ${jsNumberText(bound)}".takeUnless { number <= bound }
            }
        }
        "minLength" -> "Must be at least ${jsNumberText(bound)} characters".takeUnless { text == null || text.length >= bound }
        "maxLength" -> "Must be no more than ${jsNumberText(bound)} characters".takeUnless { text == null || text.length <= bound }
        "pattern" -> {
            val pattern = (arg as? CardValue.Text)?.value
            "Invalid format".takeIf { text != null && pattern != null && Pattern.of(pattern)?.isIn(text) == false }
        }
        else -> null
    }
}

private fun CardValue.isEmpty(): Boolean = when (this) {
    CardValue.Null -> true
    is CardValue.Text -> value.isEmpty()
    is CardValue.Items -> items.isEmpty()
    is CardValue.Fields -> fields["value"]?.isEmpty() ?: fields.isEmpty()
    else -> false
}

/** Something, one `@`, and a name with a dot inside it. */
private fun isEmail(text: String): Boolean {
    val at = text.indexOf('@')
    if (at < 1 || text.indexOf('@', at + 1) >= 0 || text.any(::isJsSpace)) return false
    val host = text.substring(at + 1)
    val dot = host.lastIndexOf('.', host.length - 2)
    return dot >= 1
}

private val SPECIAL = setOf("http", "https", "ws", "wss", "ftp")

/** Whether [text] is an address a card may open: a whole one, of the web. */
internal fun isWeb(text: String): Boolean = isUrl(jsTrim(text)) && schemeOf(jsTrim(text)).let { it == "http" || it == "https" }

private fun schemeOf(text: String): String? {
    val scheme = text.substringBefore(':', "")
    val named = scheme.isNotEmpty() && scheme[0].isAsciiLetter() && scheme.all { it.isAsciiLetter() || it in '0'..'9' || it in "+-." }
    return if (named) scheme.lowercase() else null
}

private fun Char.isAsciiLetter(): Boolean = this in 'a'..'z' || this in 'A'..'Z'

/** Whether the URL standard reads [given] as a whole address, with a host that can exist. */
internal fun isUrl(given: String): Boolean {
    val text = given.trim { it <= ' ' }.filterNot { it == '\t' || it == '\n' || it == '\r' }
    val scheme = schemeOf(text) ?: return false
    val rest = text.substring(scheme.length + 1)
    val special = scheme in SPECIAL
    val slash = { c: Char -> c == '/' || (special && c == '\\') }
    if (!special && !rest.startsWith("//")) return true
    val authority = (if (special) rest.trimStart(slash) else rest.substring(2)).takeWhile { !slash(it) && it != '?' && it != '#' }
    val place = authority.substringAfterLast('@')
    if (place.startsWith('[')) {
        val end = place.indexOf(']')
        return end > 0 && isIpv6(place.substring(1, end)) && isPort(place.substring(end + 1))
    }
    val host = place.substringBefore(':')
    if (host.isEmpty()) return !special && place.isEmpty()
    return isPort(place.substring(host.length)) && (if (special) isHost(host) else host.none { it <= ' ' || it in "<>[\\]^|" })
}

/** Nothing, or `:` and a number of two bytes. */
private fun isPort(text: String): Boolean {
    if (text.isEmpty()) return true
    val digits = text.drop(1).trimStart('0')
    return text[0] == ':' && digits.length <= 5 && digits.all { it in '0'..'9' } && (digits.ifEmpty { "0" }).toInt() <= 65_535
}

private fun isHost(host: String): Boolean {
    if (host.any { it <= ' ' || it == '\u007F' || it in "%<>[\\]^|" }) return false
    val parts = host.removeSuffix(".").split('.')
    // A name that ends in a number has to be an address of four.
    if (parts.last().isEmpty() || parts.last().any { it !in '0'..'9' }) return true
    if (parts.size > 4 || parts.any { part -> part.length !in 1..10 || part.any { it !in '0'..'9' } }) return false
    // The last one stands for all the bytes that the others leave.
    return parts.dropLast(1).all { it.toLong() <= 255 } && parts.last().toLong() < (1L shl (8 * (5 - parts.size)))
}

private fun isIpv6(text: String): Boolean {
    val halves = text.split("::")
    if (halves.size > 2) return false
    val groups = halves.flatMap { if (it.isEmpty()) emptyList() else it.split(':') }
    if (groups.any { group -> group.length !in 1..4 || group.any { it !in '0'..'9' && it !in 'a'..'f' && it !in 'A'..'F' } }) return false
    return if (halves.size == 2) groups.size < 8 else groups.size == 8
}
