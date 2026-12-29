package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class LaunchPicksStoreTest {
    private class MemoryStore : DataStore<Preferences> {
        override val data = MutableStateFlow(emptyPreferences())

        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences =
            transform(data.value).also { data.value = it }
    }

    @Test
    fun eachProjectOfEachComputerKeepsItsLastPicks() = runTest {
        val disk = MemoryStore()
        val web = LaunchPicks("claude", modelId = "opus", modeId = "plan", settings = mapOf("opus" to mapOf("effort" to JsonPrimitive("low"))))
        val quick = LaunchPicks("codex")
        DataStoreLaunchPicksStore.load(disk).apply {
            save("host-1", "p-web", LaunchPicks("gemini"))
            save("host-1", "p-web", web)
            save("host-1", null, quick)
        }

        val again = DataStoreLaunchPicksStore.load(disk)
        assertEquals(web, again.last("host-1", "p-web"))
        assertEquals(quick, again.last("host-1", null))
        assertNull(again.last("host-2", "p-web"))
        assertNull(again.last("host-1", "p-api"))
    }

    @Test
    fun theLevelAnOlderAppSavedIsStillThere() = runTest {
        val disk = MemoryStore()
        disk.edit { it[stringPreferencesKey("launch_picks")] = """{"host-1/p-web":{"agentId":"claude","modelId":"opus","effort":"high","modeId":"plan"}}""" }

        assertEquals(LaunchPicks("claude", modelId = "opus", modeId = "plan", effort = "high"), DataStoreLaunchPicksStore.load(disk).last("host-1", "p-web"))
    }

    @Test
    fun theLastPickOnAComputerIsTheNewestInAnyOfItsProjects() = runTest {
        val disk = MemoryStore()
        val web = LaunchPicks("claude")
        val api = LaunchPicks("codex")
        DataStoreLaunchPicksStore.load(disk).apply {
            save("host-1", "p-web", web)
            save("host-1", "p-api", api)
            save("host-10", null, LaunchPicks("gemini"))
            assertEquals(api, lastOn("host-1"))
            save("host-1", "p-web", web)
        }

        val again = DataStoreLaunchPicksStore.load(disk)
        assertEquals(web, again.lastOn("host-1"), "the same pick again is a newer one")
        assertNull(again.lastOn("host-2"))
    }

    @Test
    fun aRemovedComputerTakesItsPicksAlong() = runTest {
        val disk = MemoryStore()
        val picks = LaunchPicks("claude")
        DataStoreLaunchPicksStore.load(disk).apply {
            save("host-1", "p-web", picks)
            save("host-10", "p-web", picks)
            keepOnly(listOf("host-10"))
            assertNull(lastOn("host-1"))
        }

        val again = DataStoreLaunchPicksStore.load(disk)
        assertNull(again.last("host-1", "p-web"))
        assertEquals(picks, again.last("host-10", "p-web"))
    }
}
