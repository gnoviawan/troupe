package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.HostRoute
import java.net.URI

/** One route in a race, and whether it waits for the fallback delay. */
data class RouteCandidate(val route: StoredRoute, val delayed: Boolean)

/**
 * Route ordering for one saved host: a port of `planRouteRace`
 * (`src/renderer/lib/route-racer.ts:94-148`, connect-relay §3.2 steps 1-2).
 *
 * 1. Every URL is normalized to its origin (`ws`/`wss` read as `http`/`https`); invalid URLs,
 *    URLs with credentials and kinds the client does not keep are dropped
 *    (`saved-hosts.ts:73`: `lan | tailnet | tunnel | relay | custom`). A native app has no
 *    mixed-content rule, so `http://` LAN and tailnet routes stay in.
 * 2. Order: the last route that worked on this network (not delayed), then every LAN and
 *    tailnet route in saved order (not delayed), then the rest delayed, `tunnel` < `custom` <
 *    `relay`. The hint changes order only; it never relaxes the pin.
 */
object RoutePlanner {
    fun plan(routes: List<StoredRoute>, lastSuccessfulUrl: String? = null): List<RouteCandidate> {
        val permitted = routes.mapNotNull { route ->
            if (route.kind !in KEPT_KINDS) return@mapNotNull null
            normalizeUrl(route.url)?.let { route.copy(url = it) }
        }.distinctBy { it.url }
        val hint = lastSuccessfulUrl?.let(::normalizeUrl)
        val last = hint?.let { url -> permitted.firstOrNull { it.url == url } }
        val direct = permitted.filter { it !== last && it.isDirect }
        val fallback = permitted.filter { it !== last && !it.isDirect }.sortedBy { fallbackPriority(it.kind) }
        return buildList {
            last?.let { add(RouteCandidate(it, delayed = false)) }
            direct.forEach { add(RouteCandidate(it, delayed = false)) }
            fallback.forEach { add(RouteCandidate(it, delayed = true)) }
        }
    }

    /**
     * The origin of [raw] (`active-remote-route.ts:53-64` `normalizeRouteUrl`): scheme, host and
     * a non-default port. `null` for anything that is not `http(s)`/`ws(s)` or carries userinfo.
     */
    fun normalizeUrl(raw: String): String? {
        val uri = try {
            URI(raw.trim())
        } catch (_: Exception) {
            return null
        }
        val scheme = when (uri.scheme?.lowercase()) {
            "http", "ws" -> "http"
            "https", "wss" -> "https"
            else -> return null
        }
        if (uri.rawUserInfo != null) return null
        val host = uri.host?.lowercase()?.takeIf { it.isNotEmpty() } ?: return null
        val defaultPort = if (scheme == "https") 443 else 80
        val port = if (uri.port == -1 || uri.port == defaultPort) "" else ":${uri.port}"
        return "$scheme://$host$port"
    }

    private fun fallbackPriority(kind: ConnectRouteKind): Int = when (kind) {
        ConnectRouteKind.TUNNEL -> 0
        ConnectRouteKind.CUSTOM -> 1
        else -> 2
    }

    private val KEPT_KINDS = setOf(
        ConnectRouteKind.LAN,
        ConnectRouteKind.TAILNET,
        ConnectRouteKind.TUNNEL,
        ConnectRouteKind.RELAY,
        ConnectRouteKind.CUSTOM,
    )
}

/** LAN and tailnet: the routes that skip the fallback delay and that a standby switch moves to. */
val StoredRoute.isDirect: Boolean
    get() = kind == ConnectRouteKind.LAN || kind == ConnectRouteKind.TAILNET

/** Tunnel, custom and relay: the routes a healthy direct route may replace (`route-racer.ts:383-389`). */
val StoredRoute.isFallback: Boolean
    get() = kind == ConnectRouteKind.TUNNEL || kind == ConnectRouteKind.CUSTOM || kind == ConnectRouteKind.RELAY

/**
 * The socket route for [route]. A relay route becomes [HostRoute.Relay] on its Connect origin
 * with the signed-in [bearer] (or none: anonymous admission, connect-relay §4.5). LAN and
 * tailnet routes may be plain `http://` when [allowCleartextDirect] is set (connect-relay §4.6
 * "Open caveats": Rune accepts them); tunnel and custom routes must be TLS.
 */
fun StoredRoute.toHostRoute(hostId: String, bearer: RelayBearer?, allowCleartextDirect: Boolean): HostRoute =
    if (kind == ConnectRouteKind.RELAY) {
        HostRoute.Relay(hostId = hostId, connectUrl = url, bearer = bearer)
    } else {
        HostRoute.Direct(url = url, allowInsecureLan = allowCleartextDirect && isDirect)
    }
