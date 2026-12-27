package dev.usetroupe.android.core.cards.lang

import platform.Foundation.NSString
import platform.Foundation.create
import platform.Foundation.decomposedStringWithCanonicalMapping

@OptIn(kotlinx.cinterop.BetaInteropApi::class)
internal actual fun decomposed(text: String): String = NSString.create(string = text).decomposedStringWithCanonicalMapping
