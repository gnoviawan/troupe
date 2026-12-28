package dev.usetroupe.android.core.data.connectors

/**
 * The server a web address goes to. The computer (`acp/mcp_probe.rs`, `mcp_catalog/convert.rs`) and
 * its agents read an address by the URL standard, which repairs a lot: `\` counts as `/`, what stands
 * before the last `@` is a login, letters of other scripts are folded or turned into `xn--`, `0x7f.1` is
 * 127.0.0.1. So only a host that is written the one plain way has a [name] here, and for any other the
 * app names no server at all.
 */
internal class WebHost private constructor(val name: String, val port: String?) {
    val isIp: Boolean get() = name.startsWith("[") || isIpv4(name)

    /** The computer itself: what is sent there needs no https (`acp/safe_url.rs` `is_loopback`). */
    val isLoopback: Boolean get() = name == "localhost" || name == "[::1]" || (isIpv4(name) && name.startsWith("127."))

    override fun toString(): String = if (port == null) name else "$name:$port"

    companion object {
        fun of(url: String): WebHost? {
            val (name, port) = HOST.matchEntire(authority(url)?.substringAfterLast('@') ?: return null)?.destructured ?: return null
            if (port.isNotEmpty() && port.toInt() > MAX_PORT) return null
            return if (name.startsWith("[") || isPlain(name)) WebHost(name.lowercase(), port.ifEmpty { null }) else null
        }

        /** What stands between `//` and the path: a login, the host and the port. */
        fun authority(url: String): String? = WEB.find(url)?.groupValues?.get(1)

        private fun isPlain(name: String): Boolean {
            val labels = name.removeSuffix(".").split('.')
            // A name whose last part is a number is read as an IP address, in many ways to write one.
            return labels.none { it.isEmpty() } && (!NUMBER.matches(labels.last()) || isIpv4(name))
        }

        private fun isIpv4(name: String): Boolean = name.split('.').let { parts -> parts.size == 4 && parts.all { BYTE.matches(it) && it.toInt() <= 255 } }

        // Every letter and digit is written out: on Android a regular expression that ignores case, and
        // `\d` too, also takes signs of other scripts.
        private val WEB = Regex("^[hH][tT][tT][pP][sS]?://([^/\\\\?#]+)")
        private val HOST = Regex("([A-Za-z0-9._-]+|\\[[0-9A-Fa-f:.]+\\])(?::([0-9]{1,5}))?")
        private val NUMBER = Regex("[0-9]+|0[xX][0-9A-Fa-f]*")
        private val BYTE = Regex("0|[1-9][0-9]{0,2}")
        private const val MAX_PORT = 65_535
    }
}

/** The server a saved web address goes to, with its port. A path or a query can hold a key, so they stay out. */
internal fun hostOf(url: String): String = WebHost.of(url)?.toString() ?: "Unclear address"

/** What to say about an address that reads like another server than the one it goes to; null for a plain one. */
internal fun misleading(url: String): String? {
    val host = WebHost.of(url) ?: return "The name of this server is written with signs that can look like another one. Do not add it unless you know it."
    val odd = '@' in WebHost.authority(url).orEmpty() || '\\' in url.substringBefore('?').substringBefore('#')
    return if (odd) "This address goes to $host, whatever else it says." else null
}
