package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.host.AccessLevel
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.RefusalReason

/**
 * The socket's [HostCredentialStore] over the saved hosts (connect-relay §1.3, §6.2).
 *
 * - The credential is sealed at rest by [HostRepository]; this class never writes plaintext.
 * - The access level is not in the credential the socket hands over, so a newly issued
 *   credential keeps the access already stored (view only for a first enrollment) until
 *   [recordAccess] stores what the `authenticate` reply granted.
 * - [clearTrust] deletes the credential row, the session journal and cursors, and the
 *   Keystore key, so the next connect re-pairs with a fresh key (N1 follow-up 1). The host
 *   row and its cached chats stay: the user still sees the host and its offline chats, with
 *   "Pair again".
 * - A stored credential without a registry device id is sent under [installId], as the socket
 *   does before the host assigns one.
 */
class RepositoryHostCredentialStore(
    private val hosts: HostRepository,
    private val db: TroupeDb,
    private val hostKeys: HostKeyManager,
    private val installId: DeviceId,
) : HostCredentialStore {
    override suspend fun credential(hostId: String): HostCredential? {
        val stored = hosts.loadCredential(hostId) ?: return null
        return HostCredential(DeviceId(stored.deviceId ?: installId.value), stored.credential)
    }

    override suspend fun saveCredential(hostId: String, credential: HostCredential) {
        val access = hosts.loadCredential(hostId)?.access ?: AccessLevel.VIEW_ONLY
        hosts.saveCredential(hostId, credential.credential, credential.deviceId.value, access)
    }

    override suspend fun clearTrust(hostId: String, reason: RefusalReason) {
        DataLog.warn("host $hostId refused this device (${reason::class.simpleName}); clearing its trust")
        db.hostCredentialDao().delete(hostId)
        db.commandJournalDao().deleteForHost(hostId)
        db.sessionCursorDao().deleteForHost(hostId)
        try {
            hostKeys.delete(hostId)
        } catch (e: Exception) {
            // The credential is already gone, so the key can no longer sign anything the host
            // accepts; a stale key is re-minted on the next pairing.
            DataLog.warn("could not delete the device key for $hostId", e)
        }
    }

    /** Stores the access the host granted in its `authenticate` reply (`AuthDevice.access`). */
    suspend fun recordAccess(hostId: String, access: DeviceAccess) {
        val stored = hosts.loadCredential(hostId) ?: return
        val level = AccessLevel.fromWire(access.value)
        if (stored.access == level) return
        hosts.saveCredential(hostId, stored.credential, stored.deviceId, level)
    }

    /** True when the host has issued this device a credential that still unseals. */
    suspend fun isEnrolled(hostId: String): Boolean = hosts.loadCredential(hostId) != null
}
