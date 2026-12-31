package dev.usetroupe.android.core.net

import dev.usetroupe.android.core.model.platform.parseUri

/**
 * Not `NSURLComponents`: it gives the host with its codes read, so `evil.com%2F.good.com` came out as
 * `evil.com/.good.com`. A zone (`%en0`) and a port that no socket has are refused, as OkHttp does.
 */
actual fun parseWebUrl(url: String): WebUrl? {
    val uri = parseUri(url) ?: return null
    val scheme = uri.scheme?.lowercase()
    if (scheme != "http" && scheme != "https") return null
    val host = uri.host?.lowercase() ?: return null
    if ('%' in host || uri.port != -1 && uri.port !in 1..65_535) return null
    val port = if (uri.port == -1 || uri.port == (if (scheme == "https") 443 else 80)) "" else ":${uri.port}"
    return PlainWebUrl(
        origin = "$scheme://$host$port",
        host = host.removeSurrounding("[", "]"),
        hasCredentials = uri.rawUserInfo.orEmpty() !in listOf("", ":"),
        path = uri.rawPath.ifEmpty { "/" } + uri.rawQuery?.let { "?$it" }.orEmpty(),
    )
}

private class PlainWebUrl(
    private val origin: String,
    override val host: String,
    override val hasCredentials: Boolean,
    private val path: String,
) : WebUrl {
    override val isHttps: Boolean get() = origin.startsWith("https:")

    override fun withPath(segments: List<String>, query: List<Pair<String, String>>): WebUrl {
        val path = "/" + segments.joinToString("/") { percentEncode(it, ::isPathChar) }
        val words = query.joinToString("&") { (name, value) -> percentEncode(name, ::isUnreserved) + "=" + percentEncode(value, ::isUnreserved) }
        return PlainWebUrl(origin, host, hasCredentials, if (words.isEmpty()) path else "$path?$words")
    }

    /** Without the name and password, which no request may carry. */
    override fun toString(): String = origin + path
}

private fun isUnreserved(c: Char): Boolean = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in "-._~"

/** RFC 3986 `pchar` without `/`. */
private fun isPathChar(c: Char): Boolean = isUnreserved(c) || c in "!$&'()*+,;=:@"

private fun percentEncode(value: String, keep: (Char) -> Boolean): String = buildString {
    for (byte in value.encodeToByteArray()) {
        val code = byte.toInt() and 0xff
        if (code < 0x80 && keep(code.toChar())) {
            append(code.toChar())
        } else {
            append('%')
            append(HEX[code shr 4])
            append(HEX[code and 0x0f])
        }
    }
}

private const val HEX = "0123456789ABCDEF"
