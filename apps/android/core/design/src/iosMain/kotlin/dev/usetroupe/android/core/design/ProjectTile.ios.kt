package dev.usetroupe.android.core.design

import kotlinx.cinterop.useContents
import platform.Foundation.NSString
import platform.Foundation.rangeOfComposedCharacterSequenceAtIndex

@Suppress("CAST_NEVER_SUCCEEDS")
internal actual fun firstCharacterEnd(text: String): Int =
    (text as NSString).rangeOfComposedCharacterSequenceAtIndex(0u).useContents { length }.toInt()
