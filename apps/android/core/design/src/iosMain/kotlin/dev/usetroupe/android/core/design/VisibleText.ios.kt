package dev.usetroupe.android.core.design

/** Kotlin knows the category of what fits in one [Char]. Of the rest only the format characters matter here. */
internal actual fun categoryOf(point: Int): CharCategory = when {
    point <= 0xFFFF -> point.toChar().category
    FORMAT_BEYOND.any { point in it } -> CharCategory.FORMAT
    else -> CharCategory.UNASSIGNED
}

/** Unicode 17, `General_Category=Cf` from U+10000 on. */
private val FORMAT_BEYOND = listOf(
    0x110BD..0x110BD,
    0x110CD..0x110CD,
    0x13430..0x1343F,
    0x1BCA0..0x1BCA3,
    0x1D173..0x1D17A,
    0xE0001..0xE0001,
    0xE0020..0xE007F,
)
