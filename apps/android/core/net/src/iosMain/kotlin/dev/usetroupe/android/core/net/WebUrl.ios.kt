package dev.usetroupe.android.core.net

import platform.Foundation.*

actual fun parseWebUrl(url: String): WebUrl? {
    val components = NSURLComponents.componentsWithString(url) ?: return null
    val scheme = components.scheme?.lowercase()
    if (scheme != "http" && scheme != "https") return null
    if (components.host.isNullOrEmpty()) return null
    components.scheme = scheme
    return ComponentsWebUrl(components)
}

private class ComponentsWebUrl(private val components: NSURLComponents) : WebUrl {
    override val isHttps: Boolean get() = components.scheme == "https"

    override val host: String get() = components.host.orEmpty().lowercase().removeSurrounding("[", "]")

    override val hasCredentials: Boolean get() = !components.user.isNullOrEmpty() || !components.password.isNullOrEmpty()

    override fun withPath(segments: List<String>, query: List<Pair<String, String>>): WebUrl {
        val copy = components.copy() as NSURLComponents
        copy.percentEncodedPath = "/" + segments.joinToString("/") { percentEncode(it, ::isPathChar) }
        copy.percentEncodedQuery = query.takeIf { it.isNotEmpty() }
            ?.joinToString("&") { (name, value) -> percentEncode(name, ::isUnreserved) + "=" + percentEncode(value, ::isUnreserved) }
        copy.fragment = null
        return ComponentsWebUrl(copy)
    }

    override fun toString(): String = components.string.orEmpty()
}

internal actual fun parseUri(raw: String): UriParts? {
    val components = NSURLComponents.componentsWithString(raw) ?: return null
    val user = components.user
    val userInfo = if (user == null) null else components.password?.let { "$user:$it" } ?: user
    val host = components.host?.let { if (':' in it && !it.startsWith('[')) "[$it]" else it }
    return UriParts(components.scheme, userInfo, host, components.port?.intValue ?: -1)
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
