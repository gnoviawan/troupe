package dev.usetroupe.android.ui

import kotlin.text.unicode.ExperimentalUnicodeApi
import kotlin.text.unicode.appendCodePoint
import kotlin.text.unicode.asCodePointSequence
import kotlin.text.unicode.category

private const val LONGEST = 200
private const val JOINER = 0x200D
private const val NON_JOINER = 0x200C

/**
 * [text] that a program or a stranger wrote, as one line of a list. A control or direction character can
 * turn a name around or hide a part of it, and a prompt's private symbols draw as empty boxes, so none of
 * them stays. Gaps become one space, and what no phone can show is not measured.
 */
@OptIn(ExperimentalUnicodeApi::class)
internal fun oneLine(text: String, longest: Int = LONGEST): String = buildString {
    for (point in text.asCodePointSequence()) {
        if (length >= longest) break
        when (point.category) {
            CharCategory.CONTROL, CharCategory.SPACE_SEPARATOR, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR ->
                if (isNotEmpty() && last() != ' ') append(' ')
            // The two joiners build emoji and are part of some scripts.
            CharCategory.FORMAT -> if (point.code == JOINER || point.code == NON_JOINER) appendCodePoint(point)
            CharCategory.PRIVATE_USE, CharCategory.SURROGATE -> Unit
            else -> appendCodePoint(point)
        }
    }
}.trimEnd()
