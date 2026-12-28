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
    point != ' '.code && Character.getType(point).toByte() == Character.SPACE_SEPARATOR || point in BLANKS

private val BLANKS = setOf(0x2800, 0x115F, 0x1160, 0x3164, 0xFFA0)

private fun hidden(point: Int): Boolean = point != '\n'.code && when (Character.getType(point).toByte()) {
    Character.CONTROL, Character.FORMAT, Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR -> true
    else -> false
}

private inline fun spelled(text: String, asCode: (Int) -> Boolean): String = buildString {
    for (point in text.codePoints()) {
        if (asCode(point)) append("\\u").append(point.toString(16).uppercase().padStart(4, '0')) else appendCodePoint(point)
    }
}

/** [address] with dots for what stands after its "?": that can be a key. */
fun keyCovered(address: String): String {
    val from = address.indexOf('?') + 1
    return if (from == 0) address else address.take(from) + "•".repeat(address.length - from)
}
