package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.DeleteSessionPayload
import dev.usetroupe.android.core.model.DeleteSessionReply
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.RenameSessionPayload
import dev.usetroupe.android.core.model.RenameSessionReply
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SetDefaultProjectPayload
import dev.usetroupe.android.core.model.UpdateProjectPayload
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.TitleSource
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * The mutating actions: send and queue, `rate_limited` recovery, stop, permission answers, a new
 * chat, reopening a chat with no live agent, a chat's rename, delete and close, and the host
 * default project. Every assertion is over the frames the domain
 * would have sent, plus the prompt state the composer renders.
 */
class ChatActionsTest : PlatformTest() {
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
    fun `a prompt goes out under the turn id its bubble already has`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        runCurrent()

        assertEquals(SubmitResult.Sent(TurnId("tap-1")), actions.submit(chat, agent, "hello", turnId = TurnId("tap-1")))
        runCurrent()
        assertEquals(TurnId("tap-1"), link.sentPrompts.single().turnId)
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
    fun `a prompt with blocks sends them as content with the display copy and no text`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        runCurrent()
        val wire = listOf(ContentBlock.Text("see (a.ts)"), ContentBlock.ResourceLink(uri = "file:///w/a.ts", name = "a.ts"))
        val display = listOf(ContentBlock.Text("see @a.ts"))

        actions.submit(chat, agent, "see @a.ts", PromptBlocks(wire, display))
        runCurrent()

