package dev.usetroupe.android.core.data.host

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.data.db.HostCredentialEntity
import dev.usetroupe.android.core.data.db.HostEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.withTransaction
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.net.connect.ConnectRoute
import dev.usetroupe.android.core.net.connect.FleetHost
import dev.usetroupe.android.core.net.crypto.HostFingerprint
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json

/**
 * The saved hosts, their pin, their credential and their cached chats (spec §6.1, §8.1 item 8).
 *
 * Rules this class owns:
 * - **Dedupe by `hostId`.** [mergeFleet] upserts, so a fleet refreshed every 30 s never
 *   duplicates a host. A host that leaves the fleet is kept: it may be offline, not gone.
 * - **The pin wins.** A fleet reply that advertises a different host key never overwrites the
 *   pin; the mismatch comes back to the caller to surface at connect time.
 * - **Route order is the server's.** Stored as returned: direct routes first, relay last.
 * - **Secrets are sealed.** A credential is AES-256-GCM ciphertext in the row; only this class
 *   holds the [SecretCipher] that opens it.
 * - **Removal is ordered and resumable.** `chats → credential → key → row`, each step its own
 *   transaction, the row last so a failure is retryable.
 */
class HostRepository(
    private val db: TroupeDb,
    private val secrets: SecretCipher,
    private val hostKeys: HostKeyManager,
    private val clock: () -> Long = ::epochMillis,
    private val json: Json = DefaultJson,
) {
    /** Every saved host, archived ones included. */
    fun observeHosts(): Flow<List<SavedHost>> =
        db.hostDao().observeAll().map { rows -> rows.map(::toSavedHost) }

    /** The host picker's list: unarchived hosts by name. */
    fun observeActiveHosts(): Flow<List<SavedHost>> =
        db.hostDao().observeActive().map { rows -> rows.map(::toSavedHost) }

    fun observeHost(hostId: String): Flow<SavedHost?> =
        db.hostDao().observe(hostId).map { row -> row?.let(::toSavedHost) }

    /**
     * Writes down when the hosts in [connected] were last there: as each comes, every [everyMs] while it
     * stays, and as it goes. Then "offline since" is right after a restart too. Never returns.
     */
    suspend fun followLastSeen(connected: Flow<Set<String>>, everyMs: Long = SEEN_EVERY_MS) {
        var here = emptySet<String>()
        connected.distinctUntilChanged().collectLatest { ids ->
            val gone = here - ids
            here = ids
            var seen = ids + gone
            while (seen.isNotEmpty()) {
                val now = clock()
                // A write that began is finished: the next change of the link must not lose the last one.
                withContext(NonCancellable) {
                    try {
                        seen.forEach { db.hostDao().updateLastSeen(it, now) }
                    } catch (e: Exception) {
                        DataLog.warn("could not write when a host was last seen", e)
                    }
                }
                seen = ids
                delay(everyMs)
            }
        }
    }

    suspend fun findHost(hostId: String): SavedHost? = db.hostDao().find(hostId)?.let(::toSavedHost)

    /**
     * Upserts a `GET /v1/fleet` reply, keyed by `hostId` (spec §3.1). Returns the hosts whose
     * advertised key differs from the stored pin; they are not overwritten.
     */
    suspend fun mergeFleet(hosts: List<FleetHost>): List<HostKeyMismatch> = db.withTransaction {
        val now = clock()
        val mismatches = mutableListOf<HostKeyMismatch>()
        for (host in hosts.distinctBy { it.hostId }) {
            val existing = db.hostDao().find(host.hostId)
            if (existing == null) {
                db.hostDao().insert(
                    HostEntity(
                        hostId = host.hostId,
                        name = host.displayName,
                        routesJson = encodeRoutes(mergeRoutes(emptyList(), host.routes, now)),
                        publicSpki = host.publicSpki,
                        fingerprint = fingerprintOrEmpty(host.hostId, host.publicSpki),
                        e2eeOnly = host.e2eeOnly,
                        lastRouteByNetwork = EMPTY_HINTS,
                        addedAt = now,
                        lastSeenAt = if (host.lastSeenAtMs > 0) host.lastSeenAtMs else now,
                        archived = false,
                    )
                )
                continue
            }
            if (existing.publicSpki != host.publicSpki) {
                DataLog.warn(
                    "fleet host ${host.hostId} advertised a different key; keeping the saved pin"
                )
                mismatches +=
                    HostKeyMismatch(
                        hostId = host.hostId,
                        pinnedPublicSpki = existing.publicSpki,
                        advertisedPublicSpki = host.publicSpki,
                    )
                db.hostDao().updateLastSeen(
                    host.hostId,
                    maxOf(existing.lastSeenAt, host.lastSeenAtMs),
                )
                continue
            }
            db.hostDao().update(
                existing.copy(
                    name = host.displayName,
                    routesJson =
                        encodeRoutes(mergeRoutes(decodeRoutes(existing.routesJson), host.routes, now)),
                    e2eeOnly = host.e2eeOnly,
                    lastSeenAt = maxOf(existing.lastSeenAt, host.lastSeenAtMs),
                )
            )
        }
        mismatches
    }

    /**
     * Saves a host this device met outside the fleet: a pairing link or a manual URL. Never
     * moves an existing pin, and keeps the original `addedAt`.
     */
    suspend fun saveHost(
        hostId: String,
        name: String,
        pinnedPublicSpki: String,
        e2eeOnly: Boolean = false,
        routes: List<ConnectRoute> = emptyList(),
    ): SavedHost = db.withTransaction {
        val now = clock()
        val existing = db.hostDao().find(hostId)
        if (existing == null) {
            db.hostDao().insert(
                HostEntity(
                    hostId = hostId,
                    name = name,
                    routesJson = encodeRoutes(mergeRoutes(emptyList(), routes, now)),
                    publicSpki = pinnedPublicSpki,
                    fingerprint = fingerprintOrEmpty(hostId, pinnedPublicSpki),
                    e2eeOnly = e2eeOnly,
                    lastRouteByNetwork = EMPTY_HINTS,
                    addedAt = now,
                    lastSeenAt = now,
                    archived = false,
                )
            )
        } else {
            db.hostDao().update(
                existing.copy(
                    name = name,
                    routesJson = encodeRoutes(mergeRoutes(decodeRoutes(existing.routesJson), routes, now)),
                    e2eeOnly = e2eeOnly,
                    lastSeenAt = now,
                )
            )
        }
        checkNotNull(db.hostDao().find(hostId)) { "host $hostId was not saved" }.let(::toSavedHost)
    }

    /** Hides a host from the picker without removing its key or credential. */
    suspend fun setArchived(hostId: String, archived: Boolean) {
        db.hostDao().setArchived(hostId, archived)
    }

    /** Records the route that authenticated on network [networkKey] as this host's hint. */
    suspend fun recordLastGoodRoute(hostId: String, networkKey: String, routeUrl: String) {
        db.withTransaction {
            val row = db.hostDao().find(hostId) ?: return@withTransaction
            val hints = decodeHints(row.lastRouteByNetwork).toMutableMap()
            // Remove before inserting so a network used again moves to the newest position and
            // the cap evicts the least recently used hint, not the one inserted first.
            hints.remove(networkKey)
            hints[networkKey] = routeUrl
            while (hints.size > NETWORK_HINT_LIMIT) {
                val oldest = hints.keys.firstOrNull() ?: break
                hints.remove(oldest)
            }
            db.hostDao().updateLastRouteByNetwork(hostId, json.encodeToString(HintSerializer, hints))
        }
    }

    /** The last route that worked for [hostId] on [networkKey], if one was recorded. */
    suspend fun lastGoodRoute(hostId: String, networkKey: String): String? {
        val row = db.hostDao().find(hostId) ?: return null
        return decodeHints(row.lastRouteByNetwork)[networkKey]
    }

    /**
     * Stores an enrolled device credential. The credential is sealed before it reaches the row.
     * The host must already be saved: `host_credentials` is keyed by a foreign key to `hosts`.
     */
    suspend fun saveCredential(
        hostId: String,
        credential: String,
        deviceId: String?,
        access: AccessLevel,
    ) {
        db.hostCredentialDao().upsert(
            HostCredentialEntity(
                hostId = hostId,
                credential = secrets.seal(credential.encodeToByteArray()),
                deviceId = deviceId,
                access = access.wire,
                updatedAt = clock(),
            )
        )
    }

    /** The decrypted credential for [hostId], or null when the host is not enrolled. */
    suspend fun loadCredential(hostId: String): HostCredential? {
        val row = db.hostCredentialDao().find(hostId) ?: return null
        val credential =
            try {
                secrets.open(row.credential).decodeToString()
            } catch (e: Exception) {
                // The Keystore key is gone (restore, lock-screen reset) or the row is tampered.
                // Treat the host as un-enrolled so the user re-pairs instead of hitting AUTH_*.
                DataLog.warn("stored credential for $hostId no longer unseals; dropping it", e)
                db.hostCredentialDao().delete(hostId)
                return null
            }
        return HostCredential(
            hostId = row.hostId,
            credential = credential,
            deviceId = row.deviceId,
            access = AccessLevel.fromWire(row.access),
            updatedAt = row.updatedAt,
        )
    }

    /**
     * Removes a host in the spec's safe order: cached chats, then the credential, then the
     * Keystore key, then the row (spec §6.1 `host-management.ts:38`, §8.1 item 8).
     *
     * Each step stands alone so an interrupted removal leaves a row that can be removed again
     * rather than orphaned secrets. The first failing step is reported as
     * [HostRemovalException] and nothing after it runs.
     */
    suspend fun removeHost(hostId: String) {
        removeStep(RemovalStep.CHATS, hostId) {
            db.withTransaction {
                db.chatCacheDao().deleteForHost(hostId)
                db.transcriptCacheDao().deleteForHost(hostId)
            }
        }
        removeStep(RemovalStep.CREDENTIAL, hostId) { db.hostCredentialDao().delete(hostId) }
        removeStep(RemovalStep.KEY, hostId) { hostKeys.delete(hostId) }
        removeStep(RemovalStep.ROW, hostId) { db.hostDao().delete(hostId) }
    }

    private suspend fun removeStep(at: RemovalStep, hostId: String, block: suspend () -> Unit) {
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            DataLog.warn("host removal of $hostId failed at $at", e)
            throw HostRemovalException(at, hostId, e)
        }
    }

    private fun toSavedHost(row: HostEntity): SavedHost =
        SavedHost(
            hostId = row.hostId,
            name = row.name,
            pinnedPublicSpki = row.publicSpki,
            fingerprint = row.fingerprint,
            e2eeOnly = row.e2eeOnly,
            routes = decodeRoutes(row.routesJson),
            lastRouteByNetwork = decodeHints(row.lastRouteByNetwork),
            addedAt = row.addedAt,
            lastSeenAt = row.lastSeenAt,
            archived = row.archived,
        )

    /**
     * The stored routes with the advertised ones applied, in the advertised order. A route the
     * host stopped advertising is dropped; one it still lists keeps its original first-seen time.
     */
    private fun mergeRoutes(
        previous: List<StoredRoute>,
        advertised: List<ConnectRoute>,
        nowMs: Long,
    ): List<StoredRoute> {
        val known = previous.associateBy { it.url }
        return advertised.distinctBy { it.url }.map { route ->
            StoredRoute(
                url = route.url,
                kind = route.kind,
                source = route.source,
                firstSeenAt = known[route.url]?.firstSeenAt ?: nowMs,
                lastSeenAt = nowMs,
            )
        }
    }

    private fun encodeRoutes(routes: List<StoredRoute>): String =
        json.encodeToString(RouteListSerializer, routes)

    private fun decodeRoutes(value: String): List<StoredRoute> {
        if (value.isBlank()) return emptyList()
        return try {
            json.decodeFromString(RouteListSerializer, value)
        } catch (e: Exception) {
            // A row written by an older build, or a half-written one: reseed from the fleet.
            DataLog.warn("stored host routes are unreadable; treating the host as routeless", e)
            emptyList()
        }
    }

    private fun decodeHints(value: String): Map<String, String> {
        if (value.isBlank()) return emptyMap()
        return try {
            json.decodeFromString(HintSerializer, value)
        } catch (e: Exception) {
            DataLog.warn("stored network hints are unreadable; discarding them", e)
            emptyMap()
        }
    }

    private fun fingerprintOrEmpty(hostId: String, spki: String): String =
        try {
            HostFingerprint.of(spki)
        } catch (e: Exception) {
            DataLog.warn("host $hostId advertised a key without a usable fingerprint", e)
            ""
        }

    companion object {
        /** React keeps at most 16 network hints per host (`saved-hosts.ts:19`). */
        const val NETWORK_HINT_LIMIT = 16

        private const val EMPTY_HINTS = "{}"
        private const val SEEN_EVERY_MS = 60_000L

        private val DefaultJson = Json {
            ignoreUnknownKeys = true
            encodeDefaults = true
            explicitNulls = false
        }

        private val RouteListSerializer = ListSerializer(StoredRoute.serializer())
        private val HintSerializer = MapSerializer(String.serializer(), String.serializer())
    }
}
