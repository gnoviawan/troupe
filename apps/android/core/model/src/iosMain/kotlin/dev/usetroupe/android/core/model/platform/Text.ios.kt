package dev.usetroupe.android.core.model.platform

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.useContents
import platform.Foundation.*

@OptIn(ExperimentalForeignApi::class)
actual fun firstCharacter(text: String): String {
    if (text.isEmpty()) return text
    return text.take(NSString.create(string = text).rangeOfComposedCharacterSequenceAtIndex(0u).useContents { length.toInt() })
}

@OptIn(ExperimentalForeignApi::class)
actual fun nameOrder(): Comparator<String> {
    val locale = NSLocale.currentLocale
    return Comparator { a, b ->
        val left = NSString.create(string = a)
        left.compare(b, NSCaseInsensitiveSearch or NSDiacriticInsensitiveSearch, NSMakeRange(0u, left.length), locale).toInt()
    }
}
