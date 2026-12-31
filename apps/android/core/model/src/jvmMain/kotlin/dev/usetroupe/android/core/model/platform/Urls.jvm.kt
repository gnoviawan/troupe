package dev.usetroupe.android.core.model.platform

import java.net.URI
import java.net.URISyntaxException

actual fun parseUri(text: String): UriParts? = try {
    URI(text).let { UriParts(it.scheme, it.rawUserInfo, it.host, it.port, it.rawPath.orEmpty(), it.rawQuery, it.rawFragment) }
} catch (_: URISyntaxException) {
    null
} catch (_: NumberFormatException) {
    // Java forgets this one for a number that is too big in an IPv6 address.
    null
}
