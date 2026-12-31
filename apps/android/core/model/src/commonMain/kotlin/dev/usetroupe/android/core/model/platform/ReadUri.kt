package dev.usetroupe.android.core.model.platform

/**
 * The rules of Android's `java.net.URI` for a platform without it: RFC 2396, and a `_` in the name of a computer.
 * `SameAsJavaTest` holds it to Java's own answers.
 */
internal fun readUri(text: String): UriParts? {
    val body = text.substringBefore('#')
    val fragment = text.substringAfter('#', "").takeIf { '#' in text }
    val scheme = body.takeWhile { it !in ":/?" }.takeIf { body.startsWith("$it:") }
    if (scheme != null && !SCHEME.matches(scheme) || fragment?.isMadeOf(ANY) == false) return null

    val rest = if (scheme == null) body else body.substring(scheme.length + 1)
    if (scheme != null && !rest.startsWith('/')) {
        // `mailto:name@box` has no parts.
        if (rest.isEmpty() || !rest.isMadeOf(ANY)) return null
        return UriParts(scheme, rawUserInfo = null, host = null, port = -1, rawPath = "", rawQuery = null, rawFragment = fragment)
    }

    val place = rest.substringBefore('?')
    val query = rest.substringAfter('?', "").takeIf { '?' in rest }
    val authority = if (place.startsWith("//")) place.drop(2).substringBefore('/') else ""
    val path = if (place.startsWith("//")) place.substring(2 + authority.length) else place
    if (!path.isMadeOf(PATH) || query?.isMadeOf(ANY) == false) return null
    if (place == "//" && query == null && fragment == null) return null

    val server = readServer(authority)
    if (server == null && !authority.isMadeOf(NAME)) return null
    return UriParts(scheme, server?.user, server?.host, server?.port ?: -1, path, query, fragment)
}

private class Server(val user: String?, val host: String, val port: Int)

/** `user@host:port`; null when it is not the address of a computer. */
private fun readServer(authority: String): Server? {
    val user = authority.substringBefore('@', "").takeIf { '@' in authority }
    if (user?.isMadeOf(USER) == false) return null
    val address = authority.substringAfter('@')
    val host = if (address.startsWith('[')) address.substringBefore(']') + "]" else address.substringBefore(':')
    val end = address.removePrefix(host)
    if (!isHost(host) || end.isNotEmpty() && !end.startsWith(':')) return null
    val port = end.drop(1)
    if (!port.all { it in '0'..'9' }) return null
    return Server(user, host, if (port.isEmpty()) -1 else port.toIntOrNull() ?: return null)
}

/** Four numbers, an IPv6 address in brackets, or a name whose last part does not start with a digit. */
private fun isHost(host: String): Boolean {
    if (host.startsWith('[')) {
        val address = host.removeSurrounding("[", "]")
        return isIpv6(address.substringBefore('%')) && ('%' !in address || ZONE.matches(address.substringAfter('%')))
    }
    val labels = host.removeSuffix(".").split('.')
    return isIpv4(host) || labels.all(LABEL::matches) && (labels.size == 1 || !labels.last().first().isDigit())
}

private fun isIpv4(text: String): Boolean {
    val numbers = text.split('.')
    return numbers.size == 4 && numbers.all { number -> number.all { it in '0'..'9' } && number.toIntOrNull() in 0..255 }
}

private fun isIpv6(text: String): Boolean {
    val halves = text.split("::")
    val last = ipv6Groups(halves.last(), endsInIpv4 = true) ?: return false
    if (halves.size == 1) return last == 8
    val first = ipv6Groups(halves.first(), endsInIpv4 = false) ?: return false
    return halves.size == 2 && first + last < 8
}

/** How many of the eight groups of an IPv6 address stand here; null when something else does. */
private fun ipv6Groups(text: String, endsInIpv4: Boolean): Int? {
    if (text.isEmpty()) return 0
    val groups = text.split(':')
    val ipv4 = endsInIpv4 && isIpv4(groups.last())
    if (!(if (ipv4) groups.dropLast(1) else groups).all(GROUP::matches)) return null
    return groups.size + if (ipv4) 1 else 0
}

/** Letters, digits, [marks], `%41` and what is not ASCII but can be seen. */
private fun String.isMadeOf(marks: String): Boolean {
    var at = 0
    while (at < length) {
        val char = this[at]
        at += when {
            char in 'a'..'z' || char in 'A'..'Z' || char in '0'..'9' || char in marks -> 1
            char == '%' && CODE.matchesAt(this, at) -> 3
            char > '\u007F' && char.category !in UNSEEN -> 1
            else -> return false
        }
    }
    return true
}

private const val NAME = "-_.!~*'()$,;:@&=+"
private const val USER = "-_.!~*'()$,;:&=+"
private const val PATH = "$NAME/"
private const val ANY = "$NAME/?[]"
private val UNSEEN = setOf(CharCategory.CONTROL, CharCategory.SPACE_SEPARATOR, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR)
private val SCHEME = Regex("[A-Za-z][A-Za-z0-9+.-]*")
private val LABEL = Regex("[A-Za-z0-9]([A-Za-z0-9_-]*[A-Za-z0-9_])?")
private val ZONE = Regex("[A-Za-z0-9_.]+")
private val GROUP = Regex("[0-9A-Fa-f]{1,4}")
private val CODE = Regex("%[0-9A-Fa-f]{2}")
