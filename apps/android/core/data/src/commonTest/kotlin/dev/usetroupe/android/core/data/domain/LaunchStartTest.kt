package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.DeleteSessionReply
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsRequestType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** What a new chat sends for its folder and mode, and how the phone learns what an agent offers before its first chat. */
@OptIn(ExperimentalCoroutinesApi::class)
class LaunchStartTest : PlatformTest() {
    private val project = Project(ProjectId("p-web"), "web", "blue", "/src/web")
    private val entry = ComposerAgentEntry(
        id = "fake",
        configId = "fake",
        name = "Fake",
        config = StoredAgentConfig(id = "fake", configId = "fake", name = "Fake", command = "fake-agent"),
        status = AgentStatus.Ready,
    )
    private val modes = """{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]}"""
    private val models = """{"currentModelId":"opus","availableModels":[{"modelId":"opus","name":"Opus 5.6"}]}"""

    private fun host(reply: String = """{"sessionId":"s1","modes":$modes,"models":$models}""") = FakeHostLink().apply {
        respond(WsRequestType.ListAgents, emptyList<WsAgentSummary>())
        respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        respond(WsRequestType.CreateSession, Fixtures.create(reply))
        respond(WsRequestType.SetMode, Empty)
        respond(WsRequestType.DeleteSession, DeleteSessionReply(deleted = true))
        respond(WsRequestType.DisposeEphemeralSession, Empty)
        respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
        respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
    }

    private fun domain(link: FakeHostLink, scope: CoroutineScope) =
        HostDomain(link, scope, "host-1", clock = { 1_700_000_000_000 }, deviceId = { "phone-1" })

    /** The first `create_session` as it goes over the socket. */
    private fun FakeHostLink.created() =
        WsMethods.CreateSession.request("r", callsOf(WsRequestType.CreateSession).single().payload as CreateSessionPayload).payload

    private val agent = AgentId(Fixtures.AGENT)

