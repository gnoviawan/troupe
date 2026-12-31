package dev.usetroupe.android.core.model.platform

/** Not `NSURLComponents`: it answers otherwise for a name that is not ASCII, a port that is too big and `mailto:`. */
actual fun parseUri(text: String): UriParts? = readUri(text)
