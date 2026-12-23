package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * A subagent wears the logo of the agent that runs it (`SubagentAvatar`): an orchestrated run its
 * own agent from the record (`_meta["termul/subagent"].agent`), a native one the chat's agent.
 */
class SubagentLogoTest {
    private val chatLogo = ChatMapping.logo(Fixtures.claude)

    /** The fixture's finished turn, its subagent record naming [agent] when set. */
    private fun turn(agent: JsonObject?): TranscriptModel {
        val model = WorkFixtures.transcript()
        val record = (WorkFixtures.subagentMeta() as JsonObject).getValue(WorkMapping.SUBAGENT_META) as JsonObject
        val meta = buildJsonObject {
            put(WorkMapping.SUBAGENT_META, if (agent == null) record else JsonObject(record + ("agent" to agent)))
        }
        return model.copy(
            items = model.items.map { item ->
                if (item is TranscriptItem.ToolCall && item.toolCallId == WorkFixtures.DISPATCH) item.copy(meta = meta) else item
            },
        )
    }

    private fun work(model: TranscriptModel): ChatWorkUiState = WorkMapping.work(
        model,
        Fixtures.chat(WorkFixtures.CHAT, "Add dark mode to settings"),
        agentLive = true,
        canControl = true,
        nowMs = Fixtures.NOW,
        entries = listOf(Fixtures.claude, Fixtures.codex),
        agentLogo = chatLogo,
    )

    private fun agent(name: String, configId: String?, agentId: String) = buildJsonObject {
        put("name", name)
        if (configId != null) put("configId", configId)
        put("agentId", agentId)
    }

    @Test
    fun anOrchestratedRunWearsItsOwnAgentsLogo() {
        val work = work(turn(agent("Codex", configId = "acp-registry:codex-acp", agentId = "agent-7")))
        assertEquals("codex-acp", work.subagents.single().agentLogo?.templateId)
        assertEquals("the transcript's card reads the same logo", "codex-acp", work.subagentLogos[WorkFixtures.DISPATCH]?.templateId)
        assertEquals("the Work sheet row carries it", "codex-acp", SubagentRows.row(work.subagents.single()).agentLogo?.templateId)
    }

    @Test
    fun aNativeSubagentWearsTheChatAgentsLogo() {
        val work = work(turn(agent = null))
        assertEquals(chatLogo, work.subagents.single().agentLogo)
        assertEquals(chatLogo, work.subagentLogos[WorkFixtures.DISPATCH])
    }

    @Test
    fun anAgentTheCatalogDoesNotKnowFallsBackToTheBot() {
        val work = work(turn(agent("Mystery", configId = "custom:gone", agentId = "agent-9")))
        assertNull(work.subagents.single().agentLogo)
        assertNull(work.subagentLogos[WorkFixtures.DISPATCH])
    }
}
