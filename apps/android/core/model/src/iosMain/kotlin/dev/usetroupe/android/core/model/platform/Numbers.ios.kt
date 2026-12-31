package dev.usetroupe.android.core.model.platform

/** Not `NSString`'s `%.1f`: that one rounds what the bits hold, and Java rounds the digits it would print. */
actual fun fixed(value: Double, places: Int): String = roundDigits(value.toString(), places)
