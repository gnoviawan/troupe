package dev.usetroupe.android.core.model.platform

import java.text.BreakIterator
import java.text.Collator

actual fun firstCharacter(text: String): String {
    val end = BreakIterator.getCharacterInstance(Locale.ROOT).run {
        setText(text)
        next()
    }
    return if (end == BreakIterator.DONE) text else text.substring(0, end)
}

actual fun nameOrder(): Comparator<String> {
    val collator = Collator.getInstance().apply { strength = Collator.PRIMARY }
    return Comparator { a, b -> collator.compare(a, b) }
}