    @Test
    fun `a chat in this folder names the path of the project`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        domain(link, backgroundScope).actions.newChat(project, entry, draft = "go")
        assertEquals(
            Fixtures.json("""{"agentId":"${Fixtures.AGENT}","cwd":"/src/web","mcpServers":[],"ephemeral":false,"projectId":"p-web"}"""),
            link.created(),
        )
    }

    @Test
    fun `a chat in a worktree names the path of the worktree and the project`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        domain(link, backgroundScope).actions.newChat(project, entry, draft = "go", cwd = "/src/web/.termul/worktrees/1a2b3c4d")
        assertEquals(
            Fixtures.json("""{"agentId":"${Fixtures.AGENT}","cwd":"/src/web/.termul/worktrees/1a2b3c4d","mcpServers":[],"ephemeral":false,"projectId":"p-web"}"""),
            link.created(),
        )
    }

    @Test
    fun `the picked mode is set before the first prompt goes out`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        assertIs<NewChatResult.Started>(domain(link, backgroundScope).actions.newChat(project, entry, draft = "go", modeId = "plan"))
        runCurrent()
        assertEquals(SetModePayload(agent, SessionId("s1"), "plan"), link.callsOf(WsRequestType.SetMode).single().payload)
        val order = link.calls.map { it.type }
        assertTrue(order.indexOf("set_mode") in 0 until order.indexOf("send_prompt"), "$order")
    }

    @Test
    fun `the mode the session already has is not sent`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        assertIs<NewChatResult.Started>(domain(link, backgroundScope).actions.newChat(project, entry, draft = "go", modeId = "default"))
        assertTrue(link.callsOf(WsRequestType.SetMode).isEmpty())
    }

    @Test
    fun `a refused mode sends no prompt and leaves no chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = host().apply { refuse(WsRequestType.SetMode, "agent_error", "Unknown mode.") }
        val result = domain(link, backgroundScope).actions.newChat(project, entry, draft = "go", modeId = "plan")
        runCurrent()
        assertEquals(NewChatResult.Failed("mode_refused", "Fake did not switch to the mode you picked, so nothing was sent. Unknown mode."), result)
        assertTrue(link.sentPrompts.isEmpty())
        assertEquals(1, link.callsOf(WsRequestType.DeleteSession).size)
    }

    @Test
    fun `an agent without modes ignores a default nobody picked`() = runTest(UnconfinedTestDispatcher()) {
        val link = host("""{"sessionId":"s1"}""").apply { refuse(WsRequestType.SetMode, "agent_error", "No modes.") }
        val actions = domain(link, backgroundScope).actions
        assertIs<NewChatResult.Started>(actions.newChat(project, entry, draft = "go", modeId = "default", modePicked = false))
        assertTrue(link.callsOf(WsRequestType.SetMode).isEmpty())
        assertIs<NewChatResult.Failed>(actions.newChat(project, entry, draft = "go", modeId = "plan"))
    }

    /** Claude, as it starts a session in [mode]. */
    private fun claudeIn(mode: String) = host(
        """{"sessionId":"s1","modes":{"currentModeId":"$mode","availableModes":[{"id":"default","name":"Default"},{"id":"acceptEdits","name":"Accept edits"},{"id":"plan","name":"Plan"},{"id":"auto","name":"Auto"},{"id":"bypassPermissions","name":"Bypass"}]}}""",
    )
    private val claude = entry.copy(id = "claude-acp", configId = "acp-registry:claude-acp", name = "Claude Code")

    /** The modes set before the first prompt of a chat that shows [shown], which nobody picked, on an agent that starts in [real]. */
    private suspend fun TestScope.modesSet(shown: String, real: String): List<String> {
        val link = claudeIn(real)
        assertIs<NewChatResult.Started>(domain(link, backgroundScope).actions.newChat(project, claude, draft = "go", modeId = shown, modePicked = false))
        runCurrent()
        assertEquals(1, link.sentPrompts.size)
        return link.calls.takeWhile { it.type != "send_prompt" }.mapNotNull { (it.payload as? SetModePayload)?.modeId }
    }

    @Test
    fun `an agent that starts in a looser mode than the one shown is put on the one shown`() = runTest(UnconfinedTestDispatcher()) {
        assertEquals(listOf("auto"), modesSet(shown = "auto", real = "bypassPermissions"))
        assertEquals(listOf("acceptEdits"), modesSet(shown = "acceptEdits", real = "bypassPermissions"))
        assertEquals(listOf("acceptEdits"), modesSet(shown = "acceptEdits", real = "auto"))
        assertEquals(listOf("default"), modesSet(shown = "default", real = "auto"))
        assertEquals(listOf("plan"), modesSet(shown = "plan", real = "default"))
        assertEquals(listOf("default"), modesSet(shown = "default", real = "plan"), "Claude may judge commands itself in its plan mode")
    }

    @Test
    fun `an old mode on the phone never loosens a chat`() = runTest(UnconfinedTestDispatcher()) {
        assertEquals(emptyList(), modesSet(shown = "auto", real = "default"))
        assertEquals(emptyList(), modesSet(shown = "bypassPermissions", real = "auto"))
        assertEquals(emptyList(), modesSet(shown = "bypassPermissions", real = "bypassPermissions"))
    }

    @Test
    fun `an agent set up by hand is judged by the agent it was made from`() = runTest(UnconfinedTestDispatcher()) {
        val link = host("""{"sessionId":"s1","modes":{"currentModeId":"approve","availableModes":[{"id":"approve","name":"Approve"},{"id":"auto","name":"Auto"}]}}""")
        val goose = entry.copy(config = entry.config!!.copy(templateId = "goose"))
        assertIs<NewChatResult.Started>(domain(link, backgroundScope).actions.newChat(project, goose, draft = "go", modeId = "auto", modePicked = false))
        assertTrue(link.callsOf(WsRequestType.SetMode).isEmpty(), "auto never asks there, whatever its name says")
    }

    @Test
    fun `an agent that stays in its looser mode gets no prompt`() = runTest(UnconfinedTestDispatcher()) {
        val link = claudeIn("bypassPermissions").apply { refuse(WsRequestType.SetMode, "agent_error", "Unknown mode.") }
        val result = domain(link, backgroundScope).actions.newChat(project, claude, draft = "go", modeId = "auto", modePicked = false)
        assertEquals(NewChatResult.Failed("mode_refused", "Claude Code did not switch to the mode shown, so nothing was sent. Unknown mode."), result)
        assertTrue(link.sentPrompts.isEmpty())
        assertEquals(1, link.callsOf(WsRequestType.DeleteSession).size)
    }

    @Test
    fun `an empty chat that could not be deleted is named`() = runTest(UnconfinedTestDispatcher()) {
        val link = host().apply {
            refuse(WsRequestType.SetMode, "agent_error", "Unknown mode.")
            refuse(WsRequestType.DeleteSession, "SESSION_DELETE_FAILED")
        }
        assertEquals(
            NewChatResult.Failed("mode_refused", "Fake did not switch to the mode you picked, so nothing was sent. Unknown mode. An empty chat stayed on the computer."),
            domain(link, backgroundScope).actions.newChat(project, entry, draft = "go", modeId = "plan"),
        )
    }

    @Test
    fun `the session an agent was asked with goes even when nobody waits any more`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        link.hold(WsRequestType.StoreWrite)
        val asked = backgroundScope.launch { domain(link, backgroundScope).asker.ask(project, entry, modelId = null) }
        asked.cancel()
        runCurrent()
        assertEquals(AgentSessionPayload(agent, SessionId("s1")), link.callsOf(WsRequestType.DisposeEphemeralSession).single().payload)
    }

    @Test
    fun `a catalog the host did not store is sent again with the next chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = host().apply { refuse(WsRequestType.StoreWrite, "store_failed") }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" })
        val controls = SessionControls(modes = SessionModeState("default", listOf(SessionMode("default", "Default"))))
        catalogs.keep("fake", controls)
        link.respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        repeat(2) { catalogs.keep("fake", controls) }
        assertEquals(2, link.callsOf(WsRequestType.StoreWrite).size)
    }

    @Test
    fun `an agent is asked what it offers with a session that leaves no chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        val domain = domain(link, backgroundScope)

        val offered = assertIs<AskResult.Offered>(domain.asker.ask(project, entry, modelId = null)).controls

        assertEquals(listOf("opus" to "Opus 5.6"), offered.modelChoices)
        assertEquals(
            Fixtures.json("""{"agentId":"${Fixtures.AGENT}","cwd":"/src/web","mcpServers":[],"ephemeral":true,"projectId":"p-web"}"""),
            link.created(),
        )
        assertEquals(AgentSessionPayload(agent, SessionId("s1")), link.callsOf(WsRequestType.DisposeEphemeralSession).single().payload)
        assertEquals("opus", domain.catalogs.catalogs.value["fake"]?.controls?.currentModelId)
    }

    @Test
    fun `a chat that starts while the agent is asked shares its agent`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        val spawned = link.hold(WsRequestType.SpawnAgent)
        val domain = domain(link, backgroundScope)
        val actions = domain.actions
        val asked = async { domain.asker.ask(project, entry, modelId = null) }
        val chat = async { actions.newChat(project, entry, draft = "go") }
        spawned.complete(Unit)
        assertIs<AskResult.Offered>(asked.await())
        assertEquals(agent, assertIs<NewChatResult.Started>(chat.await()).agentId)
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `an agent that did not start is started again`() = runTest(UnconfinedTestDispatcher()) {
        val link = host().apply { refuse(WsRequestType.SpawnAgent, "spawn_failed", "npx not found") }
        val actions = domain(link, backgroundScope).actions
        assertIs<NewChatResult.Failed>(actions.newChat(project, entry, draft = "go"))
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        assertIs<NewChatResult.Started>(actions.newChat(project, entry, draft = "go"))
    }

    @Test
    fun `what a new session offers is kept under the key of this phone`() = runTest(UnconfinedTestDispatcher()) {
        val link = host()
        domain(link, backgroundScope).actions.newChat(project, entry, draft = "go")
        runCurrent()
        assertEquals(
            StoreWritePayload(
                "device/phone-1/agents/model-catalog/fake",
                Fixtures.json("""{"_version":1,"data":{"models":$models,"modes":$modes,"settings":{"":{"options":[],"at":1700000000000}},"updatedAt":1700000000000}}"""),
            ),
            link.callsOf(WsRequestType.StoreWrite).single().payload,
        )
    }

    @Test
    fun `a kept catalog is read back`() = runTest(UnconfinedTestDispatcher()) {
        val stored = """{"_version":1,"data":{"models":null,"modelOption":{"id":"model","name":"Model","currentValue":"gpt","options":[{"value":"gpt","name":"GPT"}]},"modes":$modes,"effortOption":{"id":"reasoning","name":"Reasoning","currentValue":"high","options":[{"value":"high","name":"High"}]},"updatedAt":5}}"""
        val link = host().apply { respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json(stored), revision = 3)) }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" })

        catalogs.load("fake")

        assertEquals(StoreReadPayload("device/phone-1/agents/model-catalog/fake"), link.callsOf(WsRequestType.StoreRead).single().payload)
        val held = catalogs.catalogs.value.getValue("fake")
        assertEquals(listOf("gpt" to "GPT"), held.controls.modelChoices)
        assertEquals("gpt", held.controls.currentModelId)
        assertEquals("default", held.controls.currentModeId)
        val effort = held.settingsOf("gpt")
        assertEquals("reasoning", effort?.options?.single()?.id)
        assertEquals(0, effort?.at, "an older app kept only the effort, so the agent is asked again")
        assertNull(held.settingsOf("gpt-mini"), "and only that of one model")

        catalogs.load("fake")
        assertEquals(1, link.callsOf(WsRequestType.StoreRead).size, "it is read once")
    }
}
