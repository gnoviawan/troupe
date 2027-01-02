package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json

/** An agent this phone started for a sign-in and did not see end. Nothing of the login is in it. */
@Serializable
data class SignInAgent(
    /** The id of the command that started it. */
    val start: String,
    val configId: String,
    val accountId: String? = null,
    /** Null until the start is answered. */
    val agentId: String? = null,
    val startedAtMs: Long,
)

/** The [SignInAgent]s of each computer, kept on this phone. Used from the main thread. */
class SignInAgents(
    private var all: Map<String, List<SignInAgent>> = emptyMap(),
    private val write: suspend (Map<String, List<SignInAgent>>) -> Unit = {},
) {
    fun of(hostId: String): List<SignInAgent> = all[hostId].orEmpty()

    /** Adds [agent], or replaces the one with the same start. On disk when this returns. */
    suspend fun put(hostId: String, agent: SignInAgent) = change(hostId) { list -> list.filter { it.start != agent.start } + agent }

    suspend fun forget(hostId: String, start: String) = change(hostId) { list -> list.filter { it.start != start } }

    private suspend fun change(hostId: String, edit: (List<SignInAgent>) -> List<SignInAgent>) {
        val list = edit(of(hostId))
        all = if (list.isEmpty()) all - hostId else all + (hostId to list)
        val now = all
        withContext(NonCancellable) { write(now) }
    }

    companion object {
        private val KEY = stringPreferencesKey("sign_in_agents")
        private val FORMAT = MapSerializer(String.serializer(), ListSerializer(SignInAgent.serializer()))
        private val READ = Json { ignoreUnknownKeys = true }

        suspend fun load(dataStore: DataStore<Preferences>): SignInAgents {
            val text = dataStore.data.first()[KEY]
            val all = text?.let { runCatching { READ.decodeFromString(FORMAT, it) }.getOrNull() }.orEmpty()
            return SignInAgents(all) { next -> dataStore.edit { it[KEY] = Json.encodeToString(FORMAT, next) } }
        }
    }
}
