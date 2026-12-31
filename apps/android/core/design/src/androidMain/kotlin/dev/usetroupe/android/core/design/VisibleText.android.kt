package dev.usetroupe.android.core.design

internal actual fun categoryOf(point: Int): CharCategory = CharCategory.valueOf(Character.getType(point))
