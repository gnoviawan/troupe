package dev.usetroupe.android.core.model.platform

import platform.Foundation.NSURLComponents

actual fun parseUri(text: String): UriParts? {
    val parts = NSURLComponents.componentsWithString(text, encodingInvalidCharacters = false) ?: return null
    val scheme = parts.scheme?.ifEmpty { null }
    val path = parts.percentEncodedPath.orEmpty()
    // What stands before a first colon is a scheme or a mistake; here it can come back as a path.
    if (scheme == null && parts.host == null && ':' in path.substringBefore('/')) return null
    val host = parts.host?.let { if (':' in it && !it.startsWith('[')) "[$it]" else it }
    return UriParts(
        scheme = scheme,
        host = host?.takeIf { it.startsWith('[') || HOST_NAME.matches(it) },
        port = parts.port?.intValue ?: -1,
        rawPath = path,
        rawQuery = parts.percentEncodedQuery,
        rawFragment = parts.percentEncodedFragment,
    )
}

/** What `java.net.URI` takes for one. */
private val HOST_NAME = Regex("[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9.])?")
