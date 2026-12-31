package dev.usetroupe.android.core.design

import java.text.BreakIterator
import java.util.Locale

internal actual fun firstCharacterEnd(text: String): Int {
    val characters = BreakIterator.getCharacterInstance(Locale.ROOT).apply { setText(text) }
    return characters.next().takeIf { it != BreakIterator.DONE } ?: text.length
}
