package dev.usetroupe.android.core.model.platform

actual fun fixed(value: Double, places: Int): String = String.format(Locale.ROOT, "%.${places}f", value)
