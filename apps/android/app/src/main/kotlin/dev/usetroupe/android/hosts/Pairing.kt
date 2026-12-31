package dev.usetroupe.android.hosts

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.model.platform.parseUri
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.HostFingerprint
import dev.usetroupe.android.feature.hosts.HostsCopy
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput

/**
 * Pairing links as the app receives them: from the scanner, a pasted code screen, or a deep
 * link (`https://app.usetroupe.dev/pair#…` App Link, or the `troupe://pair#…` fallback).
 */
object PairingDeepLink {
    const val APP_HOST = "app.usetroupe.dev"
    const val PAIR_PATH = "/pair"
    const val SCHEME = "troupe"

    /**
     * The pairing link inside [uri], or null when it is not one. The custom scheme accepts the
     * fields in the fragment (`troupe://pair#pair=…`) or the query (`troupe://pair?pair=…`), and
     * is rewritten to the App Link shape before parsing, so both go through the one F2 parser.
     */
    fun parse(uri: String): AddHostInput.PairingLink? {
        val text = uri.trim()
        val normalized = if (text.startsWith("$SCHEME://", ignoreCase = true)) {
            val parsed = parseUri(text) ?: return null
            if (!parsed.host.equals("pair", ignoreCase = true)) return null
            val fields = parsed.rawFragment ?: parsed.rawQuery ?: return null
            "https://$APP_HOST$PAIR_PATH#$fields"
        } else {
            text
        }
        return HostsLogic.parseAddHostInput(normalized) as? AddHostInput.PairingLink
    }
}

/** What a pairing link asks the app to do, decided before anything is saved. */
sealed interface PairingPlan {
    val hostId: String
    val code: String

    /** Save (or update) the host pinned to [spki] with [routeUrl] and enroll over that route only. */
    data class Enroll(
        override val hostId: String,
        override val code: String,
        val spki: String,
        val routeUrl: String,
        val routeKind: ConnectRouteKind,
        val name: String?,
    ) : PairingPlan

    /** The link cannot be used; [message] says why. */
    data class Refused(override val hostId: String, val message: String) : PairingPlan {
        override val code: String get() = ""
    }

    companion object {
        /**
         * connect-relay §5.2: a relay link (spki + relay) must carry `key == fingerprint(spki)`.
         * A direct link has no host key, and the socket layer always pins a key before it signs
         * (`HostConnection` refuses an empty pin). It pins the key this device already holds for
         * the host, or for a host it has never seen, [probedSpki]: the key the host showed at the
         * link's address ([HostKeyProbe]). Either must hash to the link's fingerprint.
         */
        fun of(link: AddHostInput.PairingLink, existing: SavedHost?, probedSpki: String? = null): PairingPlan {
            val spki = link.hostPublicSpki
            val relay = link.relayUrl
            if (spki != null && relay != null) {
                if (!fingerprintMatches(spki, link.keyFingerprint)) {
                    return Refused(link.hostId, ERROR_UNTRUSTED)
                }
                if (existing != null && existing.pinnedPublicSpki != spki) {
                    return Refused(link.hostId, ERROR_KEY_CHANGED)
                }
                return Enroll(link.hostId, link.pairingCode, spki, relay, ConnectRouteKind.RELAY, existing?.name)
            }
            val pinned = existing?.pinnedPublicSpki ?: probedSpki
            if (pinned == null || !fingerprintMatches(pinned, link.keyFingerprint)) {
                return Refused(link.hostId, ERROR_DIRECT_UNKNOWN)
            }
            val kind = if (link.url.startsWith("https://", ignoreCase = true)) ConnectRouteKind.CUSTOM else ConnectRouteKind.LAN
            return Enroll(link.hostId, link.pairingCode, pinned, link.url, kind, existing?.name)
        }

        private fun fingerprintMatches(spki: String, fingerprint: String): Boolean =
            runCatching { HostFingerprint.matches(spki, fingerprint) }.getOrDefault(false)

        /** The key does not hash to the link's fingerprint: F2's damaged-link copy. */
        const val ERROR_UNTRUSTED = HostsCopy.ERROR_PAIRING_LINK_DAMAGED
        const val ERROR_KEY_CHANGED = "This computer's key changed. Remove it and pair again if you trust it."
        const val ERROR_DIRECT_UNKNOWN =
            "This link has no key. On the computer, make a QR code with Troupe Connect on, or sign in with GitHub."
    }
}
