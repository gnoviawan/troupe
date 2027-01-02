package dev.usetroupe.android.core.net

/**
 * An http(s) URL parsed, encoded and printed by the platform: OkHttp's `HttpUrl` on the JVM,
 * `NSURLComponents` on iOS. Routing and Connect rules stay common; only the URL grammar is
 * the platform's.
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

/** The parts of a URI reference the Connect origin check reads. [port] is -1 when absent. */
internal class UriParts(val scheme: String?, val userInfo: String?, val host: String?, val port: Int)

/** Parses [raw] as a URI reference (`java.net.URI` on the JVM); null when it is not one. */
internal expect fun parseUri(raw: String): UriParts?
