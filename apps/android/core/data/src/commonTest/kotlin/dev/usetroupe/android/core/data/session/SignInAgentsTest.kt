package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class SignInAgentsTest {
    private class MemoryStore : DataStore<Preferences> {
        override val data = MutableStateFlow(emptyPreferences())

        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences =
            transform(data.value).also { data.value = it }
    }

    @Test
    fun theNextProcessKnowsWhatTheLastOneStarted() = runTest {
        val disk = MemoryStore()
        val started = SignInAgent("start-1", "acp-registry:codex-acp", accountId = "work", startedAtMs = 5)
        SignInAgents.load(disk).apply {
            put("host-1", started)
            put("host-1", started.copy(agentId = "agent-1"))
            put("host-1", SignInAgent("start-2", "acp-registry:gemini", startedAtMs = 6))
            put("host-2", started)
            forget("host-1", "start-2")
            forget("host-2", "start-1")
        }

        val again = SignInAgents.load(disk)
        assertEquals(listOf(started.copy(agentId = "agent-1")), again.of("host-1"))
        assertTrue(again.of("host-2").isEmpty())
    }
}
