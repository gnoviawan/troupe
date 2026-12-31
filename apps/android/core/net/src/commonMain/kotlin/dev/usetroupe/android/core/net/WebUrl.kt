package dev.usetroupe.android.core.net

/**
 * An http(s) URL parsed, encoded and printed by OkHttp's `HttpUrl` on the JVM and from the parts of
 * `parseUri` on iOS. What it prints goes to the [host] it names: the socket and HTTP clients get
 * no other text.
 */
interface WebUrl {
    val isHttps: Boolean

    /** The host, lowercased by the platform parser. */
    val host: String

    /** Whether the URL carries a username or password. */
    val hasCredentials: Boolean

    /**
     * This URL with its path replaced by [segments], each percent-encoded as one path segment,
     * its query replaced by [query] and no fragment.
     */
    fun withPath(segments: List<String>, query: List<Pair<String, String>> = emptyList()): WebUrl
}

/** Parses an `http` or `https` URL; null for anything else. */
expect fun parseWebUrl(url: String): WebUrl?
