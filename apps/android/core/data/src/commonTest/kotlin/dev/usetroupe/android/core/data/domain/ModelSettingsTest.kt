package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SetModelPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** What a model can be set to belongs to the model: how the phone asks for it, what it keeps, and what a new chat is set to. */
@OptIn(ExperimentalCoroutinesApi::class)
class ModelSettingsTest : PlatformTest() {
    private val project = Project(ProjectId("p-web"), "web", "blue", "/src/web")
    private val entry = ComposerAgentEntry(
        id = "fake",
        configId = "fake",
        name = "Fake",
        config = StoredAgentConfig(id = "fake", configId = "fake", name = "Fake", command = "fake-agent"),
        status = AgentStatus.Ready,
    )

    private val other = entry.copy(id = "other", configId = "other", name = "Other", config = StoredAgentConfig(id = "other", configId = "other", name = "Other", command = "other-agent"))

    private fun select(id: String, category: String?, current: String, vararg values: String): String =
        """{"id":"$id","name":"${id.replaceFirstChar(Char::uppercase)}",${category?.let { "\"category\":\"$it\"," }.orEmpty()}"type":"select","currentValue":"$current","options":[${values.joinToString(",") { """{"value":"$it","name":"$it"}""" }}]}"""

    /** Like OpenCode: the mode is an option, and only some of the models have an effort. */
    private fun optionsOn(model: String): String = listOfNotNull(
        select("model", "model", model, "plain", "deep", "quick"),
        select("mode", "mode", "build", "build", "plan"),
        when (model) {
            "deep" -> select("effort", "thought_level", "medium", "low", "medium", "high", "max")
            "quick" -> select("effort", "thought_level", "low", "low", "medium")
            else -> null
        },
        if (model == "deep") select("speed", null, "standard", "standard", "fast") else null,
    ).joinToString(",", "[", "]")

    /** A computer with this agent; each session it starts is on "plain". */
    private inner class Computer(scope: CoroutineScope) {
        val link = FakeHostLink()
        private var sessions = 0
        private var on = "plain"

        init {
            link.respond(WsRequestType.ListAgents, emptyList<WsAgentSummary>())
            link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
            link.on(WsRequestType.CreateSession) {
                on = "plain"
                WsResult.Ok(Fixtures.create("""{"sessionId":"s${++sessions}","configOptions":${optionsOn(on)}}"""))
            }
            link.on(WsRequestType.SetConfigOption) {
                val set = it as SetConfigOptionPayload
                if (set.configId == "model") on = set.valueId.content
                val now = Fixtures.configOptions(optionsOn(on))
                WsResult.Ok(now.map { option -> if (option.id == set.configId) option.copy(currentValue = set.valueId) else option })
            }
            link.on(WsRequestType.SetModel) {
                on = (it as SetModelPayload).modelId
                WsResult.Ok(Empty)
            }
            link.on(WsRequestType.GetSessionPayloadTail) {
                WsResult.Ok(Fixtures.history(Fixtures.HISTORY_TAIL).copy(configOptions = Fixtures.configOptions(optionsOn(on)), modes = null, models = null, controlsSeq = 9))
            }
            link.respond(WsRequestType.DisposeEphemeralSession, Empty)
            link.respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
            link.respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        }

        val domain = HostDomain(link, scope, "host-1", clock = { 1_700_000_000_000 }, deviceId = { "phone-1" })

        fun known(model: String): List<String>? =
            domain.catalogs.catalogs.value["fake"]?.settingsOf(model)?.options?.map { "${it.id}=${(it.currentValue as JsonPrimitive).content} of ${it.flatOptions.joinToString("/") { value -> value.value }}" }

        /** What went over the socket, in order, without what only reads. */
        val sent: List<String>
            get() = link.calls.mapNotNull {
                when (val payload = it.payload) {
                    is CreateSessionPayload -> if (payload.ephemeral) "open to ask" else "create"
                    is SetConfigOptionPayload -> "${payload.sessionId.value} ${payload.configId}=${payload.valueId.content}"
                    is SetModelPayload -> "${payload.sessionId.value} set_model ${payload.modelId}"
                    is SetModePayload -> "${payload.sessionId.value} set_mode ${payload.modeId}"
                    is SendPromptPayload -> "say ${payload.text}"
                    else -> "end".takeIf { _ -> it.type == "dispose_ephemeral_session" }
                }
            }
    }

