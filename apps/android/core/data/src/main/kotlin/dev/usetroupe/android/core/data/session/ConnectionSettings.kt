package dev.usetroupe.android.core.data.session

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first

/** Connection choices the user makes in Settings. Not secret. */
interface ConnectionSettings {
    /**
     * Plain `http://` LAN and tailnet routes. They have no transport encryption (connect-relay
     * §4.6), so they stay off until the user turns them on; [HostSessionManager] reads the
     * current value for every socket it opens and reconnects when it changes.
     */
    val allowCleartextDirect: StateFlow<Boolean>

    suspend fun setAllowCleartextDirect(allowed: Boolean)
}

class InMemoryConnectionSettings(allowCleartextDirect: Boolean = false) : ConnectionSettings {
    private val cleartext = MutableStateFlow(allowCleartextDirect)
    override val allowCleartextDirect: StateFlow<Boolean> = cleartext.asStateFlow()

    override suspend fun setAllowCleartextDirect(allowed: Boolean) {
        cleartext.value = allowed
    }
}

/** [ConnectionSettings] in `files/datastore/settings.preferences_pb`. */
class DataStoreConnectionSettings private constructor(
    private val dataStore: DataStore<Preferences>,
    initial: Boolean,
) : ConnectionSettings {
    private val cleartext = MutableStateFlow(initial)
    override val allowCleartextDirect: StateFlow<Boolean> = cleartext.asStateFlow()

    override suspend fun setAllowCleartextDirect(allowed: Boolean) {
        dataStore.edit { it[KEY_ALLOW_CLEARTEXT_DIRECT] = allowed }
        cleartext.value = allowed
    }

    companion object {
        private val KEY_ALLOW_CLEARTEXT_DIRECT = booleanPreferencesKey("allow_cleartext_direct")

        /** Reads the stored values once, so the first socket already sees the user's choice. */
        suspend fun load(dataStore: DataStore<Preferences>): DataStoreConnectionSettings =
            DataStoreConnectionSettings(dataStore, dataStore.data.first()[KEY_ALLOW_CLEARTEXT_DIRECT] ?: false)

        suspend fun create(context: Context): DataStoreConnectionSettings =
            load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))
    }
}
