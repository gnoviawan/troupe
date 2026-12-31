package dev.usetroupe.android.core.model.platform

import platform.Foundation.NSDecimalNumber
import platform.Foundation.NSDecimalNumberHandler
import platform.Foundation.NSRoundingMode

/** Not `NSString`'s `%.1f`: that one rounds what the bits hold, and Java rounds the digits it would print. */
actual fun fixed(value: Double, places: Int): String {
    val halfUp = NSDecimalNumberHandler(
        roundingMode = NSRoundingMode.NSRoundPlain,
        scale = places.toShort(),
        raiseOnExactness = false,
        raiseOnOverflow = false,
        raiseOnUnderflow = false,
        raiseOnDivideByZero = false,
    )
    val digits = NSDecimalNumber(string = value.toString().removePrefix("-")).decimalNumberByRoundingAccordingToBehavior(halfUp).stringValue
    // Java keeps the sign of what it rounds to nothing.
    val sign = if (value.toString().startsWith('-')) "-" else ""
    if (places == 0) return sign + digits
    return sign + digits.substringBefore('.') + "." + digits.substringAfter('.', "").padEnd(places, '0')
}