    @Test
    fun `a model nobody was on yet is asked and its settings are kept as its own`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)

        val answer = assertIs<AskResult.Offered>(computer.domain.asker.ask(project, entry, "deep"))

        assertEquals(listOf("open to ask", "s1 model=deep", "end"), computer.sent)
        assertEquals("deep", answer.controls.currentModelId)
        assertEquals(listOf("effort=medium of low/medium/high/max", "speed=standard of standard/fast"), computer.known("deep"))
        assertEquals(emptyList(), computer.known("plain"), "the one it starts on has nothing to set, and that is known too")
        assertNull(computer.known("quick"), "nobody was on this one")
    }

    @Test
    fun `one session answers for every model while the sheet is open`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)

        asker.ask(project, entry, "deep")
        asker.ask(project, entry, "quick")
        assertEquals(listOf("open to ask", "s1 model=deep", "s1 model=quick"), computer.sent)
        assertEquals(listOf("effort=low of low/medium"), computer.known("quick"))

        asker.keepOpen(false)
        assertEquals("end", computer.sent.last())
        asker.keepOpen(false)
        assertEquals(1, computer.sent.count { it == "end" })
    }

    @Test
    fun `of quick taps the last model wins and no answer lands on another`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)
        asker.ask(project, entry, null)
        val answered = computer.link.hold(WsRequestType.SetConfigOption)

        val first = async { asker.ask(project, entry, "deep") }
        val second = async { asker.ask(project, entry, "plain") }
        val third = async { asker.ask(project, entry, "quick") }
        answered.complete(Unit)

        assertIs<AskResult.Offered>(first.await())
        assertEquals(AskResult.Overtaken, second.await())
        assertEquals("quick", assertIs<AskResult.Offered>(third.await()).controls.currentModelId)
        assertEquals(listOf("open to ask", "s1 model=deep", "s1 model=quick"), computer.sent)
        assertEquals(listOf("effort=low of low/medium"), computer.known("quick"))
        assertEquals(listOf("effort=medium of low/medium/high/max", "speed=standard of standard/fast"), computer.known("deep"))
    }

    @Test
    fun `a question to another agent ends the one before it and leaves no session of it`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)
        val slow = computer.link.hold(WsRequestType.SpawnAgent)
        val first = async { asker.ask(project, entry, "deep") }
        computer.link.hold(WsRequestType.SpawnAgent).complete(Unit)

        val second = asker.ask(project, other, "quick")

        assertEquals("quick", assertIs<AskResult.Offered>(second).controls.currentModelId)
        assertEquals(AskResult.Overtaken, first.await())
        assertEquals(listOf("open to ask", "s1 model=quick"), computer.sent)

        slow.complete(Unit)
        runCurrent()
        assertEquals(listOf("open to ask", "end"), computer.sent.drop(2), "the slow agent came after all")
    }

    @Test
    fun `a sheet that closes while the agent still starts leaves no session`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)
        val spawned = computer.link.hold(WsRequestType.SpawnAgent)
        val asked = async { asker.ask(project, entry, "deep") }
        asker.keepOpen(false)

        spawned.complete(Unit)

        assertIs<AskResult.Offered>(asked.await())
        assertEquals(listOf("open to ask", "s1 model=deep", "end"), computer.sent)
    }

    @Test
    fun `a session nobody uses goes after a while and the next question opens another`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)
        asker.ask(project, entry, "deep")

        advanceTimeBy(ModelAsker.IDLE_MS / 2)
        asker.ask(project, entry, "quick")
        advanceTimeBy(ModelAsker.IDLE_MS / 2 + 1)
        assertEquals("s1 model=quick", computer.sent.last(), "the time starts over with each question")
        advanceTimeBy(ModelAsker.IDLE_MS)
        assertEquals("end", computer.sent.last())

        asker.ask(project, entry, "deep")
        assertEquals(listOf("open to ask", "s2 model=deep"), computer.sent.takeLast(2))
    }

    @Test
    fun `a session that is gone is opened once more`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        val asker = computer.domain.asker
        asker.keepOpen(true)
        asker.ask(project, entry, null)
        computer.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Unknown session.")

        assertEquals(AskResult.Failed("acp_error", "Unknown session."), asker.ask(project, entry, "deep"))

        assertEquals(listOf("open to ask", "s1 model=deep", "end", "open to ask", "s2 model=deep"), computer.sent)
    }

    @Test
    fun `a new chat gets the model and then its settings and the mode before the message`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)

        val started = computer.domain.actions.newChat(
            project,
            entry,
            draft = "go",
            modelId = "deep",
            settings = listOf("effort" to JsonPrimitive("high"), "speed" to JsonPrimitive("fast")),
            modeId = "plan",
        )
        runCurrent()

        assertIs<NewChatResult.Started>(started)
        assertEquals(listOf("create", "s1 set_model deep", "s1 effort=high", "s1 speed=fast", "s1 mode=plan", "say go"), computer.sent)
    }

    @Test
    fun `a setting the model does not have is left out and the chat starts`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)

        val started = computer.domain.actions.newChat(
            project,
            entry,
            draft = "go",
            modelId = "quick",
            settings = listOf("effort" to JsonPrimitive("max"), "speed" to JsonPrimitive("fast")),
        )
        runCurrent()

        assertIs<NewChatResult.Started>(started)
        assertEquals(RefusedPick(ControlPick.Option("effort", JsonPrimitive("max")), "Fake does not offer the setting shown any more."), started.refused)
        assertEquals(listOf("create", "s1 set_model quick", "say go"), computer.sent)
    }

    @Test
    fun `a level the agent refuses is told with what the chat runs on instead`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        computer.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Not on this plan.")

        val started = computer.domain.actions.newChat(project, entry, draft = "go", modelId = "deep", settings = listOf("effort" to JsonPrimitive("high")))
        runCurrent()

        assertIs<NewChatResult.Started>(started)
        assertEquals(RefusedPick(ControlPick.Option("effort", JsonPrimitive("high")), "Fake did not switch to the setting shown. Not on this plan."), started.refused)
        assertEquals("deep" to JsonPrimitive("medium"), started.runsOn?.run { currentModelId to thoughtLevelOption?.currentValue })
        assertEquals(listOf("create", "s1 set_model deep", "s1 effort=high", "say go"), computer.sent)
    }

    @Test
    fun `what was kept is read back for each model`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        computer.domain.asker.ask(project, entry, "deep")
        runCurrent()
        val written = (computer.link.callsOf(WsRequestType.StoreWrite).last().payload as StoreWritePayload)
        assertEquals("device/phone-1/agents/model-catalog/fake", written.key)

        val later = FakeHostLink().apply { respond(WsRequestType.StoreRead, StoreReadReply(written.value, revision = 1)) }
        val catalogs = AgentCatalogs(later, deviceId = { "phone-1" }).also { it.load("fake") }

        assertEquals(computer.domain.catalogs.catalogs.value, catalogs.catalogs.value)
        assertEquals("build", catalogs.catalogs.value["fake"]?.controls?.currentModeId, "its mode is an option")
        assertEquals(listOf("low", "medium", "high", "max"), catalogs.catalogs.value["fake"]?.effortNames("deep"))
    }

    @Test
    fun `settings that are heard again are stored with their new time once a day`() = runTest(UnconfinedTestDispatcher()) {
        val hour = 3_600_000L
        val start = 1_700_000_000_000
        var now = start
        val link = FakeHostLink().apply {
            respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
            respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" }, clock = { now })
        val levels = Fixtures.configOptions("[" + select("effort", "thought_level", "low", "low", "high") + "]")
        suspend fun heardAfterRestart(): Long? {
            val written = link.callsOf(WsRequestType.StoreWrite).last().payload as StoreWritePayload
            val later = FakeHostLink().apply { respond(WsRequestType.StoreRead, StoreReadReply(written.value, revision = 1)) }
            return AgentCatalogs(later, deviceId = { "phone-1" }).also { it.load("fake") }.catalogs.value["fake"]?.settingsOf("deep")?.at
        }

        for (hours in 0..23) {
            now = start + hours * hour
            catalogs.learn("fake", "deep", levels)
        }
        assertEquals(1, link.callsOf(WsRequestType.StoreWrite).size)
        assertEquals(start, heardAfterRestart())

        now = start + 24 * hour
        repeat(2) { catalogs.learn("fake", "deep", levels) }
        assertEquals(2, link.callsOf(WsRequestType.StoreWrite).size)
        assertEquals(start + 24 * hour, heardAfterRestart())
    }

    @Test
    fun `an agent sets the effort itself only when that is sure`() {
        fun on(model: String, vararg offered: String) =
            SessionControls(configOptions = Fixtures.configOptions("[${select("model", "model", model, *offered)}]"))

        val one = AgentCatalog().startedWith(on("plain", "plain", "deep"), at = 5)
        assertEquals(false, one.setsEffortItself, "nobody asked the other one yet")
        assertEquals(true, one.learned("deep", emptyList(), at = 6).setsEffortItself)
        val deep = Fixtures.configOptions("[${select("effort", "thought_level", "low", "low", "high")}]")
        assertEquals(false, one.learned("deep", deep, at = 6).setsEffortItself)
        assertEquals(true, AgentCatalog().startedWith(on("auto[]", "auto[]", "gpt-5.5[context=272k,reasoning=medium]"), at = 5).setsEffortItself, "it goes with the model")
        assertEquals(false, AgentCatalog().setsEffortItself, "the agent said nothing")
    }

    @Test
    fun `the groups of the models are kept with them`() = runTest(UnconfinedTestDispatcher()) {
        val grouped = Fixtures.configOptions(
            """[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"a","options":[{"group":"g1","name":"Fast","options":[{"value":"a","name":"A"}]},{"group":"g2","name":"Deep","options":[{"value":"b","name":"B"}]}]}]""",
        )
        val link = FakeHostLink().apply {
            respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
            respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        }
        AgentCatalogs(link, deviceId = { "phone-1" }).keep("fake", SessionControls(configOptions = grouped))
        val written = link.callsOf(WsRequestType.StoreWrite).last().payload as StoreWritePayload
        val later = FakeHostLink().apply { respond(WsRequestType.StoreRead, StoreReadReply(written.value, revision = 1)) }
        val catalogs = AgentCatalogs(later, deviceId = { "phone-1" }).also { it.load("fake") }
        assertEquals(mapOf("a" to "Fast", "b" to "Deep"), catalogs.catalogs.value["fake"]?.controls?.modelGroups)
    }

    @Test
    fun `a running chat that changes its model tells what that one can be set to`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.efforts = mapOf("sonnet-5-5" to listOf("low", "medium"))
        host.showed(Running())
        host.runs()
        host.agents.refresh()

        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        host.picker.apply(SessionEvent.ConfigOptionsUpdated(host.agent, host.chat, host.options(Running("sonnet-5-5", "low"))), seq = 90)
        runCurrent()

        assertEquals(Running("sonnet-5-5", "low"), host.shown)
        val known = host.domain.catalogs.catalogs.value.values.single().settingsOf("sonnet-5-5")?.options?.single()
        assertEquals(listOf("low", "medium"), known?.flatOptions?.map { it.value })
        assertEquals(JsonPrimitive("medium"), known?.currentValue, "the model's own value, not what was picked later")
    }

    @Test
    fun `a resting chat shows the settings of the model that is picked`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.efforts = mapOf("sonnet-5-5" to listOf("low", "medium"))
        host.showed(Running())
        val sonnets: List<SessionConfigOption> = host.options(Running("sonnet-5-5", "medium")).filter { it.id == "thought_level" }

        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        assertTrue(host.picker.controlsFor(host.chat).value.settingsUnknown)
        assertEquals("", host.shown.effort, "never the one of the model before")

        host.picker.offer(host.chat, "sonnet-5-5", sonnets)
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)
        host.actions.pick(host.chat, ControlPick.Option("thought_level", JsonPrimitive("low")))
        assertEquals(Running("sonnet-5-5", "low"), host.shown)

        host.type("go on")
        runCurrent()
        assertEquals(listOf("model sonnet-5-5", "thought_level low", "say go on"), host.told)
    }

    /** Opus on high, then Sonnet, which the phone knows to be on medium. The agent keeps high when only its model changes. */
    private fun PicksHost.knowsSonnet() {
        showed(Running())
        picker.offer(chat, "sonnet-5-5", options(Running("sonnet-5-5", "medium")).filter { it.id == "thought_level" })
    }

    @Test
    fun `a message runs on the level that is shown with a model picked at rest`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "thought_level medium", "say go on"), host.told)
        assertEquals(Running("sonnet-5-5", "medium"), host.now)
        assertEquals(host.now, host.shown)
    }

    @Test
    fun `the level shown at rest stands when the agent comes back on the picked model`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        host.recorded(Running("sonnet-5-5", "low"))
        host.startsOn = Running("sonnet-5-5", "low")

        host.type("go on")
        runCurrent()

        assertEquals(listOf("thought_level medium", "say go on"), host.told)
        assertEquals(host.now, host.shown)
    }

    @Test
    fun `a running agent is put on the level that is shown with its new model`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.runs()
        host.agents.refresh()

        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5")))

        assertEquals(listOf("model sonnet-5-5", "thought_level medium"), host.told)
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)
    }

    @Test
    fun `the level of a model the agent refuses is not set on the one it stays on`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.runs()
        host.agents.refresh()
        host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")

        assertIs<ControlResult.Failed>(host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5")))

        assertTrue(host.told.none { it.startsWith("thought_level") })
        assertEquals(Running(), host.now)
        assertEquals(Running(), host.shown)
    }

    @Test
    fun `nothing that was set for a model the agent refuses is set on the one it stays on`() = runTest(UnconfinedTestDispatcher()) {
        val low = ControlPick.Option("thought_level", JsonPrimitive("low"))
        for (remembered in listOf(true, false)) {
            val host = PicksHost(backgroundScope).apply { knowsSonnet() }
            host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")
            host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"), if (remembered) listOf(low) else emptyList())
            if (!remembered) host.actions.pick(host.chat, low)
            assertEquals(Running("sonnet-5-5", "low"), host.shown)

            assertIs<ReopenResult.Failed>(host.type("go on"))

            assertEquals(listOf("model sonnet-5-5"), host.told)
            assertEquals(Running(), host.shown)
        }
    }

    @Test
    fun `a level set before a model that is refused goes to the one the chat stays on`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")
        host.actions.pick(host.chat, ControlPick.Option("thought_level", JsonPrimitive("low")))
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))

        assertIs<ReopenResult.Failed>(host.type("go on"))

        assertEquals(listOf("model sonnet-5-5", "thought_level low"), host.told)
        assertEquals(Running(effort = "low"), host.shown)
    }

    @Test
    fun `a level the new model does not have gives way to the one that is shown`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.efforts = mapOf("opus-5-5" to listOf("low", "medium", "high", "max"))
        host.knowsSonnet()
        host.actions.pick(host.chat, ControlPick.Option("thought_level", JsonPrimitive("max")))
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "thought_level medium", "say go on"), host.told)
        assertEquals(host.now, host.shown)
    }

    @Test
    fun `a remembered level that is gone gives way to the one that is shown in a running chat`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        host.runs()
        host.agents.refresh()

        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"), listOf(ControlPick.Option("thought_level", JsonPrimitive("max"))))

        assertEquals(listOf("model sonnet-5-5", "thought_level medium"), host.told)
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)
    }

    /** What the chats say of settings that held nothing back. */
    private fun TestScope.saidBy(host: PicksHost): List<String> =
        mutableListOf<String>().also { said -> backgroundScope.launch { host.actions.refusedSettings.collect { said += it.refused.message } } }

    @Test
    fun `a message goes out when the agent refuses a level that only came with the model`() = runTest(UnconfinedTestDispatcher()) {
        for (remembered in listOf(emptyList(), listOf(ControlPick.Option("thought_level", JsonPrimitive("low"))))) {
            val host = PicksHost(backgroundScope).apply { knowsSonnet() }
            val said = saidBy(host)
            host.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Not on this plan.")
            host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"), remembered)

            assertIs<ReopenResult.Reopened>(host.type("go on"))
            runCurrent()

            assertEquals("say go on", host.told.last())
            assertEquals(Running("sonnet-5-5", "high"), host.shown, "what it runs on")
            assertEquals(listOf("Fake Longrun did not switch to the setting shown. Not on this plan."), said)
        }
    }

    @Test
    fun `a running chat says that its agent refused the level of the new model and goes on`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        val said = saidBy(host)
        host.runs()
        host.agents.refresh()
        host.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Not on this plan.")

        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5")))
        assertEquals(Running("sonnet-5-5", "high"), host.shown)
        assertEquals(listOf("Fake Longrun did not switch to the setting shown. Not on this plan."), said)

        assertIs<ReopenResult.AlreadyLive>(host.type("go on"))
        runCurrent()
        assertEquals("say go on", host.told.last())
    }

    @Test
    fun `a level without an answer is not one the agent refused`() = runTest(UnconfinedTestDispatcher()) {
        for (failure in listOf(null, RequestFailure.Timeout, RequestFailure.Closed)) {
            for (running in listOf(true, false)) {
                val host = PicksHost(backgroundScope).apply { knowsSonnet() }
                val said = mutableListOf<RefusedSetting>()
                backgroundScope.launch { host.actions.refusedSettings.collect { said += it } }
                if (running) {
                    host.runs()
                    host.agents.refresh()
                }
                if (failure == null) host.link.refuse(WsRequestType.SetConfigOption, "acp_error") else host.link.failWith(WsRequestType.SetConfigOption, failure)

                val picked = host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
                host.type("go on")
                runCurrent()

                val told = "$failure, running: $running"
                assertEquals(if (running && failure != null) ControlResult.SettingUnanswered else ControlResult.Ok, picked, told)
                assertEquals(listOf(failure == null), said.map { it.refused.byAgent }, told)
                assertEquals("say go on", host.told.last(), told)
            }
        }
    }

    @Test
    fun `a level the reader set on the model holds the message back when it is refused`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsSonnet() }
        val said = saidBy(host)
        host.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Not on this plan.")
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        host.actions.pick(host.chat, ControlPick.Option("thought_level", JsonPrimitive("low")))

        val refused = assertIs<ReopenResult.Failed>(host.type("go on"))
        runCurrent()

        assertEquals("Fake Longrun did not switch to the setting you picked. Not on this plan.", refused.message)
        assertTrue(host.link.sentPrompts.isEmpty())
        assertEquals(emptyList(), said)
    }

    @Test
    fun `a late answer for one model leaves the settings of the next one picked`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.efforts = mapOf("sonnet-5-5" to listOf("low", "medium"), "haiku-5-5" to listOf("low", "high"))
        host.showed(Running())
        fun efforts(on: Running) = host.options(on).filter { it.id == "thought_level" }

        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        host.picker.offer(host.chat, "haiku-5-5", efforts(Running("haiku-5-5", "low")))
        host.actions.pick(host.chat, ControlPick.Model("haiku-5-5"))
        assertEquals(Running("haiku-5-5", "low"), host.shown)

        host.picker.offer(host.chat, "sonnet-5-5", efforts(Running("sonnet-5-5", "medium")))
        assertEquals(Running("haiku-5-5", "low"), host.shown)
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        assertEquals(Running("sonnet-5-5", "medium"), host.shown)
    }

    @Test
    fun `a model comes with what it was last set to as far as it still has that`() = runTest(UnconfinedTestDispatcher()) {
        for ((remembered, told) in listOf("low" to listOf("model sonnet-5-5", "thought_level low"), "high" to listOf("model sonnet-5-5"))) {
            val host = PicksHost(backgroundScope)
            host.efforts = mapOf("sonnet-5-5" to listOf("low", "medium"))
            host.showed(Running())
            host.runs()
            host.agents.refresh()

            val result = host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"), listOf(ControlPick.Option("thought_level", JsonPrimitive(remembered))))

            assertEquals(ControlResult.Ok, result)
            assertEquals(told, host.told)
        }
    }

    private fun effort(current: String): List<SessionConfigOption> =
        Fixtures.configOptions("[${select("effort", "thought_level", current, "low", "high")}]")

    private fun FakeHostLink.stored(): List<StoreWritePayload> = callsOf(WsRequestType.StoreWrite).map { it.payload as StoreWritePayload }

    @Test
    fun `a stored catalog that could not be read is not replaced and comes back later`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        computer.domain.asker.ask(project, entry, "deep")
        runCurrent()
        val kept = computer.link.stored().last().value

        val link = FakeHostLink().apply {
            refuse(WsRequestType.StoreRead, "STORE_UNAVAILABLE")
            respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 2))
        }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" })
        catalogs.learn("fake", "quick", effort("low"))
        assertEquals(listOf("low", "high"), catalogs.catalogs.value["fake"]?.effortNames("quick"))
        assertTrue(link.stored().isEmpty(), "nobody knows what it would replace")

        link.respond(WsRequestType.StoreRead, StoreReadReply(kept, revision = 1))
        catalogs.learn("fake", "quick", effort("low"))

        val all = catalogs.catalogs.value.getValue("fake")
        assertEquals(listOf("plain", "deep", "quick"), all.controls.modelChoices.map { it.first })
        assertEquals(listOf("low", "medium", "high", "max"), all.effortNames("deep"))
        val later = FakeHostLink().apply { respond(WsRequestType.StoreRead, StoreReadReply(link.stored().single().value, revision = 2)) }
        assertEquals(all, AgentCatalogs(later, deviceId = { "phone-1" }).also { it.load("fake") }.catalogs.value["fake"])
    }

    @Test
    fun `a write that failed is tried again also when an older one arrived meanwhile`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink().apply {
            respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
            respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" })
        val first = link.hold(WsRequestType.StoreWrite)
        backgroundScope.launch { catalogs.learn("fake", "deep", effort("low")) }
        val second = link.hold(WsRequestType.StoreWrite)
        backgroundScope.launch { catalogs.learn("fake", "quick", effort("low")) }
        first.complete(Unit)
        link.refuse(WsRequestType.StoreWrite, "store_failed")
        second.complete(Unit)
        assertEquals(2, link.stored().size)

        link.respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 2))
        repeat(2) { catalogs.learn("fake", "quick", effort("low")) }

        assertEquals(3, link.stored().size)
    }

    @Test
    fun `of answers that come close together the last one stays stored`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink().apply {
            respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
            respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        }
        val catalogs = AgentCatalogs(link, deviceId = { "phone-1" })
        val first = link.hold(WsRequestType.StoreWrite)
        backgroundScope.launch { catalogs.learn("fake", "deep", effort("low")) }
        backgroundScope.launch { catalogs.learn("other", "deep", effort("low")) }
        assertEquals(2, link.stored().size, "one agent does not wait for another")
        val second = link.hold(WsRequestType.StoreWrite)
        backgroundScope.launch { catalogs.learn("fake", "deep", effort("high")) }
        first.complete(Unit)
        backgroundScope.launch { catalogs.learn("fake", "deep", effort("low")) }
        second.complete(Unit)

        val later = FakeHostLink().apply { respond(WsRequestType.StoreRead, StoreReadReply(link.stored().last().value, revision = 2)) }
        val restarted = AgentCatalogs(later, deviceId = { "phone-1" }).also { it.load("fake") }
        assertEquals(effort("low"), restarted.catalogs.value["fake"]?.settingsOf("deep")?.options)
    }

    @Test
    fun `an agent that takes a model and sends no list leaves its settings open`() = runTest(UnconfinedTestDispatcher()) {
        val computer = Computer(backgroundScope)
        computer.domain.asker.ask(project, entry, "deep")
        computer.link.failWith(WsRequestType.SetConfigOption, RequestFailure.Malformed)

        assertEquals(AskResult.Failed(null, "Fake did not say what this model can be set to."), computer.domain.asker.ask(project, entry, "quick"))

        assertNull(computer.known("quick"), "not what the model before has")
        assertEquals(listOf("effort=medium of low/medium/high/max", "speed=standard of standard/fast"), computer.known("deep"))
    }

    /** A chat at rest on Opus. Its history has the options [told], and the phone has heard since that Opus has three levels, on medium, and that it was fast. */
    private suspend fun PicksHost.knowsMoreThanTheHistory(told: List<SessionConfigOption>?) {
        recorded(Running())
        val history = page(Running(), seq = 50).copy(configOptions = told)
        link.respond(WsRequestType.GetSessionPayloadTail, history)
        picker.seedFromHistory(chat, agent, history)
        val speed = Fixtures.configOptions("[${select("speed", null, "fast", "standard", "fast")}]")
        domain.catalogs.learn(entry.configId, "opus-5-5", options(Running(effort = "medium")).filter { it.id == "thought_level" } + speed)
    }

    @Test
    fun `an old chat whose history has no settings shows what the phone knows and runs on the level`() = runTest(UnconfinedTestDispatcher()) {
        val onlyModels = PicksHost(backgroundScope).let { host -> host.options(Running()).filter { it.id == "model" } }
        for (history in listOf(null, onlyModels)) {
            val host = PicksHost(backgroundScope).apply { knowsMoreThanTheHistory(history) }
            assertEquals(history == null, host.picker.controlsFor(host.chat).value.settingsUnknown)
            assertEquals("", host.shown.effort)

            host.domain.showKnown(host.row)
            assertEquals(Running(effort = "medium"), host.shown)
            assertEquals(listOf("thought_level", "speed"), host.picker.controlsFor(host.chat).value.modelSettings.map { it.id })

            host.type("go on")
            runCurrent()
            assertEquals(listOf("thought_level medium", "say go on"), host.told, "nobody saw on the chip that it is fast")
            assertEquals(host.now, host.shown)
        }
    }

    @Test
    fun `a chat that ran since the phone heard of its model keeps what its history says`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.knowsMoreThanTheHistory(host.options(Running()).filter { it.id == "model" })
        host.domain.showKnown(host.row.copy(updatedAt = Long.MAX_VALUE))
        assertEquals("", host.shown.effort)
    }

    @Test
    fun `another model picked in a chat with no settings in its history does not get those of the one before`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope).apply { knowsMoreThanTheHistory(null) }
        host.domain.showKnown(host.row)
        host.actions.pick(host.chat, ControlPick.Model("sonnet-5-5"))
        assertEquals(Running("sonnet-5-5", ""), host.shown)
        assertTrue(host.picker.controlsFor(host.chat).value.settingsUnknown)
    }
}
