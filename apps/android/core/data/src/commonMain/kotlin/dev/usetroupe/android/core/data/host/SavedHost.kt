package dev.usetroupe.android.core.data.host

import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import kotlinx.serialization.Serializable

/**
 * One route of a saved host, as stored in `hosts.routes_json` (spec §6.1 `SavedHostRoute`).
 *
 * [firstSeenAt] and [lastSeenAt] are what the 7-day advertised-route TTL is measured against
 * (`src/renderer/lib/saved-hosts.ts:17-20`); a fleet refresh keeps the first-seen time of a
 * route it already knew.
 */
@Serializable
data class StoredRoute(
    val url: String,
    val kind: ConnectRouteKind,
    val source: String = "advertised",
    val firstSeenAt: Long = 0,
    val lastSeenAt: Long = 0,
)

/** A host this device has saved, in the shape the UI needs (spec §6.1 `SavedHost`). */
data class SavedHost(
    val hostId: String,
    val name: String,
    /** The pinned host key: what the first authentication against this host returned. */
    val pinnedPublicSpki: String,
    /** `b64url(SHA-256(SPKI)[0..16])`, as pairing links carry it. Empty when the pin is unusable. */
    val fingerprint: String,
    val e2eeOnly: Boolean,
    /** In server order: direct routes first, the relay route last. Never sorted here. */
    val routes: List<StoredRoute>,
    /** Network key (Android network id) to the route URL that last authenticated on it. */
    val lastRouteByNetwork: Map<String, String>,
    val addedAt: Long,
    val lastSeenAt: Long,
    val archived: Boolean,
)

/**
 * A fleet host whose advertised key differs from the pin. The stored pin wins and the screen
 * surfaces the mismatch at connect time (`src/renderer/lib/troupe-connect/store.ts:226-248`).
 */
data class HostKeyMismatch(
    val hostId: String,
    val pinnedPublicSpki: String,
    val advertisedPublicSpki: String,
)

/**
 * The device access a host granted (protocol `DeviceAccess`, `crates/troupe-protocol/src/ws/
 * payloads.rs`). Anything unrecognised reads as [VIEW_ONLY]: the narrow grant never widens.
 */
enum class AccessLevel(val wire: String) {
    FULL_CONTROL("full-control"),
    VIEW_ONLY("view-only"),
    ;

    companion object {
        fun fromWire(raw: String): AccessLevel =
            entries.firstOrNull { it.wire == raw } ?: VIEW_ONLY
    }
}

/** A decrypted device credential, as the socket layer needs it. */
data class HostCredential(
    val hostId: String,
    val credential: String,
    /** The host-assigned registry id, null before enrollment completed. */
    val deviceId: String?,
    val access: AccessLevel,
    val updatedAt: Long,
) {
    override fun toString(): String =
        "HostCredential(hostId=$hostId, deviceId=$deviceId, access=$access, " +
            "updatedAt=$updatedAt, credential=<redacted>)"
}

/** Which step of a host removal failed (spec §8.1 item 8: `chats → credential → key → row`). */
enum class RemovalStep {
    CHATS,
    CREDENTIAL,
    KEY,
    ROW,
}

/**
 * Host removal stopped part-way. The row is left in place so the whole removal can be retried;
 * a partial removal is never reported as success.
 */
class HostRemovalException(
    val step: RemovalStep,
    val hostId: String,
    cause: Throwable?,
) : Exception("Could not remove host $hostId: failed at $step", cause)
