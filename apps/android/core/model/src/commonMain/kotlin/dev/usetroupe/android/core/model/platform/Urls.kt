package dev.usetroupe.android.core.model.platform

/** `java.net.URLEncoder` in UTF-8: a space is a `+`. */
fun urlEncode(text: String): String = buildString {
    for (byte in text.encodeToByteArray()) {
        when (val char = (byte.toInt() and 0xff).toChar()) {
            in 'a'..'z', in 'A'..'Z', in '0'..'9', '.', '-', '*', '_' -> append(char)
            ' ' -> append('+')
            else -> append('%').append(byte.toHexString(HexFormat.UpperCase))
        }
    }
}

/**
 * `java.net.URLDecoder` in UTF-8: a `+` is a space.
 *
 * @throws IllegalArgumentException when two hex digits do not follow a `%`
 */
fun urlDecode(text: String): String = buildString {
    var at = 0
    while (at < text.length) {
        if (text[at] != '%') {
            append(if (text[at] == '+') ' ' else text[at])
            at++
            continue
        }
        // One character can take several codes, so codes in a row are read together.
        val from = at
        while (at < text.length && text[at] == '%') at += 3
        require(at <= text.length) { "The code at the end is not whole" }
        append(ByteArray((at - from) / 3) { text.substring(from + it * 3 + 1, from + it * 3 + 3).hexToByte() }.decodeToString())
    }
}

/** The parts of an address, as they stand in it. [port] is -1 when it has none. */
class UriParts(
    val scheme: String?,
    val rawUserInfo: String?,
    val host: String?,
    val port: Int,
    val rawPath: String,
    val rawQuery: String?,
    val rawFragment: String?,
) {
    /** `java.net.URI.getFragment` */
    val fragment: String? get() = rawFragment?.let { urlDecode(it.replace("+", "%2B")) }
}

/**
 * `java.net.URI(text)`; null when it is not one. The host is null when it is not the name or the number of a
 * computer, and then there is no user and no port either. A `_` in a name is right on a phone and wrong on a JDK.
 */
expect fun parseUri(text: String): UriParts?
