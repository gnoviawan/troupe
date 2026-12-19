package dev.usetroupe.android.nav

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import dev.usetroupe.android.core.data.session.TroupeDataStores
import kotlinx.coroutines.flow.first

/** Where the user was: restored after process death (host, project, open chat). Not secret. */
data class LastPlace(val hostId: String? = null, val projectId: String? = null, val chatId: String? = null)

/** Reads and writes [LastPlace]; a seam so ViewModel tests keep it in memory. */
interface LastPlaceStore {
    suspend fun load(): LastPlace

    suspend fun save(place: LastPlace)
}

class InMemoryLastPlaceStore(private var place: LastPlace = LastPlace()) : LastPlaceStore {
    override suspend fun load(): LastPlace = place

    override suspend fun save(place: LastPlace) {
        this.place = place
    }
}

/** [LastPlaceStore] in `files/datastore/app_state.preferences_pb`. */
class AppStateStore(private val dataStore: DataStore<Preferences>) : LastPlaceStore {
    override suspend fun load(): LastPlace {
        val prefs = dataStore.data.first()
        return LastPlace(prefs[HOST], prefs[PROJECT], prefs[CHAT])
    }

    override suspend fun save(place: LastPlace) {
        dataStore.edit { prefs ->
            fun put(key: Preferences.Key<String>, value: String?) {
                if (value == null) prefs.remove(key) else prefs[key] = value
            }
            put(HOST, place.hostId)
            put(PROJECT, place.projectId)
            put(CHAT, place.chatId)
        }
    }

    companion object {
        private val HOST = stringPreferencesKey("host_id")
        private val PROJECT = stringPreferencesKey("project_id")
        private val CHAT = stringPreferencesKey("chat_id")

        fun create(context: Context): AppStateStore =
            AppStateStore(TroupeDataStores.preferences(context, "app_state"))
    }
}
