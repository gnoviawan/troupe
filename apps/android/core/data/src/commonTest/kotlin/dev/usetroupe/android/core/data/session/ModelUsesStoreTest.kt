package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ModelUsesStoreTest {
    private class MemoryStore : DataStore<Preferences> {
        override val data = MutableStateFlow(emptyPreferences())

        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences =
            transform(data.value).also { data.value = it }
    }

    private fun use(agent: String, model: String, effort: String?, host: String = "host-1") =
        ModelUse(host, agent, model, model, effort, effort?.let { "effort" }, effort?.let { mapOf("effort" to JsonPrimitive(it.lowercase())) }.orEmpty())

    @Test
    fun aModelIsRememberedWithWhatItWasLastSetTo() = runTest {
        val disk = MemoryStore()
        DataStoreModelUsesStore.load(disk).apply {
            used(use("claude", "opus", "High"))
            used(use("claude", "sonnet", "Low"))
            used(use("claude", "opus", "Max"))
            used(use("cursor", "auto", null))
        }

        val uses = DataStoreModelUsesStore.load(disk).uses.value
        assertEquals(JsonPrimitive("max"), uses.last("host-1", "claude", "opus")?.settings?.get("effort"))
        assertEquals(mapOf("opus" to "Max", "sonnet" to "Low"), uses.lastEfforts("claude"))
        assertEquals(emptyMap(), uses.lastEfforts("cursor"), "this one has no effort")
        assertNull(uses.last("host-2", "claude", "opus"))
    }

    @Test
    fun theNewestFiveCanBeReadAndTheSameOneAgainMovesToTheFront() = runTest {
        val store = InMemoryModelUsesStore()
        listOf("a", "b", "c", "d", "e", "f").forEach { store.used(use("claude", it, "High")) }
        store.used(use("claude", "b", "High"))
        store.used(use("codex", "f", "Low"))

        assertEquals(
            listOf("codex f Low", "claude b High", "claude f High", "claude e High", "claude d High"),
            store.uses.value.take(5).map { "${it.agentId} ${it.modelId} ${it.effort}" },
        )
    }

    @Test
    fun anEarlierEffortComesWithTheNewestOfTheOtherSettings() = runTest {
        val store = InMemoryModelUsesStore()
        fun ran(effort: String, speed: String) =
            ModelUse("host-1", "claude", "opus", "Opus", effort, "effort", mapOf("effort" to JsonPrimitive(effort.lowercase()), "speed" to JsonPrimitive(speed)))
        store.used(ran("High", "standard"))
        store.used(ran("Low", "fast"))
        assertEquals(
            mapOf("effort" to JsonPrimitive("high"), "speed" to JsonPrimitive("fast")),
            store.uses.value.settingsWith("host-1", "claude", "opus", "High"),
        )
    }

    @Test
    fun aRemovedComputerTakesItsUsesAlong() = runTest {
        val disk = MemoryStore()
        DataStoreModelUsesStore.load(disk).apply {
            used(use("claude", "opus", "High"))
            used(use("claude", "opus", "Low", host = "host-10"))
            keepOnly(listOf("host-10"))
        }
        assertEquals(listOf("host-10"), DataStoreModelUsesStore.load(disk).uses.value.map { it.hostId })
    }
}
