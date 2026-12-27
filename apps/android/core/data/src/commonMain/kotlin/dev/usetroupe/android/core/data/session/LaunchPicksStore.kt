package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json

/** What the user picked for the last chat in one project; a null follows the agent. */
@Serializable
data class LaunchPicks(
    val agentId: String,
    val modelId: String? = null,
    val effort: String? = null,
    val modeId: String? = null,
)

/** The last picks of each project, kept on this phone. A null project is the quick chats. */
interface LaunchPicksStore {
    fun last(hostId: String, projectId: String?): LaunchPicks?

    /** [last] answers [picks] at once; the write to disk follows. */
    suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks)
}

class InMemoryLaunchPicksStore : LaunchPicksStore {
    private val picks = mutableMapOf<String, LaunchPicks>()

    override fun last(hostId: String, projectId: String?): LaunchPicks? = picks[launchKey(hostId, projectId)]

    override suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks) {
        this.picks[launchKey(hostId, projectId)] = picks
    }
}

/** [LaunchPicksStore] in the settings preferences file. Used from the main thread. */
class DataStoreLaunchPicksStore private constructor(
    private val dataStore: DataStore<Preferences>,
    private var all: Map<String, LaunchPicks>,
) : LaunchPicksStore {
    override fun last(hostId: String, projectId: String?): LaunchPicks? = all[launchKey(hostId, projectId)]

    override suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks) {
        val key = launchKey(hostId, projectId)
        if (all[key] == picks) return
        // The newest stay when there are too many.
        all = (all - key + (key to picks)).entries.toList().takeLast(MAX_PROJECTS).associate { it.key to it.value }
        val text = Json.encodeToString(FORMAT, all)
        withContext(NonCancellable) { dataStore.edit { it[KEY] = text } }
    }

    companion object {
        private const val MAX_PROJECTS = 100
        private val KEY = stringPreferencesKey("launch_picks")
        private val FORMAT = MapSerializer(String.serializer(), LaunchPicks.serializer())
        private val READ = Json { ignoreUnknownKeys = true }

        suspend fun load(dataStore: DataStore<Preferences>): DataStoreLaunchPicksStore {
            val text = dataStore.data.first()[KEY]
            val all = text?.let { runCatching { READ.decodeFromString(FORMAT, it) }.getOrNull() }.orEmpty()
            return DataStoreLaunchPicksStore(dataStore, all)
        }
    }
}

private fun launchKey(hostId: String, projectId: String?): String = "$hostId/${projectId.orEmpty()}"
