package dev.usetroupe.android.core.data.db

import androidx.room.ColumnInfo
import androidx.room.Entity
import androidx.room.ForeignKey
import androidx.room.Index
import androidx.room.PrimaryKey

/**
 * A saved host (spec §6.1 `SavedHost`, §6.2 Room table `hosts`).
 *
 * [publicSpki] is the **pin**: the host key this device first authenticated against. A later
 * fleet reply that carries a different key never overwrites it; see `HostRepository.mergeFleet`.
 * [routesJson] is the server's route list, in server order, as JSON: direct routes first, the
 * relay route last, never sorted (`infra/connect/src/app.ts:486-505`).
 */
@Entity(tableName = "hosts")
data class HostEntity(
    @PrimaryKey @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "name") val name: String,
    @ColumnInfo(name = "routes_json") val routesJson: String,
    @ColumnInfo(name = "public_spki") val publicSpki: String,
    @ColumnInfo(name = "fingerprint") val fingerprint: String,
    @ColumnInfo(name = "e2ee_only") val e2eeOnly: Boolean,
    /** JSON object of network key (`ConnectivityManager` network id) to the route that worked. */
    @ColumnInfo(name = "last_route_by_network") val lastRouteByNetwork: String,
    @ColumnInfo(name = "added_at") val addedAt: Long,
    @ColumnInfo(name = "last_seen_at") val lastSeenAt: Long,
    @ColumnInfo(name = "archived") val archived: Boolean = false,
)

/**
 * The enrolled device credential for one host (spec §6.2 Room table `host_keys`).
 *
 * [credential] is the AES-256-GCM ciphertext of the host-issued secret, never the secret
 * itself; only `HostRepository` holds the [dev.usetroupe.android.core.data.crypto.SecretCipher]
 * that can open it. [access] is the protocol's `DeviceAccess` (`crates/troupe-protocol/src/ws/
 * payloads.rs`: `view-only` | `full-control`).
 */
@Entity(
    tableName = "host_credentials",
    foreignKeys = [
        ForeignKey(
            entity = HostEntity::class,
            parentColumns = ["host_id"],
            childColumns = ["host_id"],
            onDelete = ForeignKey.CASCADE,
        ),
    ],
)
data class HostCredentialEntity(
    @PrimaryKey @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "credential") val credential: ByteArray,
    @ColumnInfo(name = "device_id") val deviceId: String?,
    @ColumnInfo(name = "access") val access: String,
    @ColumnInfo(name = "updated_at") val updatedAt: Long,
) {
    // Room entities with a ByteArray need explicit equals/hashCode to be data-class honest.
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is HostCredentialEntity) return false
        return hostId == other.hostId &&
            credential.contentEquals(other.credential) &&
            deviceId == other.deviceId &&
            access == other.access &&
            updatedAt == other.updatedAt
    }

    override fun hashCode(): Int {
        var result = hostId.hashCode()
        result = 31 * result + credential.contentHashCode()
        result = 31 * result + (deviceId?.hashCode() ?: 0)
        result = 31 * result + access.hashCode()
        result = 31 * result + updatedAt.hashCode()
        return result
    }

    override fun toString(): String =
        "HostCredentialEntity(hostId=$hostId, deviceId=$deviceId, access=$access, " +
            "updatedAt=$updatedAt, credential=<redacted>)"
}

/**
 * A cached chat row for instant open while the host is unreachable (spec §6.1 offline chats,
 * §6.2 `chats`). [lastSeq] with [epoch] is the resume cursor: the last event this device
 * rendered, against the server stream it came from.
 */
@Entity(
    tableName = "chats_cache",
    primaryKeys = ["host_id", "session_id"],
    foreignKeys = [
        ForeignKey(
            entity = HostEntity::class,
            parentColumns = ["host_id"],
            childColumns = ["host_id"],
            onDelete = ForeignKey.CASCADE,
        ),
    ],
    indices = [Index(value = ["host_id", "updated_at"])],
)
data class ChatCacheEntity(
    @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "session_id") val sessionId: String,
    @ColumnInfo(name = "project_id") val projectId: String?,
    @ColumnInfo(name = "title") val title: String,
    @ColumnInfo(name = "agent_id") val agentId: String?,
    @ColumnInfo(name = "updated_at") val updatedAt: Long,
    @ColumnInfo(name = "last_seq") val lastSeq: Long,
    @ColumnInfo(name = "epoch") val epoch: String?,
    @ColumnInfo(name = "unread") val unread: Int,
    /** `idle`, `streaming`, `needs-you`, `failed`: the list row's status word source. */
    @ColumnInfo(name = "status") val status: String,
)

/**
 * The last N rendered events of one chat, kept as the event JSON the UI already knows how to
 * decode (spec §6.2: "the last N rendered event JSON blobs per chat"). [seq] is the event's
 * sequence in its [epoch], so a cached transcript can be resumed without duplicates.
 */
@Entity(
    tableName = "transcript_cache",
    primaryKeys = ["host_id", "session_id", "seq"],
    foreignKeys = [
        ForeignKey(
            entity = HostEntity::class,
            parentColumns = ["host_id"],
            childColumns = ["host_id"],
            onDelete = ForeignKey.CASCADE,
        ),
    ],
)
data class TranscriptCacheEntity(
    @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "session_id") val sessionId: String,
    @ColumnInfo(name = "seq") val seq: Long,
    @ColumnInfo(name = "event_json") val eventJson: String,
    @ColumnInfo(name = "recorded_at") val recordedAt: Long,
)
