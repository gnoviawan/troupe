package dev.usetroupe.android.core.model.platform

/** The first character as a person reads it, so an emoji or a letter with its accent stays whole. Empty for an empty [text]. */
expect fun firstCharacter(text: String): String

/** The order of names in a list on this phone: big and small letters and accents count for nothing. */
expect fun nameOrder(): Comparator<String>
