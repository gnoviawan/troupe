package dev.usetroupe.android.core.design

/** [text] with each character that a font draws nothing for as its code: `\u202E`. */
fun visible(text: String): String = spelled(text) { hidden(it) }

/**
 * What runs, with each character that shows nothing, turns the text around or only looks like a space as its
 * code: what is read here is what is allowed. A tab stays one. Prose goes through [visible]: some languages
 * write with these spaces. The U+202F that a Mac puts before the AM or PM in a screenshot's name stays too.
 */
fun commandToRead(command: String): String =
    command.split(MAC_TIME).joinToString("\u202F") { part -> spelled(part) { it != '\t'.code && (hidden(it) || isOddSpace(it)) } }

private val MAC_TIME = Regex("(?<=[0-9])\u202F(?=[AP]M\\b)")

/** Whether [point] looks like a space and is none to a shell: U+00A0, U+3000, the empty Braille pattern, the Hangul fillers. */
fun isOddSpace(point: Int): Boolean =
    point != ' '.code && categoryOf(point) == CharCategory.SPACE_SEPARATOR || point in BLANKS

private val BLANKS = setOf(0x2800, 0x115F, 0x1160, 0x3164, 0xFFA0)

private fun hidden(point: Int): Boolean = point != '\n'.code && when (categoryOf(point)) {
    CharCategory.CONTROL, CharCategory.FORMAT, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR -> true
    else -> false
}

internal expect fun categoryOf(point: Int): CharCategory

private inline fun spelled(text: String, asCode: (Int) -> Boolean): String = buildString {
    var i = 0
    while (i < text.length) {
        val pair = text[i].isHighSurrogate() && i + 1 < text.length && text[i + 1].isLowSurrogate()
        val point = if (pair) 0x10000 + ((text[i] - '\uD800') shl 10) + (text[i + 1] - '\uDC00') else text[i].code
        val end = if (pair) i + 2 else i + 1
        if (asCode(point)) append("\\u").append(point.toString(16).uppercase().padStart(4, '0')) else append(text, i, end)
        i = end
    }
}

/** [address] with dots for what stands after its "?": that can be a key. */
fun keyCovered(address: String): String {
    val from = address.indexOf('?') + 1
    return if (from == 0) address else address.take(from) + "•".repeat(address.length - from)
}
