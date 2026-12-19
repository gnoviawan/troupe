package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The mutating actions: send and queue, `rate_limited` recovery, stop, permission answers, a new
 * chat, and reopening a chat with no live agent. Every assertion is over the frames the domain
 * would have sent, plus the prompt state the composer renders.
 */
@RunWith(RobolectricTestRunner::class)
class ChatActionsTest {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)
    private val projId = ProjectId("fixture-proj-a")
    private val project = Project(projId, "Proj A", "blue", "/fixture/work/proj-a")
    private val entry = ComposerAgentEntry(
        id = "fake-longrun",
        configId = "fake-longrun",
        name = "Fake Longrun",
        config = StoredAgentConfig(
            id = "fake-longrun",
            configId = "fake-longrun",
            name = "Fake Longrun",
            command = "fake-agent",
            args = listOf("--acp"),
        ),
        status = AgentStatus.Ready,
    )

    private fun chatRow(
        id: String = Fixtures.CHAT,
        projectId: ProjectId? = projId,
        config: String? = "fake-longrun",
        cwd: String = "/fixture/work/proj-a",
    ) = ChatSummary(
        id = SessionId(id),
        projectId = projectId,
        title = "Chat",
        createdAt = 1,
        updatedAt = 2,
        cwd = cwd,
        status = PersistedSessionStatus.Active,
        stableAgentNamespace = config?.let { "$CONFIG_NAMESPACE_PREFIX$it" },
    )

    @Test
    fun `send mints a turn id and sends the text`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        runCurrent()

        val result = actions.submit(chat, agent, "  hello  ")
        assertTrue(result is SubmitResult.Sent)
        runCurrent()

        val sent = link.sentPrompts.single()
        assertEquals("hello", sent.text)
        assertEquals((result as SubmitResult.Sent).turnId, sent.turnId)
        assertEquals(chat, sent.sessionId)
        assertEquals(agent, sent.agentId)
        assertNotNull(sent.turnId)
        // The default reply ends the turn, so the composer is idle again.
        assertFalse(actions.prompt(chat).value.running)
    }

    @Test
    fun `a chat the host reports busy queues instead of sending`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link, hostBusy = { it.value == Fixtures.CHAT })
        runCurrent()

        val result = actions.submit(chat, agent, "wait your turn")

        assertTrue(result is SubmitResult.Queued)
        assertTrue(link.sentPrompts.isEmpty())
        assertEquals(listOf("wait your turn"), actions.prompt(chat).value.queued.map { it.text })
    }

    @Test
    fun `a blank prompt is rejected without a frame`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        val result = actions.submit(chat, agent, "   ")
        assertTrue(result is SubmitResult.Rejected)
        assertTrue(link.sentPrompts.isEmpty())
    }

    @Test
    fun `a prompt sent while a turn runs waits in the queue and goes out when it ends`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val gate = PromptGate()
        link.promptReply = { gate.await() }
        val actions = actions(link)
        runCurrent()

        val first = actions.submit(chat, agent, "first") as SubmitResult.Sent
        runCurrent()
        assertTrue(actions.prompt(chat).value.running)

        val second = actions.submit(chat, agent, "second")
        assertTrue(second is SubmitResult.Queued)
        val queued = actions.prompt(chat).value.queued.single()
        assertEquals("second", queued.text)
        assertEquals(1, link.sentPrompts.size)

        gate.release()
        runCurrent()

        assertEquals(listOf("first", "second"), link.sentPrompts.map { it.text })
        assertEquals(first.turnId, link.sentPrompts[0].turnId)
    }

    @Test
    fun `a turn end releases a prompt requeued after rate_limited`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        var refusals = 1
        link.promptReply = {
            if (refusals-- > 0) {
                WsResult.Err(WsError(WsErrorCode("rate_limited"), "a prompt turn is already in progress"))
            } else {
                WsResult.Ok(dev.usetroupe.android.core.model.SendPromptReply.Completed(
                    dev.usetroupe.android.core.model.StopReason.EndTurn,
                ))
            }
        }
        val ends = MutableSharedFlow<TurnEnded>(extraBufferCapacity = 8)
        val actions = actions(link, ends)
        runCurrent()

        actions.submit(chat, agent, "first")
        runCurrent()
        assertEquals(1, actions.prompt(chat).value.queued.size)

        ends.emit(TurnEnded(chat, dev.usetroupe.android.core.model.TurnId("someone-elses-turn")))
        runCurrent()

        assertEquals(listOf("first", "first"), link.sentPrompts.map { it.text })
        assertFalse(actions.prompt(chat).value.running)
        assertTrue(actions.prompt(chat).value.queued.isEmpty())
    }

    @Test
    fun `a rate limited refusal puts the prompt back at the head of the queue`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.promptReply = {
            WsResult.Err(WsError(WsErrorCode("rate_limited"), "ACP_TURN_IN_PROGRESS: busy"))
        }
        val actions = actions(link)
        runCurrent()

        actions.submit(chat, agent, "retry me")
        runCurrent()

        val state = actions.prompt(chat).value
        assertFalse(state.running)
        assertEquals(listOf("retry me"), state.queued.map { it.text })
        assertNull(state.lastError)
        // Nothing spins: one send, no immediate retry against the busy host.
        assertEquals(1, link.sentPrompts.size)
    }

    @Test
    fun `a refused prompt reports its code`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.promptReply = { WsResult.Err(WsError(WsErrorCode("agent_auth_required"), "sign in first")) }
        val actions = actions(link)
        runCurrent()

        actions.submit(chat, agent, "hi")
        runCurrent()

        val state = actions.prompt(chat).value
        assertFalse(state.running)
        assertEquals("agent_auth_required", state.lastError?.code)
        assertTrue(state.queued.isEmpty())
    }

    @Test
    fun `stop sends cancel prompt for the chat's agent`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS))
        link.respond(WsRequestType.CancelPrompt, Empty)
        val gate = PromptGate()
        link.promptReply = { gate.await() }
        val actions = actions(link)
        runCurrent()
        actions.submit(chat, agent, "long turn")
        runCurrent()

        assertEquals(StopResult.Stopped, actions.stop(chat))
        gate.release()
        val call = link.callsOf(WsRequestType.CancelPrompt).single()
        val payload = call.payload as dev.usetroupe.android.core.model.AgentSessionPayload
        assertEquals(chat, payload.sessionId)
        assertEquals(agent, payload.agentId)
    }

    @Test
    fun `permission answers carry a command id and the option, and denial omits it`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.RespondPermission, Empty)
        val actions = actions(link)

        assertEquals(PermissionResult.Answered, actions.answerPermission("perm-1", agent, "allow-once"))
        assertEquals(PermissionResult.Answered, actions.answerPermission("perm-2", null, null))

        val calls = link.callsOf(WsRequestType.RespondPermission)
        val allow = calls[0].payload as dev.usetroupe.android.core.model.RespondPermissionPayload
        assertEquals("allow-once", allow.optionId)
        assertEquals(agent, allow.agentId)
        assertNotNull(calls[0].commandId)
        val deny = calls[1].payload as dev.usetroupe.android.core.model.RespondPermissionPayload
        assertNull(deny.optionId)
    }

    @Test
    fun `an already answered permission is not an error`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.refuse(WsRequestType.RespondPermission, "already_resolved", "first answer wins")
        val actions = actions(link)
        assertEquals(PermissionResult.AlreadyResolved, actions.answerPermission("perm", agent, "allow-once"))
    }

    @Test
    fun `a new project chat spawns, creates, applies the picked model and sends the draft`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        link.respond(WsRequestType.CreateSession, Fixtures.create(Fixtures.CREATE_REPLY))
        link.respond(WsRequestType.SetModel, Empty)
        val actions = actions(link)
        runCurrent()

        val result = actions.newChat(project, entry, draft = "write it", modelId = "opus-5-5")
        runCurrent()

        assertTrue(result is NewChatResult.Started)
        val started = result as NewChatResult.Started
        assertEquals(chat, started.chatId)
        assertEquals(agent, started.agentId)
        assertTrue(started.prompt is SubmitResult.Sent)

        val spawn = link.callsOf(WsRequestType.SpawnAgent).single().payload as SpawnAgentPayload
        assertEquals("fake-longrun", spawn.config.configId)
        assertEquals("fake-agent", spawn.config.command)
        assertEquals(projId, spawn.projectId)
        assertNull(spawn.sessionId)

        val create = link.callsOf(WsRequestType.CreateSession).single().payload as dev.usetroupe.android.core.model.CreateSessionPayload
        assertEquals("/fixture/work/proj-a", create.cwd)
        assertEquals(projId, create.projectId)
        assertNull(create.kind)
        assertTrue(create.mcpServers.isEmpty())

        val model = link.callsOf(WsRequestType.SetModel).single().payload as dev.usetroupe.android.core.model.SetModelPayload
        assertEquals("opus-5-5", model.modelId)
        assertEquals("write it", link.sentPrompts.single().text)
    }

    @Test
    fun `a quick chat omits cwd and sends kind quick`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        link.respond(WsRequestType.CreateSession, Fixtures.create(Fixtures.CREATE_REPLY))
        val actions = actions(link)
        runCurrent()

        val result = actions.newChat(project = null, entry = entry)
        assertTrue(result is NewChatResult.Started)

        val create = link.callsOf(WsRequestType.CreateSession).single().payload as dev.usetroupe.android.core.model.CreateSessionPayload
        assertNull(create.cwd)
        assertNull(create.projectId)
        assertEquals("quick", create.kind)
        assertTrue(link.sentPrompts.isEmpty())
    }

    @Test
    fun `a live agent for the config is reused instead of spawned`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS))
        link.respond(WsRequestType.CreateSession, Fixtures.create(Fixtures.CREATE_REPLY))
        val actions = actions(link)
        runCurrent()

        actions.newChat(project, entry)
        runCurrent()

        assertTrue(link.callsOf(WsRequestType.SpawnAgent).isEmpty())
        assertEquals(agent, (link.callsOf(WsRequestType.CreateSession).single().payload as dev.usetroupe.android.core.model.CreateSessionPayload).agentId)
    }

    @Test
    fun `an entry with no command cannot start a chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        val broken = entry.copy(config = entry.config?.copy(command = ""))
        val result = actions.newChat(project, broken)
        assertTrue(result is NewChatResult.Failed)
        assertEquals("invalid_agent_config", (result as NewChatResult.Failed).code)
    }

    @Test
    fun `a project without a path cannot start a chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        val result = actions.newChat(project.copy(path = null), entry)
        assertEquals("project_has_no_path", (result as NewChatResult.Failed).code)
    }

    @Test
    fun `reopening a chat a live agent owns spawns nothing`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(
            WsRequestType.ListAgents,
            Fixtures.agents(Fixtures.LIST_AGENTS.replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]")),
        )
        val actions = actions(link)
        runCurrent()

        val result = actions.openChat(chatRow(), entry)
        assertEquals(ReopenResult.AlreadyLive(agent), result)
        assertTrue(link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }

    @Test
    fun `reopening resumes when the agent advertises resume`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY_RESUME))
        link.respond(WsRequestType.ResumeSession, SessionReopenOutcome())
        val actions = actions(link)
        runCurrent()

        val result = actions.openChat(chatRow(), entry)
        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Resume), result)

        val spawn = link.callsOf(WsRequestType.SpawnAgent).single().payload as SpawnAgentPayload
        assertEquals(chat, spawn.sessionId)
        val resume = link.callsOf(WsRequestType.ResumeSession).single().payload as dev.usetroupe.android.core.model.SessionReopenPayload
        assertEquals(chat, resume.sessionId)
        assertEquals("/fixture/work/proj-a", resume.cwd)
        assertTrue(link.callsOf(WsRequestType.LoadSession).isEmpty())
    }

    @Test
    fun `reopening loads when the agent only advertises load session`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        link.respond(WsRequestType.LoadSession, SessionReopenOutcome())
        val actions = actions(link)
        runCurrent()

        val result = actions.openChat(chatRow(), entry)
        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), result)
        assertEquals(1, link.callsOf(WsRequestType.LoadSession).size)
        assertTrue(link.callsOf(WsRequestType.ResumeSession).isEmpty())
    }

    @Test
    fun `an agent that cannot replay history leaves the chat read-only`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY_NO_REPLAY))
        val actions = actions(link)
        runCurrent()

        val result = actions.openChat(chatRow(), entry)
        assertEquals(ReopenResult.ReadOnly(agent), result)
        assertTrue(link.callsOf(WsRequestType.ResumeSession).isEmpty())
        assertTrue(link.callsOf(WsRequestType.LoadSession).isEmpty())
    }

    @Test
    fun `a chat whose agent config is gone cannot reopen`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        val actions = actions(link)
        runCurrent()

        val result = actions.openChat(chatRow(config = null), entry = null)
        assertEquals("agent_missing", (result as ReopenResult.Failed).code)
        assertTrue(link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }

    @Test
    fun `cancelling a queued prompt removes only that prompt`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val gate = PromptGate()
        link.promptReply = { gate.await() }
        val actions = actions(link)
        runCurrent()
        actions.submit(chat, agent, "first")
        runCurrent()
        val queued = actions.submit(chat, agent, "drop me") as SubmitResult.Queued
        actions.submit(chat, agent, "keep me")

        actions.cancelQueued(chat, queued.id)

        // The first turn still holds the gate, so nothing has been flushed yet.
        assertEquals(listOf("keep me"), actions.prompt(chat).value.queued.map { it.text })
        gate.release()
    }

    private fun TestScope.actions(
        link: FakeHostLink,
        turnEnds: kotlinx.coroutines.flow.Flow<TurnEnded>? = null,
        hostBusy: (SessionId) -> Boolean = { false },
    ): ChatActions = ChatActions(
        link = link,
        agents = AgentsRepository(link, backgroundScope),
        picker = PickerRepository(link, backgroundScope),
        scope = backgroundScope,
        idFactory = { idCounter++.toString() },
        turnEnds = turnEnds,
        hostBusy = hostBusy,
    )

    private var idCounter = 0
}
