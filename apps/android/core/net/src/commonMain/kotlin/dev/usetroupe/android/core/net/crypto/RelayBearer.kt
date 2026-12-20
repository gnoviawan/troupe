package dev.usetroupe.android.core.net.crypto

/**
 * The signed-in account's Connect session token and the issuer URL that minted it. The relay
 * edge admits a channel that carries it from the account's budget instead of the anonymous one
 * (`infra/connect/src/relay-client-auth.ts`). It goes only to a relay socket on the issuer's
 * origin and is never logged.
 *
 * Port of Rune `apps/rune/crates/client/src/relay_bearer.rs`. A browser can only send it as
 * subprotocols ([subprotocols]); a native socket sends the header ([authorizationHeader]),
 * under the same origin and path gate.
 */
class RelayBearer(val token: String, val connectUrl: String) {
    override fun equals(other: Any?): Boolean =
        other is RelayBearer && other.token == token && other.connectUrl == connectUrl

    override fun hashCode(): Int = 31 * token.hashCode() + connectUrl.hashCode()

    override fun toString(): String = "RelayBearer(token=<redacted>, connectUrl=$connectUrl)"

    companion object {
        /** The subprotocol the Connect edge selects on a relay channel. */
        const val RELAY_SUBPROTOCOL = "troupe-relay.v1"
        const val BEARER_SUBPROTOCOL_PREFIX = "troupe-connect-bearer."

        /** The native request header (`infra/connect/src/types.ts:132`). */
        const val AUTHORIZATION_HEADER = "X-Troupe-Connect-Authorization"

        /** The relay pair a browser-style socket to [socketUrl] offers, or null. */
        fun subprotocols(socketUrl: String, bearer: RelayBearer?): List<String>? {
            if (bearer == null || !admits(socketUrl, bearer)) return null
            return listOf(RELAY_SUBPROTOCOL, BEARER_SUBPROTOCOL_PREFIX + bearer.token)
        }

        /** The [AUTHORIZATION_HEADER] value a native socket to [socketUrl] sends, or null. */
        fun authorizationHeader(socketUrl: String, bearer: RelayBearer?): String? {
            if (bearer == null || !admits(socketUrl, bearer)) return null
            return "Bearer ${bearer.token}"
        }

        private fun admits(socketUrl: String, bearer: RelayBearer): Boolean {
            val tokenOk = bearer.token.isNotEmpty() && bearer.token.all { isTokenChar(it) }
            if (!tokenOk || !isRelaySocket(socketUrl)) return false
            val destination = issuerOrigin(socketUrl) ?: return false
            return issuerOrigin(bearer.connectUrl) == destination
        }

        private fun isTokenChar(c: Char): Boolean =
            c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '_' || c == '.' || c == '~' || c == '-'

        /** A relay channel's path is `/v1/relay/<host>/...`. */
        private fun isRelaySocket(url: String): Boolean {
            val schemeEnd = url.indexOf("://")
            if (schemeEnd < 0) return false
            val rest = url.substring(schemeEnd + 3)
            val pathStart = rest.indexOf('/')
            return pathStart >= 0 && rest.substring(pathStart).startsWith("/v1/relay/")
        }

        /**
         * `scheme://host[:port]` with `ws(s)` read as `http(s)`, the default port dropped and the
         * host lowercased; null with userinfo, or unless `https`, or `http` to loopback.
         */
        private fun issuerOrigin(raw: String): String? {
            val schemeEnd = raw.indexOf("://")
            if (schemeEnd < 0) return null
            val scheme = when (raw.substring(0, schemeEnd).lowercase()) {
                "https", "wss" -> "https"
                "http", "ws" -> "http"
                else -> return null
            }
            val rest = raw.substring(schemeEnd + 3)
            val authorityEnd = rest.indexOfAny(charArrayOf('/', '?', '#')).let { if (it < 0) rest.length else it }
            val authority = rest.substring(0, authorityEnd).lowercase()
            if (authority.isEmpty() || authority.contains('@')) return null
            val colon = authority.lastIndexOf(':')
            val portPart = if (colon >= 0) authority.substring(colon + 1) else null
            val (host, port) = if (portPart != null && !portPart.contains(']')) {
                authority.substring(0, colon) to portPart
            } else {
                authority to null
            }
            val defaultPort = if (scheme == "https") "443" else "80"
            val explicitPort = port?.takeIf { it.isNotEmpty() && it != defaultPort }
            if (scheme == "http" && host !in LOOPBACK_HOSTS) return null
            return if (explicitPort != null) "$scheme://$host:$explicitPort" else "$scheme://$host"
        }

        private val LOOPBACK_HOSTS = setOf("127.0.0.1", "localhost", "[::1]")
    }
}
