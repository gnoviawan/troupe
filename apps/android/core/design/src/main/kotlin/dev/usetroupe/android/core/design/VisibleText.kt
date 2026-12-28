package dev.usetroupe.android.core.design

/** [text] with each character that a font draws nothing for as its code: `\u202E`. */
fun visible(text: String): String = buildString {
    for (point in text.codePoints()) {
        val hidden = point != '\n'.code && when (Character.getType(point).toByte()) {
            Character.CONTROL, Character.FORMAT, Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR -> true
            else -> false
        }
        if (hidden) append("\\u").append(point.toString(16).uppercase().padStart(4, '0')) else appendCodePoint(point)
    }
}
