package dev.usetroupe.android.ui

private const val LONGEST = 200
private const val JOINER = 0x200D
private const val NON_JOINER = 0x200C

/**
 * [text] that a program or a stranger wrote, as one line of a list. A control or direction character can
 * turn a name around or hide a part of it, and a prompt's private symbols draw as empty boxes, so none of
 * them stays. Gaps become one space, and what no phone can show is not measured.
 */
internal fun oneLine(text: String, longest: Int = LONGEST): String = buildString {
    var at = 0
    while (at < text.length && length < longest) {
        val point = text.codePointAt(at)
        at += Character.charCount(point)
        when (Character.getType(point).toByte()) {
            Character.CONTROL, Character.SPACE_SEPARATOR, Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR ->
                if (isNotEmpty() && last() != ' ') append(' ')
            // The two joiners build emoji and are part of some scripts.
            Character.FORMAT -> if (point == JOINER || point == NON_JOINER) appendCodePoint(point)
            Character.PRIVATE_USE, Character.SURROGATE -> Unit
            else -> appendCodePoint(point)
        }
    }
}.trimEnd()
