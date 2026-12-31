package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.StoredAgentConfig
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import org.junit.Assert.assertEquals
import org.junit.Test

/** The agent sheet's groups, as the desktop's `agentGroup` (`selector-model.ts`) sorts them. */
class AgentGroupTest {
    private fun entry(configId: String, status: AgentStatus = AgentStatus.Ready, stored: Boolean = false) = ComposerAgentEntry(
        id = configId,
        configId = configId,
        name = configId,
        config = StoredAgentConfig(id = configId, name = configId, command = "npx"),
        status = status,
        stored = stored,
    )

    @Test
    fun aRegistryAgentTheHostCouldRunIsNotReadyUntilSaved() {
        assertEquals(AgentGroup.Setup, ChatMapping.group(entry("acp-registry:cline"), currentKey = "fake-longrun"))
        assertEquals(AgentGroup.Ready, ChatMapping.group(entry("fake-second", stored = true), currentKey = "fake-longrun"))
    }

    @Test
    fun theCurrentAgentCountsAsReadyOnceInstalled() {
        assertEquals(AgentGroup.Ready, ChatMapping.group(entry("acp-registry:cline"), currentKey = "acp-registry:cline"))
        assertEquals(
            AgentGroup.Install,
            ChatMapping.group(entry("acp-registry:devin", AgentStatus.InstallRequired), currentKey = "acp-registry:devin"),
        )
    }

    @Test
    fun anythingTheHostHasNotInstalledIsInstall() {
        listOf(AgentStatus.InstallRequired, AgentStatus.NeedsRuntime, AgentStatus.ManualInstall, AgentStatus.Unavailable).forEach {
            assertEquals(it.name, AgentGroup.Install, ChatMapping.group(entry("x", it, stored = true), currentKey = null))
        }
    }
}
