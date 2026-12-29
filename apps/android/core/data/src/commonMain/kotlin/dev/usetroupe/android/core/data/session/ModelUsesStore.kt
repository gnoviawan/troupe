package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive

/** What a chat on a computer ran with: the model of an agent, and what that was set to. */
@Serializable
data class ModelUse(
    val hostId: String,
    val agentId: String,
    val modelId: String,
    /** The model's name as it was drawn. */
    val name: String = modelId,
    /** The name of the effort; null when the model has none. */
    val effort: String? = null,
    /** The agent's id of the option that holds the effort. */
    val effortId: String? = null,
    /** The value of each setting of the model, the effort too, by the agent's option id. */
    val settings: Map<String, JsonPrimitive> = emptyMap(),
) {
    val effortValue: String? get() = effortId?.let { settings[it]?.content }

    internal fun sameAs(other: ModelUse): Boolean =
        hostId == other.hostId && agentId == other.agentId && modelId == other.modelId && effort == other.effort
}

/** The models this phone last ran chats with, and what they were set to. */
interface ModelUsesStore {
    /** The newest first. A model is in it once for each effort it ran with. */
    val uses: StateFlow<List<ModelUse>>

    /** [uses] has [use] at once; the write to disk follows. */
    suspend fun used(use: ModelUse)

    suspend fun forget(which: (ModelUse) -> Boolean)
}

/** What [modelId] was last set to on this computer; null when nothing is remembered. */
fun List<ModelUse>.last(hostId: String, agentId: String, modelId: String): ModelUse? =
    firstOrNull { it.hostId == hostId && it.agentId == agentId && it.modelId == modelId }

/** What [modelId] was last set to, but with the effort named [effort], which it ran with too. */
fun List<ModelUse>.settingsWith(hostId: String, agentId: String, modelId: String, effort: String?): Map<String, JsonPrimitive> {
    val level = firstOrNull { it.hostId == hostId && it.agentId == agentId && it.modelId == modelId && it.effort == effort }
    return last(hostId, agentId, modelId)?.settings.orEmpty() +
        level?.settings.orEmpty().filterKeys { it == level?.effortId }
}

/** The name of the effort each model of [agentId] last ran with, by model id. The list is of one computer. */
fun List<ModelUse>.lastEfforts(agentId: String): Map<String, String> =
    filter { it.agentId == agentId }
        .distinctBy { it.modelId }
        .mapNotNull { use -> use.effort?.let { use.modelId to it } }
        .toMap()

private const val MAX_USES = 200

private fun List<ModelUse>.with(use: ModelUse): List<ModelUse> = (listOf(use) + filterNot { it.sameAs(use) }).take(MAX_USES)

class InMemoryModelUsesStore : ModelUsesStore {
    private val all = MutableStateFlow<List<ModelUse>>(emptyList())
    override val uses: StateFlow<List<ModelUse>> = all.asStateFlow()

    override suspend fun used(use: ModelUse) {
        all.value = all.value.with(use)
    }

    override suspend fun forget(which: (ModelUse) -> Boolean) {
        all.value = all.value.filterNot(which)
    }
}

/** [ModelUsesStore] in the settings preferences file. Used from the main thread. */
class DataStoreModelUsesStore private constructor(
    private val dataStore: DataStore<Preferences>,
    stored: List<ModelUse>,
) : ModelUsesStore {
    private val all = MutableStateFlow(stored)
    override val uses: StateFlow<List<ModelUse>> = all.asStateFlow()

    override suspend fun used(use: ModelUse) {
        if (all.value.firstOrNull() != use) write(all.value.with(use))
    }

    /** Forgets what ran on the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) = forget { it.hostId !in hostIds }

    override suspend fun forget(which: (ModelUse) -> Boolean) {
        val kept = all.value.filterNot(which)
        if (kept.size < all.value.size) write(kept)
    }

    private suspend fun write(next: List<ModelUse>) {
        all.value = next
        val text = Json.encodeToString(FORMAT, next)
        withContext(NonCancellable) { dataStore.edit { it[KEY] = text } }
    }

    companion object {
        private val KEY = stringPreferencesKey("model_uses")
        private val FORMAT = ListSerializer(ModelUse.serializer())
        private val READ = Json { ignoreUnknownKeys = true }

        suspend fun load(dataStore: DataStore<Preferences>): DataStoreModelUsesStore {
            val text = dataStore.data.first()[KEY]
            return DataStoreModelUsesStore(dataStore, text?.let { runCatching { READ.decodeFromString(FORMAT, it) }.getOrNull() }.orEmpty())
        }
    }
}
