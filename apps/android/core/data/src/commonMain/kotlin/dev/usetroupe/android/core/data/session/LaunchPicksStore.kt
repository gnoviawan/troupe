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
import kotlinx.serialization.json.JsonPrimitive

/** What the user picked for the last chat in one project; a null follows the agent. */
@Serializable
data class LaunchPicks(
    val agentId: String,
    val modelId: String? = null,
    val modeId: String? = null,
    /** What each model was set to in this project, by option id. For a model that is not here [ModelUse] knows what it ran with elsewhere. */
    val settings: Map<String, Map<String, JsonPrimitive>> = emptyMap(),
    /** The level of [modelId] as an older app saved it, without the option it is of. It goes with the next chat. */
    val effort: String? = null,
)

/** The last picks of each project, kept on this phone. A null project is the quick chats. */
interface LaunchPicksStore {
    fun last(hostId: String, projectId: String?): LaunchPicks?

    /** What was picked last on this computer, in whichever project. */
    fun lastOn(hostId: String): LaunchPicks?

    /** [last] and [lastOn] answer [picks] at once; the write to disk follows. */
    suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks)
}

class InMemoryLaunchPicksStore : LaunchPicksStore {
    private val picks = mutableMapOf<String, LaunchPicks>()

    override fun last(hostId: String, projectId: String?): LaunchPicks? = picks[launchKey(hostId, projectId)]

    override fun lastOn(hostId: String): LaunchPicks? = picks.newestOf(hostId)

    override suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks) {
        val key = launchKey(hostId, projectId)
        this.picks.remove(key)
        this.picks[key] = picks
    }
}

/** [LaunchPicksStore] in the settings preferences file. Used from the main thread. */
class DataStoreLaunchPicksStore private constructor(
    private val dataStore: DataStore<Preferences>,
    /** The newest pick comes last. */
    private var all: Map<String, LaunchPicks>,
) : LaunchPicksStore {
    override fun last(hostId: String, projectId: String?): LaunchPicks? = all[launchKey(hostId, projectId)]

    override fun lastOn(hostId: String): LaunchPicks? = all.newestOf(hostId)

    override suspend fun save(hostId: String, projectId: String?, picks: LaunchPicks) {
        val key = launchKey(hostId, projectId)
        if (all.entries.lastOrNull()?.let { it.key == key && it.value == picks } == true) return
        // The newest stay when there are too many.
        write((all - key + (key to picks)).entries.toList().takeLast(MAX_PROJECTS).associate { it.key to it.value })
    }

    /** Forgets the picks of the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) {
        val kept = all.filterKeys { key -> hostIds.any { key.isOn(it) } }
        if (kept.size < all.size) write(kept)
    }

    private suspend fun write(next: Map<String, LaunchPicks>) {
        all = next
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

private fun String.isOn(hostId: String): Boolean = startsWith("$hostId/")

private fun Map<String, LaunchPicks>.newestOf(hostId: String): LaunchPicks? = entries.lastOrNull { it.key.isOn(hostId) }?.value
