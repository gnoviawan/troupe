package dev.usetroupe.android.core.data.identity

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import dev.usetroupe.android.core.data.session.TroupeDataStores
import java.util.UUID
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * The install id: one UUID minted by this client the first time anything asks, then reused for
 * the life of the install (spec §1.2, React `web-client-identity.ts:37-42`).
 *
 * It is sent as `deviceId` until a host assigns a registry id, and it is **not** a secret. It
 * survives app restarts and is dropped by a reinstall, which is the point: a host that sees a
 * new install id treats it as a new device.
 */
class InstallIdStore(
    private val dataStore: DataStore<Preferences>,
    private val mint: () -> String = { UUID.randomUUID().toString() },
) {
    private val mutex = Mutex()

    /** The stored id, or null until the first [installId] call minted one. */
    val installId: Flow<String?> = dataStore.data.map { it[KEY_INSTALL_ID] }

    /** The install id, minting and persisting one on first use. */
    suspend fun installId(): String {
        dataStore.data.first()[KEY_INSTALL_ID]?.let { return it }
        return mutex.withLock {
            dataStore.data.first()[KEY_INSTALL_ID] ?: run {
                val minted = mint()
                dataStore.edit { preferences -> preferences[KEY_INSTALL_ID] = minted }
                // Read back rather than trust the edit's return value: two racing callers must
                // agree on the id that actually landed on disk.
                dataStore.data.first()[KEY_INSTALL_ID] ?: minted
            }
        }
    }

    companion object {
        private val KEY_INSTALL_ID = stringPreferencesKey("install_id")

        fun create(context: Context): InstallIdStore =
            InstallIdStore(TroupeDataStores.preferences(context, TroupeDataStores.IDENTITY))
    }
}
