package dev.usetroupe.android.core.model.platform

import platform.Foundation.NSURLComponents

actual fun parseUri(text: String): UriParts? {
    val parts = NSURLComponents.componentsWithString(text, encodingInvalidCharacters = false) ?: return null
    val scheme = parts.scheme?.ifEmpty { null }
    val path = parts.percentEncodedPath.orEmpty()
    // What stands before a first colon is a scheme or a mistake; here it can come back as a path.
    if (scheme == null && parts.host == null && ':' in path.substringBefore('/')) return null
    val host = parts.encodedHost?.let { if (':' in it && !it.startsWith('[')) "[$it]" else it }?.takeIf(::isHost)
    val user = parts.percentEncodedUser?.let { name -> parts.percentEncodedPassword?.let { "$name:$it" } ?: name }
    return UriParts(
        scheme = scheme,
        rawUserInfo = user.takeIf { host != null },
        host = host,
        port = parts.port?.intValue?.takeIf { host != null } ?: -1,
        rawPath = path,
        rawQuery = parts.percentEncodedQuery,
        rawFragment = parts.percentEncodedFragment,
    )
}

/** `java.net.URI`'s rules for a host on Android: four numbers, or a name whose last part does not start with a digit. */
private fun isHost(host: String): Boolean {
    if (host.startsWith('[')) return true
    val labels = host.removeSuffix(".").split('.')
    if (!labels.all(LABEL::matches)) return false
    val isNumber = labels.size == 4 && !host.endsWith('.') && labels.all { label -> label.all { it in '0'..'9' } && label.toIntOrNull() in 0..255 }
    return isNumber || labels.size == 1 || !labels.last().first().isDigit()
}

private val LABEL = Regex("[A-Za-z0-9]([A-Za-z0-9_-]*[A-Za-z0-9_])?")
