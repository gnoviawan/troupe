package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.MaterializedAgentSwitch
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.NewSessionOutcome
import dev.usetroupe.android.core.model.RecordAgentSwitchPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionPayloadTailRequest
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject

/**
 * Switching a running chat to another agent from this phone. Every assertion is over what the host
 * would see (frames, their order, payloads and command ids), the switch state the composer reads,
 * and the outcomes the screen reacts to.
 */
class AgentSwitchesTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val quick = SessionId("sess-quick")
    private val next = SessionId("sess-next")
    private val second = SwitchTarget("fake-second", "Fake Second")
    private val spawned = AgentId("agent-second")
    private val idle = SwitchGateInputs()

    /** The chat the newest handoff was built from. */
    private var handedOff: TranscriptModel? = null

    private val builder = object : HandoffBuilder {
        override fun build(transcript: TranscriptModel, fromAgentName: String?, draft: OutgoingPrompt): HandoffPrompt {
            handedOff = transcript
            return prefix("# Conversation handoff\n\nfrom $fromAgentName", draft)
        }

        override fun prefix(summaryText: String, draft: OutgoingPrompt): HandoffPrompt =
            HandoffPrompt(summaryText, listOf(ContentBlock.Text("$summaryText\n\n---\n\n${draft.text}")), listOf(ContentBlock.Text(draft.text)))
    }

    private class Host(
        val link: FakeHostLink,
        val switches: AgentSwitches,
        val actions: ChatActions,
        val transcripts: TranscriptRepository,
        val outcomes: MutableList<SwitchOutcome>,
    ) {
        fun frames(): List<String> = link.calls.map { it.type }.filter { it in SWITCH_FRAMES }

        /** What [type] carried each time it went out. */
        inline fun <reified P> sent(type: WsRequestType): List<P> = link.callsOf(type).map { it.payload as P }

        fun commandIds(type: WsRequestType): List<String?> = link.callsOf(type).map { it.commandId }
    }

    private fun TestScope.host(
        live: List<WsAgentSummary> = emptyList(),
        sessions: String = SESSIONS,
        configure: FakeHostLink.() -> Unit = {},
    ): Host {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, live)
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(sessions))
        link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json(STORE), revision = 1))
        link.respond(WsRequestType.ListAcpCatalog, TroupeJson.decodeFromJsonElement(AcpCatalog.serializer(), Fixtures.json(CATALOG)))
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, spawned.value)))
        link.respond(WsRequestType.CreateSession, NewSessionOutcome(sessionId = next))
        link.respond(WsRequestType.RecordAgentSwitch, Empty)
        link.respond(WsRequestType.KillAgent, Empty)
        link.on(WsRequestType.GetSessionPayloadTail) { p ->
            val id = (p as SessionPayloadTailRequest).sessionId
            WsResult.Ok(MaterializedSessionPayload(SessionPayloadMetadata(id, messageCount = 0, lastSeq = 1), messages = emptyList()))
        }
        link.configure()
        var ids = 0
        val idFactory = { "id-${ids++}" }
        val scope = backgroundScope
        val agents = AgentsRepository(link, scope)
        val picker = PickerRepository(link, scope)
        val chats = ChatsRepository(link, scope)
        val transcripts = TranscriptRepository(link, "host", scope, compute = UnconfinedTestDispatcher(testScheduler))
        val actions = ChatActions(link, agents, picker, scope, idFactory = idFactory, chats = chats)
        val switches = AgentSwitches(link, agents, picker, actions, chats, transcripts, scope, builder, idFactory)
        val outcomes = mutableListOf<SwitchOutcome>()
        backgroundScope.launch { switches.outcomes.collect { outcomes += it } }
        runCurrent()
        return Host(link, switches, actions, transcripts, outcomes)
    }

    @Test
    fun `arm then send spawns creates records and hands off in order`() = runTest(UnconfinedTestDispatcher()) {
        lateinit var h: Host
        val seen = mutableMapOf<String, SwitchState>()
        h = host {
            on(WsRequestType.SpawnAgent) {
                seen["spawn"] = h.switches.state(chat).value
                WsResult.Ok(Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, spawned.value)))
            }
            on(WsRequestType.CreateSession) {
                seen["create"] = h.switches.state(chat).value
                WsResult.Ok(NewSessionOutcome(sessionId = next))
            }
            on(WsRequestType.RecordAgentSwitch) {
                seen["record"] = h.switches.state(chat).value
                WsResult.Ok(Empty)
            }
        }

        assertNull(h.switches.arm(chat, second, idle))
        assertEquals(SwitchState.Armed(second), h.switches.state(chat).value)
        assertTrue(h.frames().isEmpty(), "arming sends nothing")

        h.switches.send(chat, OutgoingPrompt("go on"), idle, turnId = TurnId("tap-1"))
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(SwitchStep.Spawning, (seen["spawn"] as SwitchState.Running).step)
        assertEquals(SwitchStep.Session, (seen["create"] as SwitchState.Running).step)
        assertEquals(SwitchStep.Recorded, (seen["record"] as SwitchState.Running).step)

        val spawn = h.sent<SpawnAgentPayload>(WsRequestType.SpawnAgent).single()
        assertEquals("fake-second", spawn.config.configId)
        assertEquals("fixture-proj-a", spawn.projectId?.value)
        assertNull(spawn.sessionId)

        val create = h.sent<CreateSessionPayload>(WsRequestType.CreateSession).single()
        assertEquals(spawned, create.agentId)
        assertEquals("/fixture/work/proj-a", create.cwd)
        assertEquals("fixture-proj-a", create.projectId?.value)
        assertNull(create.kind)

        val summary = "# Conversation handoff\n\nfrom Fake Longrun"
        val record = h.sent<RecordAgentSwitchPayload>(WsRequestType.RecordAgentSwitch).single()
        assertEquals(RecordAgentSwitchPayload(chat, "fake-longrun", "fake-second", next, summary), record)
        assertEquals(
            setOf("sessionId", "fromConfigId", "toConfigId", "newSessionId", "summaryText"),
            WsMethods.RecordAgentSwitch.request("r", record).payload.jsonObject.keys,
            "the host denies unknown fields",
        )

        val handoff = h.link.sentPrompts.single()
        assertEquals(next, handoff.sessionId)
        assertEquals(spawned, handoff.agentId)
        assertEquals(TurnId("tap-1"), handoff.turnId)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("$summary\n\n---\n\ngo on")), handoff.content)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("go on")), handoff.displayContent)

        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.Switched(chat, next, markerSaved = true, handoffError = null)), h.outcomes)
        assertEquals(SwitchState.Idle, h.switches.state(chat).value)
    }

    @Test
    fun `a switch that runs after the user left the chat still hands off what was said`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        val seen = h.transcripts.open(chat).value
        assertEquals(1, seen.lastSeq)
        h.switches.arm(chat, second, idle)
        h.transcripts.close(chat)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(1, handedOff?.lastSeq)
    }

    @Test
    fun `a live agent for the target is reused instead of spawned`() = runTest(UnconfinedTestDispatcher()) {
        val h = host(live = Fixtures.agents(Fixtures.LIST_AGENTS.replace("fake-longrun", "fake-second")))
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(AgentId(Fixtures.AGENT), h.sent<CreateSessionPayload>(WsRequestType.CreateSession).single().agentId)
    }

    @Test
    fun `a quick chat sends kind quick and its own folder`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        h.switches.arm(quick, second, idle)
        h.switches.send(quick, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertNull(h.sent<SpawnAgentPayload>(WsRequestType.SpawnAgent).single().projectId)
        val create = h.sent<CreateSessionPayload>(WsRequestType.CreateSession).single()
        assertEquals("quick", create.kind)
        assertEquals(QUICK_FOLDER, create.cwd)
        assertNull(create.projectId)
    }

    @Test
    fun `a create refusal rolls back and kills the agent spawned for the switch`() = runTest(UnconfinedTestDispatcher()) {
        val h = host { refuse(WsRequestType.CreateSession, "acp_error", "no such folder") }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "kill_agent"), h.frames())
        assertEquals(KillAgentPayload(spawned), h.sent<KillAgentPayload>(WsRequestType.KillAgent).single())
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.RolledBack(chat, SwitchStep.Session, "no such folder")), h.outcomes)
        assertEquals(SwitchState.Idle, h.switches.state(chat).value)
    }

    @Test
    fun `a create refusal on a reused agent kills nothing`() = runTest(UnconfinedTestDispatcher()) {
        val h = host(live = Fixtures.agents(Fixtures.LIST_AGENTS.replace("fake-longrun", "fake-second"))) {
            refuse(WsRequestType.CreateSession, "acp_error", "no such folder")
        }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("create_session"), h.frames())
        assertTrue(h.outcomes.single() is SwitchOutcome.RolledBack)
    }

    @Test
    fun `a spawn refusal rolls back with nothing to kill`() = runTest(UnconfinedTestDispatcher()) {
        val h = host { refuse(WsRequestType.SpawnAgent, "spawn_failed", "npx not found") }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("spawn_agent"), h.frames())
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.RolledBack(chat, SwitchStep.Spawning, "npx not found")), h.outcomes)
    }

    @Test
    fun `a marker that is not saved still hands off and says so`() = runTest(UnconfinedTestDispatcher()) {
        val h = host { refuse(WsRequestType.RecordAgentSwitch, "internal", "disk full") }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.Switched(chat, next, markerSaved = false, handoffError = null)), h.outcomes)
    }

    @Test
    fun `a spawn with no answer waits as failed and the retry reuses its command id`() = runTest(UnconfinedTestDispatcher()) {
        var spawns = 0
        val h = host {
            on(WsRequestType.SpawnAgent) {
                if (spawns++ == 0) {
                    WsResult.Failed(RequestFailure.Expired)
                } else {
                    WsResult.Ok(Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, spawned.value)))
                }
            }
        }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("first try"), idle)
        runCurrent()

        val failed = h.switches.state(chat).value as SwitchState.Failed
        assertEquals(SwitchStep.Spawning, failed.step)
        assertEquals(second, failed.target)
        assertEquals(listOf("spawn_agent"), h.frames())
        assertTrue(h.outcomes.single() is SwitchOutcome.Interrupted)

        h.switches.send(chat, OutgoingPrompt("second try"), idle, turnId = TurnId("tap-2"))
        runCurrent()

        assertEquals(TurnId("tap-2"), h.link.sentPrompts.single().turnId)
        assertEquals(listOf("spawn_agent", "spawn_agent", "create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(1, h.commandIds(WsRequestType.SpawnAgent).toSet().size, "the resend replays the first spawn")
        assertEquals(SwitchOutcome.Switched(chat, next, markerSaved = true, handoffError = null), h.outcomes.last())
    }

    @Test
    fun `a create with no answer retries with the same ids and converges to one session and one marker`() = runTest(UnconfinedTestDispatcher()) {
        val sessionsByCommand = mutableMapOf<String, SessionId>()
        var creates = 0
        lateinit var link: FakeHostLink
        val h = host {
            link = this
            on(WsRequestType.CreateSession) {
                val command = link.calls.last().commandId.orEmpty()
                val session = sessionsByCommand.getOrPut(command) { SessionId("sess-${sessionsByCommand.size + 1}") }
                if (creates++ == 0) WsResult.Failed(RequestFailure.Expired) else WsResult.Ok(NewSessionOutcome(sessionId = session))
            }
        }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("first try"), idle)
        runCurrent()
        assertEquals(SwitchStep.Session, (h.switches.state(chat).value as SwitchState.Failed).step)

        h.switches.send(chat, OutgoingPrompt("second try"), idle)
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(1, h.commandIds(WsRequestType.CreateSession).toSet().size)
        assertEquals(setOf(spawned), h.sent<CreateSessionPayload>(WsRequestType.CreateSession).map { it.agentId }.toSet(), "the same agent, so the ledger key matches")
        assertEquals(listOf(SessionId("sess-1")), h.sent<RecordAgentSwitchPayload>(WsRequestType.RecordAgentSwitch).map { it.newSessionId })
        assertEquals(SessionId("sess-1"), h.link.sentPrompts.single().sessionId)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("second try")), h.link.sentPrompts.single().displayContent)
    }

    @Test
    fun `cancelling a failed switch kills the agent it spawned`() = runTest(UnconfinedTestDispatcher()) {
        val h = host { failWith(WsRequestType.CreateSession, RequestFailure.Expired) }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        h.switches.cancel(chat)
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "kill_agent"), h.frames())
        assertEquals(SwitchOutcome.Cancelled(chat), h.outcomes.last())
        assertEquals(SwitchState.Idle, h.switches.state(chat).value)
    }

    @Test
    fun `cancelling an armed switch sends nothing`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        h.switches.arm(chat, second, idle)
        h.switches.cancel(chat)

        assertEquals(SwitchState.Idle, h.switches.state(chat).value)
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.Cancelled(chat)), h.outcomes)
        assertTrue(h.frames().isEmpty())
    }

    @Test
    fun `each shut gate refuses the pick and sends nothing`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        val cases = listOf(
            SwitchGateInputs(restoring = true) to SwitchBlock.Restoring,
            SwitchGateInputs(queued = true) to SwitchBlock.Queued,
            SwitchGateInputs(permission = true) to SwitchBlock.Permission,
            SwitchGateInputs(question = true) to SwitchBlock.Question,
            SwitchGateInputs(backgroundSubagents = true) to SwitchBlock.BackgroundSubagents,
            SwitchGateInputs(backgroundCommands = true) to SwitchBlock.BackgroundCommands,
        )
        for ((inputs, block) in cases) {
            assertEquals(block, h.switches.arm(chat, second, inputs))
            assertEquals(SwitchState.Idle, h.switches.state(chat).value)
        }
        assertEquals(SwitchBlock.SameAgent, h.switches.arm(chat, SwitchTarget("fake-longrun", "Fake Longrun"), idle))
        assertEquals(SwitchBlock.UnknownAgent("gone"), h.switches.arm(chat, SwitchTarget("gone", "Gone"), idle))
        assertTrue(h.frames().isEmpty())
    }

    @Test
    fun `a gate that shuts between arm and send refuses with no frame`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), SwitchGateInputs(permission = true))
        runCurrent()

        assertTrue(h.frames().isEmpty())
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.Refused(chat, SwitchBlock.Permission)), h.outcomes)
        assertEquals(SwitchState.Idle, h.switches.state(chat).value)
    }

    @Test
    fun `a running turn arms but holds the send until it ends`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        val busy = SwitchGateInputs(turnRunning = true)
        assertNull(h.switches.arm(chat, second, busy))

        h.switches.send(chat, OutgoingPrompt("go on"), busy)
        runCurrent()
        assertEquals(listOf<SwitchOutcome>(SwitchOutcome.Refused(chat, SwitchBlock.TurnRunning)), h.outcomes)
        assertEquals(SwitchState.Armed(second), h.switches.state(chat).value)
        assertTrue(h.frames().isEmpty())

        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()
        assertEquals(listOf("spawn_agent", "create_session", "record_agent_switch", "send_prompt"), h.frames())
    }

    @Test
    fun `a chat on its way to another account or restarting keeps the pick and holds the send`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        for ((inputs, block) in listOf(SwitchGateInputs(moving = true, queued = true) to SwitchBlock.Moving, SwitchGateInputs(restarting = true) to SwitchBlock.Restarting)) {
            assertNull(h.switches.arm(chat, second, inputs))
            h.switches.send(chat, OutgoingPrompt("go on"), inputs)
            runCurrent()
            assertEquals(SwitchOutcome.Refused(chat, block), h.outcomes.last())
            assertEquals(SwitchState.Armed(second), h.switches.state(chat).value)
        }
        assertTrue(h.frames().isEmpty())
    }

    @Test
    fun `a second send while the switch runs is ignored`() = runTest(UnconfinedTestDispatcher()) {
        lateinit var h: Host
        h = host {
            on(WsRequestType.SpawnAgent) {
                h.switches.send(chat, OutgoingPrompt("again"), idle)
                WsResult.Ok(Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, spawned.value)))
            }
        }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()

        assertEquals(listOf("spawn_agent", "create_session", "record_agent_switch", "send_prompt"), h.frames())
        assertEquals(1, h.outcomes.size)
    }

    @Test
    fun `a handoff that never landed goes with the next message exactly once`() = runTest(UnconfinedTestDispatcher()) {
        var refuseHandoff = true
        val h = host {
            promptReply = {
                if (refuseHandoff) {
                    refuseHandoff = false
                    WsResult.Err(WsError(WsErrorCode("internal"), "agent crashed"))
                } else {
                    WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn))
                }
            }
        }
        h.switches.arm(chat, second, idle)
        h.switches.send(chat, OutgoingPrompt("go on"), idle)
        runCurrent()
        assertTrue(h.outcomes.single() is SwitchOutcome.Switched)
        h.transcripts.open(next)
        runCurrent()

        h.switches.submit(next, spawned, "still there?", null)
        runCurrent()
        h.switches.submit(next, spawned, "and now?", null)
        runCurrent()

        val summary = "# Conversation handoff\n\nfrom Fake Longrun"
        val retried = h.link.sentPrompts[1]
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("$summary\n\n---\n\nstill there?")), retried.content)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("still there?")), retried.displayContent)
        assertEquals("and now?", h.link.sentPrompts[2].text, "once delivered, the next send is plain")
    }

    @Test
    fun `a chat switched elsewhere owes the summary from the old chat's marker`() = runTest(UnconfinedTestDispatcher()) {
        val marker = MaterializedAgentSwitch("switch:seq-9", "fake-longrun", "fake-second", next, "# Conversation handoff\n\nfrom the marker", timestamp = 9, seq = 9)
        val h = host(sessions = SESSIONS_WITH_CONTINUER) {
            on(WsRequestType.GetSessionPayloadTail) { p ->
                val id = (p as SessionPayloadTailRequest).sessionId
                val page = if (id == next) {
                    MaterializedSessionPayload(SessionPayloadMetadata(id, messageCount = 0, lastSeq = 1, continuedFrom = chat), messages = emptyList())
                } else {
                    MaterializedSessionPayload(SessionPayloadMetadata(id, messageCount = 0, lastSeq = 10), messages = emptyList(), switches = listOf(marker))
                }
                WsResult.Ok(page)
            }
        }
        h.transcripts.open(next)
        runCurrent()

        h.switches.submit(next, spawned, "picking up", null)
        runCurrent()
        h.switches.submit(next, spawned, "more", null)
        runCurrent()

        assertEquals(listOf<ContentBlock>(ContentBlock.Text("# Conversation handoff\n\nfrom the marker\n\n---\n\npicking up")), h.link.sentPrompts[0].content)
        assertEquals("more", h.link.sentPrompts[1].text)
    }

    @Test
    fun `a chat that never switched sends its message as typed`() = runTest(UnconfinedTestDispatcher()) {
        val h = host()
        h.transcripts.open(chat)
        runCurrent()

        h.switches.submit(chat, spawned, "hello", null)
        runCurrent()

        assertEquals("hello", h.link.sentPrompts.single().text)
    }

    private companion object {
        val SWITCH_FRAMES: Set<String> = setOf(
            WsRequestType.SpawnAgent,
            WsRequestType.CreateSession,
            WsRequestType.RecordAgentSwitch,
            WsRequestType.SendPrompt,
            WsRequestType.KillAgent,
        ).map { it.value }.toSet()

        const val QUICK_FOLDER = "/fixture/quick/q1"

        const val STORE =
            """{"_version":1,"data":[{"id":"fake-longrun","configId":"fake-longrun","name":"Fake Longrun","command":"bun","args":["fake.ts"]},""" +
                """{"id":"fake-second","configId":"fake-second","name":"Fake Second","command":"bun","args":["fake.ts"]}]}"""

        const val CATALOG = """{"host":{"os":"linux","arch":"x86_64","runtimes":{}},"agents":[]}"""

        const val QUICK_ROW =
            """{"storageKey":"k3","sessionId":"sess-quick","stableAgentNamespace":"config:fake-longrun","kind":"quick","cwd":"$QUICK_FOLDER","title":"quick","titleSource":"derived_first_message","createdAt":1795449250000,"lastActivityAt":1795449251000,"status":"active","messageCount":2,"toolCount":0,"lastSeq":4,"discovered":false,"resumeEligible":true}"""

        const val NEXT_ROW =
            """{"storageKey":"k4","sessionId":"sess-next","stableAgentNamespace":"config:fake-second","projectId":"fixture-proj-a","cwd":"/fixture/work/proj-a","title":"","createdAt":1795449270000,"lastActivityAt":1795449271000,"status":"active","messageCount":0,"toolCount":0,"lastSeq":1,"discovered":false,"resumeEligible":true,"continuedFrom":"sess-b9ac9edb"}"""

        val SESSIONS: String = Fixtures.LIST_SESSIONS.dropLast(1) + "," + QUICK_ROW + "]"

        val SESSIONS_WITH_CONTINUER: String = Fixtures.LIST_SESSIONS.dropLast(1) + "," + NEXT_ROW + "]"
    }
}
