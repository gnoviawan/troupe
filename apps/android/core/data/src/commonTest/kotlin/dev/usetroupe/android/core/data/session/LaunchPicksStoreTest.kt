package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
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
        val web = LaunchPicks("claude", modelId = "opus", effort = "high", modeId = "plan")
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
}
