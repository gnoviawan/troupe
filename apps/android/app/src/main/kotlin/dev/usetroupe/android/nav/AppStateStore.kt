package dev.usetroupe.android.nav

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import dev.usetroupe.android.core.data.session.TroupeDataStores
import kotlinx.coroutines.flow.first
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json

/** Where the user was: restored after process death (host, project, and the chat that was open, null when Home was). Not secret. */
data class LastPlace(val hostId: String? = null, val projectId: String? = null, val chatId: String? = null)

/** What this phone saw of a computer last, for the room a page keeps before that computer speaks. */
data class SeenComputer(
    val projects: Int = 0,
    /** Home got from it what a chat asks. An older one never says. */
    val saysWhatChatsAsk: Boolean = false,
)

/** Reads and writes [LastPlace]; a seam so ViewModel tests keep it in memory. */
interface LastPlaceStore {
    suspend fun load(): LastPlace

    /** Reads and writes in one step: several pages keep their part of the place, also at the same time. */
    suspend fun change(edit: (LastPlace) -> LastPlace)

    /** How Home was laid out last, the same on every computer. */
    suspend fun homeView(): String?

    suspend fun saveHomeView(view: String)

    /** By host id. */
    suspend fun seenComputers(): Map<String, SeenComputer>

    suspend fun saveSeenComputers(seen: Map<String, SeenComputer>)
}

class InMemoryLastPlaceStore(private var place: LastPlace = LastPlace()) : LastPlaceStore {
    override suspend fun load(): LastPlace = place

    override suspend fun change(edit: (LastPlace) -> LastPlace) {
        place = edit(place)
    }

    private var homeView: String? = null

    override suspend fun homeView(): String? = homeView

    override suspend fun saveHomeView(view: String) {
        homeView = view
    }

    private var seen: Map<String, SeenComputer> = emptyMap()

    override suspend fun seenComputers(): Map<String, SeenComputer> = seen

    override suspend fun saveSeenComputers(seen: Map<String, SeenComputer>) {
        this.seen = seen
    }
}

/** [LastPlaceStore] in `files/datastore/app_state.preferences_pb`. */
class AppStateStore(private val dataStore: DataStore<Preferences>) : LastPlaceStore {
    override suspend fun load(): LastPlace = placeIn(dataStore.data.first())

    private fun placeIn(prefs: Preferences) = LastPlace(prefs[HOST], prefs[PROJECT], prefs[CHAT])

    override suspend fun change(edit: (LastPlace) -> LastPlace) {
        dataStore.edit { prefs ->
            val place = edit(placeIn(prefs))
            fun put(key: Preferences.Key<String>, value: String?) {
                if (value == null) prefs.remove(key) else prefs[key] = value
            }
            put(HOST, place.hostId)
            put(PROJECT, place.projectId)
            put(CHAT, place.chatId)
        }
    }

    override suspend fun homeView(): String? = dataStore.data.first()[HOME_VIEW]

    override suspend fun saveHomeView(view: String) {
        dataStore.edit { it[HOME_VIEW] = view }
    }

    override suspend fun seenComputers(): Map<String, SeenComputer> {
        val prefs = dataStore.data.first()
        val projects = prefs[SEEN_PROJECTS]?.let { runCatching { Json.decodeFromString(COUNTS, it) }.getOrNull() }.orEmpty()
        val say = prefs[SEEN_ASKS].orEmpty()
        return (projects.keys + say).associateWith { SeenComputer(projects[it] ?: 0, it in say) }
    }

    override suspend fun saveSeenComputers(seen: Map<String, SeenComputer>) {
        dataStore.edit { prefs ->
            prefs[SEEN_PROJECTS] = Json.encodeToString(COUNTS, seen.mapValues { it.value.projects })
            prefs[SEEN_ASKS] = seen.filterValues { it.saysWhatChatsAsk }.keys
        }
    }

    companion object {
        private val HOST = stringPreferencesKey("host_id")
        private val PROJECT = stringPreferencesKey("project_id")
        private val CHAT = stringPreferencesKey("chat_id")
        private val HOME_VIEW = stringPreferencesKey("home_view")
        private val SEEN_PROJECTS = stringPreferencesKey("seen_projects")
        private val SEEN_ASKS = stringSetPreferencesKey("seen_asks")
        private val COUNTS = MapSerializer(String.serializer(), Int.serializer())

        fun create(context: Context): AppStateStore =
            AppStateStore(TroupeDataStores.preferences(context, "app_state"))
    }
}
