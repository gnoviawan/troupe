package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute

/**
 * Flap prevention for a working connection: a port of `RouteSwitchPolicy`
 * (`src/renderer/lib/route-racer.ts:362-403`, connect-relay §3.2 step 8).
 *
 * - A failed current route is replaced at once.
 * - Otherwise only a LAN or tailnet route may replace a tunnel, custom or relay route, and only
 *   after it stayed healthy for [standbyHealthMs] (10 s) and at least [dwellMs] (30 s) after the
 *   previous voluntary switch.
 *
 * Times are the caller's clock in ms. Not thread-safe: the session manager owns one per host
 * on its confined dispatcher.
 */
class RouteSwitchPolicy(
    private val standbyHealthMs: Long = STANDBY_HEALTH_MS,
    private val dwellMs: Long = VOLUNTARY_SWITCH_DWELL_MS,
) {
    private val healthySince = mutableMapOf<String, Long>()
    private var lastVoluntarySwitchAt: Long? = null

    fun noteHealthy(routeUrl: String, now: Long) {
        val url = RoutePlanner.normalizeUrl(routeUrl) ?: return
        if (url !in healthySince) healthySince[url] = now
    }

    fun noteUnhealthy(routeUrl: String) {
        val url = RoutePlanner.normalizeUrl(routeUrl) ?: return
        healthySince.remove(url)
    }

    fun noteVoluntarySwitch(now: Long) {
        lastVoluntarySwitchAt = now
    }

    fun shouldSwitch(current: StoredRoute, candidate: StoredRoute, currentFailed: Boolean, now: Long): Boolean {
        if (currentFailed) return true
        if (!candidate.isDirect || !current.isFallback) return false
        val currentUrl = RoutePlanner.normalizeUrl(current.url)
        val candidateUrl = RoutePlanner.normalizeUrl(candidate.url) ?: return false
        if (candidateUrl == currentUrl) return false
        val since = healthySince[candidateUrl] ?: return false
        if (now - since < standbyHealthMs) return false
        val last = lastVoluntarySwitchAt ?: return true
        return now - last >= dwellMs
    }

    companion object {
        /** `ROUTE_STANDBY_HEALTH_MS` (`route-racer.ts:14`). */
        const val STANDBY_HEALTH_MS = 10_000L

        /** `ROUTE_VOLUNTARY_SWITCH_DWELL_MS` (`route-racer.ts:15`). */
        const val VOLUNTARY_SWITCH_DWELL_MS = 30_000L
    }
}