        val sent = link.sentPrompts.single()
        assertNull(sent.text)
        assertEquals(wire, sent.content)
        assertEquals(display, sent.displayContent)
    }

    @Test
    fun `a prompt of only an image is not blank`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        runCurrent()
        val image = ContentBlock.Image(data = "aGk=", mimeType = "image/png")

        val result = actions.submit(chat, agent, "", PromptBlocks(listOf(image)))
        runCurrent()

        assertTrue(result is SubmitResult.Sent)
        assertEquals(listOf<ContentBlock>(image), link.sentPrompts.single().content)
        assertNull(link.sentPrompts.single().displayContent)
    }

    @Test
    fun `a queued prompt keeps its attachments and hides Edit and sends them when the turn ends`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val gate = PromptGate()
        link.promptReply = { gate.await() }
        val actions = actions(link)
        runCurrent()
        actions.submit(chat, agent, "first")
        runCurrent()
        val blocks = PromptBlocks(listOf(ContentBlock.Text("look"), ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")))

        actions.submit(chat, agent, "look", blocks)
        val queued = actions.prompt(chat).value.queued.single()
        assertEquals("look", queued.text)
        assertFalse(queued.textOnly)

        gate.release()
        runCurrent()

        assertEquals(blocks.wire, link.sentPrompts.last().content)
        assertNull(link.sentPrompts.last().text)
    }

    @Test
    fun `a queued prompt of attachments alone is named after them`() {
        val photo = ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")
        assertEquals("Photo", QueuedPrompt("q1", "", 1, PromptBlocks(listOf(photo))).preview)
        assertEquals("2 photos", QueuedPrompt("q1", "", 1, PromptBlocks(listOf(photo, photo))).preview)
        assertEquals("look", QueuedPrompt("q1", "look", 1, PromptBlocks(listOf(ContentBlock.Text("look"), photo))).preview)
    }

    @Test
    fun `a queued prompt with a command shows it readable and can still be edited`() {
        val display = "\uE004review\uE005 the diff"
        val queued = QueuedPrompt("q1", display, 1, PromptBlocks(listOf(ContentBlock.Text("/review the diff")), listOf(ContentBlock.Text(display))))
        assertEquals("/review the diff", queued.preview)
        assertEquals(display, queued.displayText)
        assertTrue(queued.textOnly)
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
    fun `what waits since a refused prompt goes out before the next one`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val gate = PromptGate()
        val done = link.promptReply
        link.promptReply = {
            gate.await()
            WsResult.Err(WsError(WsErrorCode("not_found"), "That agent is gone."))
        }
        val actions = actions(link)
        runCurrent()
        actions.submit(chat, agent, "first")
        runCurrent()
        actions.submit(chat, agent, "second")
        gate.release()
        runCurrent()
        assertEquals(listOf("second"), actions.prompt(chat).value.queued.map { it.text })

        link.promptReply = done
        actions.submit(chat, agent, "third")
        runCurrent()

        assertEquals(listOf("first", "second", "third"), link.sentPrompts.map { it.text })
        assertTrue(actions.prompt(chat).value.queued.isEmpty())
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
    fun `a refusal that is read after the last end of a turn is tried once more`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val refusal = WsResult.Err(WsError(WsErrorCode("rate_limited"), "a prompt turn is already in progress"))
        val actions = actions(link)
        runCurrent()

        link.promptReply = { refusal }
        actions.submit(chat, agent, "first")
        runCurrent()
        assertEquals(1, link.sentPrompts.size)
        link.promptReply = { WsResult.Ok(SendPromptReply.Completed(dev.usetroupe.android.core.model.StopReason.EndTurn)) }
        advanceTimeBy(1_100)
        assertEquals(listOf<String?>("first", "first"), link.sentPrompts.map { it.text })
        assertTrue(actions.prompt(chat).value.queued.isEmpty())

        link.promptReply = { refusal }
        actions.submit(chat, agent, "second")
        advanceTimeBy(60_000)
        assertEquals(4, link.sentPrompts.size, "a host that goes on refusing is not asked for good")
    }

    @Test
    fun `a turn end that does not say whose it was is not ours`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val answer = CompletableDeferred<WsResult<SendPromptReply>>()
        link.promptReply = { answer.await() }
        val ends = MutableSharedFlow<TurnEnded>(extraBufferCapacity = 8)
        val actions = actions(link, ends)
        runCurrent()
        actions.submit(chat, agent, "first", turnId = TurnId("t1"))
        runCurrent()

        ends.emit(TurnEnded(chat, null))
        runCurrent()
        assertEquals(TurnId("t1"), actions.prompt(chat).value.turnId)
        answer.complete(WsResult.Err(WsError(WsErrorCode("rate_limited"), "a prompt turn is already in progress")))
        runCurrent()
        assertEquals(listOf("first"), actions.prompt(chat).value.queued.map { it.text })
    }

    @Test
    fun `a message the connection gave up on was refused by nobody`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = actions(link)
        runCurrent()
        for (failure in listOf(RequestFailure.Expired, RequestFailure.NotConnected)) {
            link.promptReply = { WsResult.Failed(failure) }
            actions.submit(chat, agent, "first")
            runCurrent()
            assertEquals(true, actions.prompt(chat).value.lastError?.unsure)
        }
        link.promptReply = { WsResult.Err(WsError(WsErrorCode("agent_auth_required"), "Sign in first.")) }
        actions.submit(chat, agent, "second")
        runCurrent()
        assertEquals(false, actions.prompt(chat).value.lastError?.unsure)
    }

    @Test
    fun `a chat the host cannot read leaves its messages unknown and one that was not asked is asked again`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.refuse(WsRequestType.GetSessionPayloadTail, "unsupported")
        assertEquals(false, link.recorded(chat, setOf("turn:t1"), sinceMs = 0)?.known)
        link.failWith(WsRequestType.GetSessionPayloadTail, RequestFailure.Closed)
        assertNull(link.recorded(chat, setOf("turn:t1"), sinceMs = 0))
        link.refuse(WsRequestType.GetSessionPayloadTail, "not_found")
        assertEquals(Recorded(emptySet()), link.recorded(chat, setOf("turn:t1"), sinceMs = 0))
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
    fun `permission answers carry a command id and the option and denial omits it`() = runTest(UnconfinedTestDispatcher()) {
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
    fun `a pick the new session already runs or does not offer is not sent`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        val reply = """{"sessionId":"${Fixtures.CHAT}","configOptions":${Fixtures.CONFIG_OPTIONS}}"""
        link.respond(WsRequestType.CreateSession, Fixtures.create(reply))
        val actions = actions(link)
        runCurrent()

        actions.newChat(project, entry, draft = "a", modelId = "opus-5-5", settings = listOf("thought_level" to JsonPrimitive("high")))
        actions.newChat(project, entry, draft = "b", modelId = "retired-model", settings = listOf("thought_level" to JsonPrimitive("ultra")))
        runCurrent()
        assertTrue(link.callsOf(WsRequestType.SetModel).isEmpty())
        assertTrue(link.callsOf(WsRequestType.SetConfigOption).isEmpty())
    }

    @Test
    fun `a new project chat spawns creates applies the picked model and sends the draft`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        link.respond(WsRequestType.CreateSession, Fixtures.create(Fixtures.CREATE_REPLY))
        link.respond(WsRequestType.SetModel, Empty)
        val actions = actions(link)
        runCurrent()

        val result = actions.newChat(project, entry, draft = "write it", modelId = "opus-5-5", turnId = TurnId("tap-1"))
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
        val sent = link.sentPrompts.single()
        assertEquals("write it", sent.text)
        assertEquals(TurnId("tap-1"), sent.turnId)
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
    fun `a reopened chat belongs to its agent before the host tells of another change`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS))
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY_RESUME))
        link.on(WsRequestType.ResumeSession) {
            link.respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
            WsResult.Ok(SessionReopenOutcome())
        }
        val actions = actions(link)
        runCurrent()

        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Resume), actions.openChat(chatRow(), entry))
        runCurrent()
        assertEquals(ReopenResult.AlreadyLive(agent), actions.openChat(chatRow(), entry))
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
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

    /**
     * A host that starts a new chat. It tells of the agent before the chat is on it and says nothing
     * when the chat arrives; [thenList] is how it answers `list_agents` from there on.
     */
    private fun newChatHost(thenList: FakeHostLink.() -> Unit) = FakeHostLink().apply {
        respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        on(WsRequestType.CreateSession) {
            thenList()
            WsResult.Ok(Fixtures.create(Fixtures.CREATE_REPLY))
        }
    }

    @Test
    fun `a second message waits for the list that shows the new chat on its agent`() = runTest(UnconfinedTestDispatcher()) {
        lateinit var listed: CompletableDeferred<Unit>
        val link = newChatHost {
            respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
            listed = hold(WsRequestType.ListAgents)
        }
        val actions = actions(link)

        assertTrue(actions.newChat(project, entry, draft = "first") is NewChatResult.Started)
        assertEquals("first", link.sentPrompts.single().text, "the first message does not wait")
        val second = async { actions.openChat(chatRow(), entry) }
        listed.complete(Unit)

        assertEquals(ReopenResult.AlreadyLive(agent), second.await())
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a second message starts no agent when the list of a new chat could not be read`() = runTest(UnconfinedTestDispatcher()) {
        val link = newChatHost { failWith(WsRequestType.ListAgents, RequestFailure.Timeout) }
        val actions = actions(link)
        assertTrue(actions.newChat(project, entry, draft = "first") is NewChatResult.Started)

        assertEquals(ReopenResult.Failed(null, "The computer did not answer."), actions.openChat(chatRow(), entry))

        link.respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
        assertEquals(ReopenResult.AlreadyLive(agent), actions.openChat(chatRow(), entry), "sent again")
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a second message waits for the list also when the one who started the chat has left`() = runTest(UnconfinedTestDispatcher()) {
        lateinit var listed: CompletableDeferred<Unit>
        val link = newChatHost {
            respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
            listed = hold(WsRequestType.ListAgents)
        }
        link.respond(WsRequestType.SetModel, Empty)
        val firstSet = link.hold(WsRequestType.SetModel)
        val actions = actions(link)

        val launcher = async { actions.newChat(project, entry, modelId = "opus-5-5") }
        assertEquals(1, link.callsOf(WsRequestType.SetModel).size)
        launcher.cancel()
        firstSet.complete(Unit)
        val set = link.hold(WsRequestType.SetModel)
        val second = async { actions.openChat(chatRow(), entry) }
        listed.complete(Unit)
        assertFalse(second.isCompleted, "the model the chat shows is not set yet")
        assertEquals(2, link.callsOf(WsRequestType.SetModel).size)

        set.complete(Unit)
        assertEquals(ReopenResult.AlreadyLive(agent), second.await())
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a new chat whose agent is gone gets a new one`() = runTest(UnconfinedTestDispatcher()) {
        val link = newChatHost { respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents())) }
        val actions = actions(link)
        assertTrue(actions.newChat(project, entry) is NewChatResult.Started)

        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.respond(WsRequestType.LoadSession, SessionReopenOutcome())
        link.watchFlow(WsWatchName.Agents).emit(WatchUpdate.AgentsState(emptyList()))

        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), actions.openChat(chatRow(), entry))
        assertEquals(2, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a reopen that ends with its computer tells the one who waits`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        link.hold(WsRequestType.SpawnAgent)
        val computer = CoroutineScope(coroutineContext + Job())
        val actions = ChatActions(link, AgentsRepository(link, computer), PickerRepository(link, computer), computer)

        val waiting = async { actions.openChat(chatRow(), entry) }
        computer.cancel()

        assertEquals(ReopenResult.Failed(null, "The computer did not answer."), waiting.await())
    }

    /** A host without an agent for the chat, that answers each start with the next of [replies]. */
    private fun startingHost(vararg replies: WsResult<Any>) = FakeHostLink().apply {
        val left = replies.toMutableList()
        respond(WsRequestType.ListAgents, emptyList<dev.usetroupe.android.core.model.WsAgentSummary>())
        on(WsRequestType.SpawnAgent) { left.removeAt(0) }
        on(WsRequestType.LoadSession) {
            respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS.replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]")))
            WsResult.Ok(SessionReopenOutcome())
        }
    }

    private val startedAgent = WsResult.Ok(Fixtures.spawn(Fixtures.SPAWN_REPLY))
    private val refusedStart = WsResult.Err(WsError(WsErrorCode("acp_error"), "no free slot"))

    @Test
    fun `two messages typed while the agent starts share it`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(startedAgent)
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val first = async { actions.openChat(chatRow(), entry) }
        val second = async { actions.openChat(chatRow(), entry) }
        started.complete(Unit)

        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), first.await())
        assertEquals(ReopenResult.AlreadyLive(agent), second.await())
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `the second of two messages gets its own try when the agent did not start for the first`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(refusedStart, startedAgent)
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val first = async { actions.openChat(chatRow(), entry) }
        val second = async { actions.openChat(chatRow(), entry) }
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
        started.complete(Unit)

        assertEquals(ReopenResult.Failed("acp_error", "no free slot"), first.await())
        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), second.await())
    }

    @Test
    fun `a start goes on for the next message when the first caller leaves`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(startedAgent)
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val first = async { actions.openChat(chatRow(), entry) }
        first.cancel()
        val second = async { actions.openChat(chatRow(), entry) }
        started.complete(Unit)

        assertEquals(ReopenResult.AlreadyLive(agent), second.await())
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a caller that leaves while it waits starts nothing and is not in the way`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(refusedStart, startedAgent)
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val first = async { actions.openChat(chatRow(), entry) }
        val second = async { actions.openChat(chatRow(), entry) }
        second.cancel()
        started.complete(Unit)

        assertEquals(ReopenResult.Failed("acp_error", "no free slot"), first.await())
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), actions.openChat(chatRow(), entry))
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

    @Test
    fun `moving a queued prompt to the head sends it next`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val gate = PromptGate()
        link.promptReply = { gate.await() }
        val actions = actions(link)
        runCurrent()
        actions.submit(chat, agent, "first")
        runCurrent()
        actions.submit(chat, agent, "second")
        val third = actions.submit(chat, agent, "third") as SubmitResult.Queued

        actions.moveQueued(chat, third.id, 0)

        assertEquals(listOf("third", "second"), actions.prompt(chat).value.queued.map { it.text })
        gate.release()
    }

    @Test
    fun `a rename shows at once and keeps the title the host stored`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        val gate = link.hold(WsRequestType.RenameSession)
        link.respond(WsRequestType.RenameSession, RenameSessionReply(chat, "Stored by host"))
        val actions = actions(link, chats = chats)
        runCurrent()

        val result = async { actions.rename(chat, "  Release notes  ") }
        runCurrent()
        assertEquals("Release notes", titleOf(chats, chat))
        assertEquals(TitleSource.LocalAlias, chats.chats.value.first { it.id == chat }.titleSource)

        gate.complete(Unit)
        assertEquals(RenameResult.Renamed("Stored by host"), result.await())
        assertEquals("Stored by host", titleOf(chats, chat))
        val call = link.callsOf(WsRequestType.RenameSession).single()
        assertEquals(RenameSessionPayload(chat, "Release notes"), call.payload)
        assertNull(call.commandId, "rename_session is not ledgered")
    }

    @Test
    fun `a blank or unchanged title sends nothing`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        val actions = actions(link, chats = chats)
        runCurrent()

        assertEquals(RenameResult.Unchanged, actions.rename(chat, "   "))
        assertEquals(RenameResult.Unchanged, actions.rename(chat, " record fixtures "))
        assertTrue(link.callsOf(WsRequestType.RenameSession).isEmpty())
        assertEquals("record fixtures", titleOf(chats, chat))
    }

    @Test
    fun `a refused rename puts back the title the host last stored`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        link.refuse(WsRequestType.RenameSession, "not_found", "persisted session not found")
        val actions = actions(link, chats = chats)
        runCurrent()

        val result = actions.rename(chat, "Never stored")

        assertEquals(RenameResult.Failed("not_found", "persisted session not found"), result)
        assertEquals("record fixtures", titleOf(chats, chat))
        assertEquals(TitleSource("derived_first_message"), chats.chats.value.first { it.id == chat }.titleSource)
    }

    @Test
    fun `a rename with no connection fails and keeps the old title`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        link.failWith(WsRequestType.RenameSession, RequestFailure.NotConnected)
        val actions = actions(link, chats = chats)
        runCurrent()

        val result = actions.rename(chat, "Offline title") as RenameResult.Failed

        assertNull(result.code)
        assertEquals("Not connected to the computer.", result.message)
        assertEquals("record fixtures", titleOf(chats, chat))
    }

    @Test
    fun `an older rename that fails never undoes a newer one`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        val gate = link.hold(WsRequestType.RenameSession)
        link.on(WsRequestType.RenameSession) { payload ->
            val title = (payload as RenameSessionPayload).title
            if (title == "first") {
                WsResult.Err(WsError(WsErrorCode.Unsupported, "disk full"))
            } else {
                WsResult.Ok(RenameSessionReply(chat, title))
            }
        }
        val actions = actions(link, chats = chats)
        runCurrent()

        val first = async { actions.rename(chat, "first") }
        val second = async { actions.rename(chat, "second") }
        runCurrent()
        gate.complete(Unit)

        assertTrue(first.await() is RenameResult.Failed)
        assertEquals(RenameResult.Renamed("second"), second.await())
        assertEquals("second", titleOf(chats, chat))
    }

    @Test
    fun `a delete is ledgered and the row leaves when the host confirms`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        link.respond(WsRequestType.DeleteSession, DeleteSessionReply(deleted = true))
        val actions = actions(link, chats = chats)
        runCurrent()

        assertEquals(DeleteResult.Deleted, actions.delete(chat))

        val call = link.callsOf(WsRequestType.DeleteSession).single()
        assertEquals(DeleteSessionPayload(chat), call.payload)
        assertNotNull(call.commandId)
        assertFalse(chats.chats.value.any { it.id == chat })
        assertEquals(listOf("sess-da8ce08a"), chats.chats.value.map { it.id.value })
    }

    @Test
    fun `deleting a chat that is already gone is still a delete`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        link.respond(WsRequestType.DeleteSession, DeleteSessionReply(deleted = false))
        val actions = actions(link, chats = chats)
        runCurrent()

        assertEquals(DeleteResult.Deleted, actions.delete(chat))
        assertFalse(chats.chats.value.any { it.id == chat })
    }

    @Test
    fun `a refused delete keeps the row`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = chatList(link)
        link.refuse(WsRequestType.DeleteSession, "SESSION_DELETE_FAILED", "failed to delete persisted session")
        val actions = actions(link, chats = chats)
        runCurrent()

        assertEquals(
            DeleteResult.Failed("SESSION_DELETE_FAILED", "failed to delete persisted session"),
            actions.delete(chat),
        )
        assertTrue(chats.chats.value.any { it.id == chat })
    }

    @Test
    fun `close ends the session on the agent that owns the chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
        link.respond(WsRequestType.CloseSession, Empty)
        val actions = actions(link)
        runCurrent()
        assertEquals(1, link.callsOf(WsRequestType.ListAgents).size)

        assertEquals(CloseResult.Closed, actions.close(chat))

        val call = link.callsOf(WsRequestType.CloseSession).single()
        assertEquals(AgentSessionPayload(agent, chat), call.payload)
        assertNotNull(call.commandId, "close_session is ledgered")
        assertEquals(2, link.callsOf(WsRequestType.ListAgents).size, "the agent list is read again")
    }

    @Test
    fun `an agent that cannot close a session answers unsupported and the chat still closes`() =
        runTest(UnconfinedTestDispatcher()) {
            val link = FakeHostLink()
            link.respond(WsRequestType.ListAgents, Fixtures.agents(ownedAgents()))
            link.refuse(WsRequestType.CloseSession, "unsupported", "agent does not support session/close")
            val gate = PromptGate()
            link.promptReply = { gate.await() }
            val actions = actions(link)
            runCurrent()
            actions.submit(chat, agent, "long turn")
            actions.submit(chat, agent, "queued behind it")

            val result = actions.close(chat)

            assertEquals(CloseResult.Failed("unsupported", "agent does not support session/close"), result)
            assertEquals(PromptState(), actions.prompt(chat).value)
            gate.release()
        }

    @Test
    fun `closing a chat no agent owns sends nothing`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS))
        val actions = actions(link)
        runCurrent()

        assertEquals(CloseResult.NotLive, actions.close(chat))
        assertTrue(link.callsOf(WsRequestType.CloseSession).isEmpty())
    }

    @Test
    fun `a chat closed while its agent starts closes on that agent`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(startedAgent)
        link.respond(WsRequestType.CloseSession, Empty)
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val opened = async { actions.openChat(chatRow(), entry) }
        val closed = async { actions.close(chat) }
        runCurrent()
        assertTrue(link.callsOf(WsRequestType.CloseSession).isEmpty(), "the start has the chat")
        started.complete(Unit)

        assertEquals(ReopenResult.Reopened(agent, ReopenMethod.Load), opened.await())
        assertEquals(CloseResult.Closed, closed.await())
        assertEquals(AgentSessionPayload(agent, chat), link.callsOf(WsRequestType.CloseSession).single().payload)
    }

    @Test
    fun `a chat deleted while its agent starts is deleted after the start`() = runTest(UnconfinedTestDispatcher()) {
        val link = startingHost(startedAgent)
        link.respond(WsRequestType.DeleteSession, DeleteSessionReply(deleted = true))
        val actions = actions(link)
        val started = link.hold(WsRequestType.SpawnAgent)
        val opened = async { actions.openChat(chatRow(), entry) }
        val deleted = async { actions.delete(chat) }
        runCurrent()
        assertTrue(link.callsOf(WsRequestType.DeleteSession).isEmpty(), "the start has the chat")
        started.complete(Unit)

        opened.await()
        assertEquals(DeleteResult.Deleted, deleted.await())
        assertEquals(DeleteSessionPayload(chat), link.callsOf(WsRequestType.DeleteSession).single().payload)
    }

    @Test
    fun `setting the host default asks the host and waits for the projects watch`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.SetDefaultProject, Empty)
        val projects = ProjectsRepository(link, backgroundScope)
        runCurrent()
        val watch = link.watchFlow(WsWatchName.Projects)
        watch.emit(WatchUpdate.Projects(Fixtures.projects(Fixtures.PROJECTS_STATE)))
        runCurrent()
        val projC = ProjectId("fixture-proj-c")

        assertEquals(SetDefaultResult.Set, projects.setDefault(projC))

        val call = link.callsOf(WsRequestType.SetDefaultProject).single()
        assertEquals(SetDefaultProjectPayload(projC), call.payload)
        assertEquals(projId, projects.state.value.defaultProjectId, "unchanged until the watch says so")
        watch.emit(
            WatchUpdate.Projects(
                Fixtures.projects(
                    """{"projects":[{"id":"fixture-proj-a","name":"Proj A","color":"blue","path":"/fixture/work/proj-a","isArchived":false,"isDefault":false},""" +
                        """{"id":"fixture-proj-c","name":"Proj C","color":"green","path":"/c","isArchived":false,"isDefault":true}],""" +
                        """"defaultProjectId":"fixture-proj-c"}""",
                ),
            ),
        )
        runCurrent()
        assertEquals(projC, projects.state.value.defaultProjectId)
        assertTrue(projects.state.value.projects.single { it.id == projC }.isDefault)
    }

    @Test
    fun `a project the host cannot make the default is refused`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.refuse(WsRequestType.SetDefaultProject, "not_found", "project not found")
        val projects = ProjectsRepository(link, backgroundScope)
        runCurrent()

        assertEquals(SetDefaultResult.Failed("not_found", "project not found"), projects.setDefault(ProjectId("gone")))
    }

    @Test
    fun `renaming a project sends update_project with the name only`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.UpdateProject, Empty)
        val projects = ProjectsRepository(link, backgroundScope)
        runCurrent()

        assertEquals(RenameProjectResult.Renamed, projects.rename(projId, "Proj A2"))
        assertEquals(UpdateProjectPayload(projId, name = "Proj A2"), link.callsOf(WsRequestType.UpdateProject).single().payload)

        link.refuse(WsRequestType.UpdateProject, "not_found", "project not found")
        assertEquals(RenameProjectResult.Failed("project not found"), projects.rename(ProjectId("gone"), "x"))
    }

    /** `list_agents` with the fixture agent owning the fixture chat. */
    private fun ownedAgents(): String =
        Fixtures.LIST_AGENTS.replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]")

    /** The fixture's two project chats, read by the repository's first `list_persisted_sessions`. */
    private fun TestScope.chatList(link: FakeHostLink): ChatsRepository {
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS))
        return ChatsRepository(link, backgroundScope)
    }

    private fun titleOf(chats: ChatsRepository, id: SessionId): String? = chats.chats.value.firstOrNull { it.id == id }?.title

    private fun TestScope.actions(
        link: FakeHostLink,
        turnEnds: kotlinx.coroutines.flow.Flow<TurnEnded>? = null,
        hostBusy: (SessionId) -> Boolean = { false },
        chats: ChatsRepository? = null,
    ): ChatActions = ChatActions(
        link = link,
        agents = AgentsRepository(link, backgroundScope),
        picker = PickerRepository(link, backgroundScope),
        scope = backgroundScope,
        idFactory = { idCounter++.toString() },
        turnEnds = turnEnds,
        hostBusy = hostBusy,
        chats = chats,
    )

    private var idCounter = 0
}
