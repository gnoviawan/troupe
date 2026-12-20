package dev.usetroupe.android.core.terminal.vt

// Kotlin common has no code point API on String or StringBuilder, and a cell's text holds a
// non-BMP character as a surrogate pair.

private val ASCII: Array<String> = Array(128) { Char(it).toString() }

internal fun codePointString(cp: Int): String =
    if (cp < 128) ASCII[cp] else StringBuilder(2).also { appendCodePoint(it, cp) }.toString()

internal fun appendCodePoint(sb: StringBuilder, cp: Int) {
    if (cp < 0x10000) {
        sb.append(Char(cp))
    } else {
        val v = cp - 0x10000
        sb.append(Char(0xD800 + (v shr 10)))
        sb.append(Char(0xDC00 + (v and 0x3FF)))
    }
}

/** Calls [action] with each code point of [s]; a lone surrogate passes through as itself. */
internal inline fun forEachCodePoint(s: String, action: (Int) -> Unit) {
    var i = 0
    while (i < s.length) {
        val c = s[i]
        if (c.isHighSurrogate() && i + 1 < s.length && s[i + 1].isLowSurrogate()) {
            action(0x10000 + ((c.code - 0xD800) shl 10) + (s[i + 1].code - 0xDC00))
            i += 2
        } else {
            action(c.code)
            i += 1
        }
    }
}

internal fun codePointCount(s: String): Int {
    var n = 0
    forEachCodePoint(s) { n++ }
    return n
}
