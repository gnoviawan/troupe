package dev.usetroupe.android.core.model.platform

/** `String.format(Locale.ROOT, "%.<places>f", value)`: 0.25 with one place is `0.3`. [value] is finite. */
expect fun fixed(value: Double, places: Int): String
