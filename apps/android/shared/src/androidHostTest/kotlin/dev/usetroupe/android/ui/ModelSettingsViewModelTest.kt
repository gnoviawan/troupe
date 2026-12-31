package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ControlPick
import dev.usetroupe.android.core.data.domain.ControlResult
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.RefusedPick
import dev.usetroupe.android.core.data.domain.RefusedSetting
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.InMemoryModelUsesStore
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionModel
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.AgentSettings
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.ModelSettings
import dev.usetroupe.android.feature.chat.composer.pillDescription
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The effort and the other settings are those of the model that is picked, before a chat starts and in one. */
@OptIn(ExperimentalCoroutinesApi::class)
class ModelSettingsViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val agent = Fixtures.claude.configId
    private val models = listOf("swe" to "SWE-2 High", "opus" to "Opus 5.6", "auto" to "Auto")
    private var now = Fixtures.NOW

    private fun select(id: String, name: String, category: String?, current: String, vararg values: String) = SessionConfigOption(
        id = id,
        name = name,
        category = category?.let(::ConfigOptionCategory),
        type = SessionConfigOption.TYPE_SELECT,
        currentValue = JsonPrimitive(current),
        options = values.map { ConfigSelectEntry.Option(it.lowercase(), it) },
    )

    private val byModel = mapOf(
        "swe" to listOf(select("effort", "Thought level", "thought_level", "medium", "Medium", "High", "Max")),
        "opus" to listOf(
            select("effort", "Thought level", "thought_level", "low", "Low", "Medium"),
            select("speed", "Speed", null, "standard", "Standard", "Fast"),
            select("ultra", "Ultracode", null, "off", "On", "Off"),
        ),
        "auto" to emptyList(),
    )

    /** A session on [model]; without [settings] it is a chat the computer kept only the models of. */
    private fun on(model: String, settings: Boolean = true) = SessionControls(
        models = SessionModelState(model, models.map { (id, name) -> SessionModel(id, name) }),
        configOptions = if (!settings) {
            emptyList()
        } else {
            listOf(
                SessionConfigOption(
                    id = "model",
                    name = "Model",
                    category = ConfigOptionCategory.Model,
                    type = SessionConfigOption.TYPE_SELECT,
                    currentValue = JsonPrimitive(model),
                    options = models.map { (id, name) -> ConfigSelectEntry.Option(id, name) },
                ),
            ) + byModel.getValue(model)
        },
    )

    private val ws = FakeWorkspace().apply { byModel.keys.forEach { askResults[it] = AskResult.Offered(on(it)) } }
    private val uses = InMemoryModelUsesStore()
    private val lastPicks = InMemoryLaunchPicksStore()

    private fun TestScope.launcher(sessions: FakeSessions = FakeSessions(ws), projectId: String? = "p-web"): LauncherViewModel {
        val vm = LauncherViewModel(sessions, clock = { now }, lastPicks = lastPicks, modelUses = uses, compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open(projectId)
        runCurrent()
        return vm
    }

    private fun TestScope.on(vm: LauncherViewModel, vararg events: ModelPickerEvent): ModelPickerState {
        events.forEach {
            vm.onEvent(LauncherEvent.Picker(it))
            runCurrent()
        }
        return vm.state.value.picker
    }

    private fun TestScope.send(vm: LauncherViewModel) {
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Go")))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
    }

    private fun effort(vararg values: Pair<String, String>) = values.map { (id, value) -> id to JsonPrimitive(value) }

    @Test
    fun anAgentWhoseLastChatSaysNoEffortIsAskedForIt() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        val vm = launcher()
        assertEquals("SWE-2 High. Claude Code", pillDescription(vm.state.value.picker))
        assertTrue("nothing starts before somebody looks", ws.asked.isEmpty())

        assertEquals(ModelSettings.Asking, on(vm, ModelPickerEvent.Open).settings)
        assertEquals(listOf(agent to "swe"), ws.asked)
        answer.complete(Unit)
        runCurrent()

        val picker = vm.state.value.picker
        assertEquals(listOf("Effort"), picker.options.map { it.label })
        assertEquals("the name is drawn without the effort, and said with it", "SWE-2", picker.label)
        assertEquals("SWE-2 High. Medium. Claude Code", pillDescription(picker))
    }

    @Test
    fun theSettingsFollowTheModelAndSendTakesThoseOfThePickedOne() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val vm = launcher()
        assertEquals("Max", on(vm, ModelPickerEvent.Open, ModelPickerEvent.SetOption("effort", "max")).effortLabel)

        val opus = on(vm, ModelPickerEvent.SelectModel("opus"))
        assertEquals("Max is not one of its efforts, so it stays on its own", "Low", opus.effortLabel)
        assertEquals(listOf("Effort", "Speed", "Ultracode"), opus.options.map { it.label })
        on(vm, ModelPickerEvent.SetOption("effort", "medium"), ModelPickerEvent.SetOption("speed", "fast"))
        assertEquals("each model keeps its own", "Max", on(vm, ModelPickerEvent.SelectModel("swe")).effortLabel)
        assertEquals("Medium", on(vm, ModelPickerEvent.SelectModel("opus")).effortLabel)

        on(vm, ModelPickerEvent.ToggleOption("ultra", true))
        assertEquals(true, (vm.state.value.picker.options.last() as AgentOption.Toggle).checked)
        send(vm)
        assertEquals("opus" to effort("effort" to "medium", "speed" to "fast", "ultra" to "on"), ws.newChatPicks.single())
    }

    @Test
    fun aModelWithNothingToSetSaysSo() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val vm = launcher()
        val picker = on(vm, ModelPickerEvent.SelectModel("auto"))
        assertEquals(ModelSettings.None, picker.settings)
        assertEquals("Auto. Claude Code", pillDescription(picker))
        send(vm)
        assertEquals("auto" to emptyList<Pair<String, JsonPrimitive>>(), ws.newChatPicks.single())
    }

    @Test
    fun theLastOfTwoQuickTapsIsWhatShows() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val vm = launcher()
        val answers = ArrayDeque(listOf(CompletableDeferred<Unit>(), CompletableDeferred()))
        val (first, second) = answers.toList()
        ws.agentStart = { answers.removeFirst().await() }
        on(vm, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SelectModel("auto"))
        second.complete(Unit)
        runCurrent()
        assertEquals(ModelSettings.None, vm.state.value.picker.settings)
        first.complete(Unit)
        runCurrent()
        assertEquals("a late answer is for its own model", ModelSettings.None, vm.state.value.picker.settings)
        assertEquals("Low", on(vm, ModelPickerEvent.SelectModel("opus")).effortLabel)
    }

    @Test
    fun aModelPickedAgainWhileTheAgentStillAnswersGetsItsLevels() = runTest(main.dispatcher) {
        ws.asksOneAtATime = true
        ws.historyControls["c1"] = on("swe", settings = false)
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        val vm = launcher()
        val tapped = on(vm, ModelPickerEvent.Open, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SelectModel("auto"), ModelPickerEvent.SelectModel("opus"))
        assertEquals(ModelSettings.Asking, tapped.settings)
        answer.complete(Unit)
        runCurrent()
        assertEquals("Opus 5.6. Low. Claude Code", pillDescription(vm.state.value.picker))
    }

    @Test
    fun anAgentPickedAgainWhileAnotherOneAnswersGetsItsLevels() = runTest(main.dispatcher) {
        val third = Fixtures.gemini.copy(id = "third", configId = "acp-registry:third", name = "Third")
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini, third)
        ws.asksOneAtATime = true
        ws.askResult = AskResult.Offered(on("opus"))
        ws.historyControls["c1"] = on("swe", settings = false)
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        val vm = launcher()
        val gemini = ModelPickerEvent.PickAgent(Fixtures.gemini.configId)
        on(vm, ModelPickerEvent.Open)
        for (tap in listOf(gemini, ModelPickerEvent.PickAgent(third.configId), gemini)) {
            on(vm, tap)
            advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS + 1)
        }
        assertEquals(listOf(agent, Fixtures.gemini.configId, third.configId, Fixtures.gemini.configId), ws.asked.map { it.first })
        answer.complete(Unit)
        runCurrent()
        assertEquals("Opus 5.6. Low. Gemini CLI", pillDescription(vm.state.value.picker))
    }

    @Test
    fun anAgentThatIsOnlyPassedByIsNotAskedAndOneThatStaysIs() = runTest(main.dispatcher) {
        val third = Fixtures.gemini.copy(id = "third", configId = "acp-registry:third", name = "Third")
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini, third)
        ws.askResult = AskResult.Offered(on("opus"))
        val vm = launcher()
        val tapped = on(vm, ModelPickerEvent.PickAgent(Fixtures.gemini.configId), ModelPickerEvent.PickAgent(third.configId))
        assertTrue("it says at once that it loads", tapped.models is ModelListState.Loading)
        assertTrue(ws.asked.isEmpty())
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS + 1)
        assertEquals(listOf(third.configId to null), ws.asked)
        assertEquals("Opus 5.6. Low. Third", pillDescription(vm.state.value.picker))
    }

    @Test
    fun anAgentPickedAgainHasToStayForItsOwnMoment() = runTest(main.dispatcher) {
        val third = Fixtures.gemini.copy(id = "third", configId = "acp-registry:third", name = "Third")
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini, third)
        val vm = launcher()
        for (tap in listOf(Fixtures.gemini, third, Fixtures.gemini)) {
            on(vm, ModelPickerEvent.PickAgent(tap.configId))
            advanceTimeBy(100)
        }
        advanceTimeBy(50)
        assertTrue("350 ms after the first tap, 150 after the last one", ws.asked.isEmpty())
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS)
        assertEquals(listOf(Fixtures.gemini.configId to null), ws.asked)
    }

    @Test
    fun anAgentPickedAgainAfterOneThatIsKnownIsAskedOnce() = runTest(main.dispatcher) {
        val third = Fixtures.gemini.copy(id = "third", configId = "acp-registry:third", name = "Third")
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini, third)
        ws.agentCatalogs.value = mapOf(third.configId to AgentCatalog().startedWith(on("swe"), now))
        ws.askResult = AskResult.Offered(on("opus"))
        val vm = launcher()
        for (tap in listOf(Fixtures.gemini, third, Fixtures.gemini)) {
            on(vm, ModelPickerEvent.PickAgent(tap.configId))
            advanceTimeBy(100)
        }
        advanceTimeBy(50)
        assertTrue(ws.asked.isEmpty())
        assertTrue("it still says that it loads", vm.state.value.picker.models is ModelListState.Loading)
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS)
        assertEquals(listOf(Fixtures.gemini.configId to null), ws.asked)
        assertEquals("Opus 5.6. Low. Gemini CLI", pillDescription(vm.state.value.picker))
    }

    @Test
    fun aSheetThatClosesRightAfterATapStartsNoAgent() = runTest(main.dispatcher) {
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini)
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now))
        ws.askResult = AskResult.Offered(on("opus"))
        val vm = launcher()
        on(vm, ModelPickerEvent.Open, ModelPickerEvent.PickAgent(Fixtures.gemini.configId), ModelPickerEvent.Close)
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS + 1)
        assertTrue(ws.asked.isEmpty())

        on(vm, ModelPickerEvent.Open)
        assertEquals(listOf(Fixtures.gemini.configId to null), ws.asked)
        assertEquals("Opus 5.6. Low. Gemini CLI", pillDescription(vm.state.value.picker))
    }

    @Test
    fun twoChatsThatStartTogetherBothKeepWhatTheyRanWith() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now).learned("opus", byModel.getValue("opus"), now))
        val vm = launcher()
        val started = CompletableDeferred<Unit>()
        ws.agentStart = { started.await() }
        on(vm, ModelPickerEvent.SetOption("effort", "max"))
        send(vm)
        on(vm, ModelPickerEvent.SelectModel("opus"))
        send(vm)
        started.complete(Unit)
        runCurrent()

        assertEquals(setOf("swe", "opus"), lastPicks.last(ws.hostId, "p-web")?.settings?.keys)
        assertEquals("each is still taken over by its page", 2, vm.starts.value.values.count { it.startedAs != null })
    }

    @Test
    fun aChatThatStartsOnAnotherComputerLeavesThePicksOfThisOne() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val sessions = FakeSessions(ws)
        val vm = launcher(sessions)
        val started = CompletableDeferred<Unit>()
        ws.agentStart = { started.await() }
        on(vm, ModelPickerEvent.SetOption("effort", "max"))
        send(vm)

        val other = FakeWorkspace(hostId = "host-b").apply { historyControls["c1"] = on("swe") }
        lastPicks.save(other.hostId, "p-web", LaunchPicks(agent, modelId = "swe", settings = mapOf("swe" to mapOf("effort" to JsonPrimitive("high")))))
        sessions.workspace.value = other
        runCurrent()
        assertEquals("High", vm.state.value.picker.effortLabel)
        started.complete(Unit)
        runCurrent()

        assertEquals("High", vm.state.value.picker.effortLabel)
        assertEquals(JsonPrimitive("max"), lastPicks.last(ws.hostId, "p-web")?.settings?.get("swe")?.get("effort"))
    }

    @Test
    fun theLevelAnOlderAppSavedGoesWithItsModelUntilAChatRan() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("opus")
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("opus"), now).learned("swe", byModel.getValue("swe"), now))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "high"))
        val vm = launcher()
        assertEquals("SWE-2 High. High. Claude Code", pillDescription(vm.state.value.picker))
        send(vm)
        assertEquals("swe" to effort("effort" to "high"), ws.newChatPicks.single())
        assertEquals(LaunchPicks(agent, modelId = "swe", settings = mapOf("swe" to mapOf("effort" to JsonPrimitive("high")))), lastPicks.last(ws.hostId, "p-web"))
    }

    @Test
    fun theLevelAnOlderAppSavedForAProjectIsNotReplacedByOneFromElsewhere() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("opus")
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("opus"), now).learned("swe", byModel.getValue("swe"), now))
        uses.used(ModelUse(ws.hostId, agent, "swe", "SWE-2 High", "Max", "effort", mapOf("effort" to JsonPrimitive("max"))))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "high"))
        lastPicks.save(ws.hostId, "p-api", LaunchPicks(agent, modelId = "swe", effort = "gone"))
        assertEquals("a level the model does not have any more", "Max", launcher(projectId = "p-api").state.value.picker.effortLabel)
        val vm = launcher()
        assertEquals("High", vm.state.value.picker.effortLabel)
        send(vm)
        assertEquals("swe" to effort("effort" to "high"), ws.newChatPicks.single())
    }

    @Test
    fun theLevelAnOlderAppSavedIsSentWhenAnEarlierChatNamedItsOption() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        uses.used(ModelUse(ws.hostId, agent, "swe", "SWE-2 High", "Medium", "effort", mapOf("effort" to JsonPrimitive("medium"))))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "high"))
        send(launcher())
        assertEquals("swe" to effort("effort" to "high"), ws.newChatPicks.single())
    }

    @Test
    fun aLevelAnOlderAppSavedThatCouldNotBeSentIsThereForTheNextChat() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        ws.newChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null, runsOn = on("swe"))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "high"))
        send(launcher())
        assertEquals("nobody knew its option", "swe" to effort(), ws.newChatPicks.single())

        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now))
        assertEquals("High", launcher().state.value.picker.effortLabel)
    }

    @Test
    fun theLevelOfAnOlderAppWaitsUntilItsOwnOptionWentOut() = runTest(main.dispatcher) {
        ws.newChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null, runsOn = on("swe"))
        suspend fun highAfterAChat(sent: List<Pair<String, JsonPrimitive>>) {
            ws.agentCatalogs.value = emptyMap()
            lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "high"))
            send(launcher())
            assertEquals("swe" to sent, ws.newChatPicks.last())
            ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now))
            assertEquals("High", launcher().state.value.picker.effortLabel)
        }

        // No model of the agent is known.
        highAfterAChat(sent = effort())

        // The last chat on the model says nothing of its effort, and has another setting of the same value.
        uses.forget { true }
        uses.used(ModelUse(ws.hostId, agent, "swe", "SWE-2 High", settings = mapOf("quality" to JsonPrimitive("high"))))
        ws.historyControls["c1"] = on("swe", settings = false)
        highAfterAChat(sent = effort("quality" to "high"))
    }

    @Test
    fun theLevelOfAnOlderAppGoesOutOnceForAnAgentWithoutModels() = runTest(main.dispatcher) {
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(SessionControls(configOptions = byModel.getValue("swe")), now))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, effort = "high"))
        send(launcher())
        assertEquals(null to effort("effort" to "high"), ws.newChatPicks.single())
        assertEquals(LaunchPicks(agent), lastPicks.last(ws.hostId, "p-web"))
    }

    @Test
    fun aStartThatEndsLateSetsNoLevelOnTheModelPickedMeanwhile() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("opus"), now))
        ws.newChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null, runsOn = on("swe"))
        lastPicks.save(ws.hostId, "p-web", LaunchPicks(agent, modelId = "swe", effort = "medium"))
        val started = CompletableDeferred<Unit>()
        ws.agentStart = { started.await() }
        val vm = launcher()
        send(vm)
        assertEquals("Low", on(vm, ModelPickerEvent.SelectModel("opus")).effortLabel)
        started.complete(Unit)
        runCurrent()
        assertEquals("swe", uses.uses.value.single().modelId)
        assertEquals("Opus 5.6" to "Low", vm.state.value.picker.run { label to effortLabel })
    }

    @Test
    fun aSlowReadForOneAgentDoesNotEndTheQuestionToTheNext() = runTest(main.dispatcher) {
        val third = Fixtures.gemini.copy(id = "third", configId = "acp-registry:third", name = "Third")
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini, third)
        ws.chats.value += Fixtures.chat("c9", "Plan the release", ageMs = 7_200_000).copy(stableAgentNamespace = "config:${Fixtures.gemini.configId}")
        val vm = launcher()
        val read = CompletableDeferred<Unit>()
        ws.beforeStoredControls = { read.await() }
        on(vm, ModelPickerEvent.PickAgent(Fixtures.gemini.configId), ModelPickerEvent.PickAgent(third.configId))
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS + 1)
        read.complete(Unit)
        advanceTimeBy(LauncherViewModel.PICK_SETTLES_MS + 1)
        assertEquals(listOf(third.configId to null), ws.asked)
    }

    @Test
    fun whatIsKnownShowsAtOnceAndIsAskedAgainQuietly() = runTest(main.dispatcher) {
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now))
        val vm = launcher()
        on(vm, ModelPickerEvent.Open, ModelPickerEvent.Close)
        assertTrue("it was heard just now", ws.asked.isEmpty())

        now += LauncherViewModel.STALE_MS
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        assertEquals("Medium", on(vm, ModelPickerEvent.Open).effortLabel)
        assertEquals(listOf(agent to "swe"), ws.asked)
        ws.askResults["swe"] = AskResult.Failed("acp_error", "No slot.")
        answer.complete(Unit)
        runCurrent()
        assertEquals("nobody needs to hear of that", "Medium", vm.state.value.picker.effortLabel)
    }

    @Test
    fun anAgentThatDoesNotSayItCanBeAskedAgain() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        ws.askResults["swe"] = AskResult.Failed("spawn_failed", "npx not found")
        val vm = launcher()
        assertEquals(ModelSettings.Unknown("npx not found", canRetry = true), on(vm, ModelPickerEvent.Open).settings)

        ws.askResults["swe"] = AskResult.Offered(on("swe"))
        assertEquals("Medium", on(vm, ModelPickerEvent.AskSettings).effortLabel)
    }

    @Test
    fun aQuickChatAndAPhoneThatOnlyLooksDoNotAsk() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        for (vm in listOf(launcher(projectId = null), launcher(FakeSessions(ws, link = LinkState.Connected(write = false))))) {
            val picker = on(vm, ModelPickerEvent.Open)
            assertEquals(ModelSettings.Unknown(), picker.settings)
            assertTrue(picker.models is ModelListState.Loaded)
        }
        assertTrue(ws.asked.isEmpty())
    }

    @Test
    fun theSessionForTheQuestionsStaysOnlyWhileTheSheetIsOpenAndTheComputerThere() = runTest(main.dispatcher) {
        val sessions = FakeSessions(ws)
        val vm = launcher(sessions)
        on(vm, ModelPickerEvent.Open)
        assertEquals(listOf(true), ws.keptAsking)
        on(vm, ModelPickerEvent.Close)
        assertEquals(listOf(true, false), ws.keptAsking)

        on(vm, ModelPickerEvent.Open)
        sessions.setLink(LinkState.Connecting)
        runCurrent()
        assertEquals(listOf(true, false, true, false), ws.keptAsking)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(true, ws.keptAsking.last())
        sessions.workspace.value = FakeWorkspace()
        runCurrent()
        assertEquals("another computer is on screen", false, ws.keptAsking.last())
    }

    @Test
    fun aModelIsOfferedWithWhatItWasLastSetTo() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val vm = launcher()
        on(vm, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SetOption("effort", "medium"))
        send(vm)

        val later = launcher(projectId = "p-api")
        val picker = on(later, ModelPickerEvent.SelectModel("opus"))
        assertEquals("in every project", "Medium", picker.effortLabel)
        val rows = (picker.models as ModelListState.Loaded).models
        assertEquals(listOf(null, "Medium", null), rows.map { it.lastEffort })
        assertEquals("opus Medium", uses.uses.value.take(5).joinToString { "${it.modelId} ${it.effort}" })
    }

    @Test
    fun theListSaysWhichModelsHaveSomethingToSet() = runTest(main.dispatcher) {
        fun ModelPickerState.has() = (models as ModelListState.Loaded).models.map { it.hasSettings }
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now))
        val vm = launcher()
        assertEquals("only the first was asked", listOf(true, null, null), vm.state.value.picker.has())
        assertEquals(listOf(true, null, false), on(vm, ModelPickerEvent.SelectModel("auto")).has())
        assertEquals("a quick chat asks nobody", listOf(true, false, false), launcher(projectId = null).state.value.picker.has())
        val looks = launcher(FakeSessions(ws, link = LinkState.Connected(write = false)))
        assertEquals(listOf(true, false, false), looks.state.value.picker.has())
    }

    @Test
    fun aSheetThatOpensOnAnotherPageAsksToo() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe").copy(modes = Fixtures.controls.modes)
        on(launcher(), ModelPickerEvent.OpenMode)
        assertEquals(listOf(agent to "swe"), ws.asked)
        assertEquals(listOf(true), ws.keptAsking)
    }

    @Test
    fun aProjectKeepsTheEffortAModelHadThere() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val web = launcher()
        on(web, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SetOption("effort", "low"))
        send(web)
        val api = launcher(projectId = "p-api")
        on(api, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SetOption("effort", "medium"))
        send(api)

        val later = launcher()
        assertEquals("Opus 5.6. Low. Claude Code", pillDescription(later.state.value.picker))
        on(later, ModelPickerEvent.SelectModel("swe"))
        assertEquals("also after a look at another model", "Low", on(later, ModelPickerEvent.SelectModel("opus")).effortLabel)
        on(later, ModelPickerEvent.SetOption("effort", "medium"))
        send(later)
        assertEquals("the next chat goes on with it", "Medium", later.state.value.picker.effortLabel)
        assertEquals("Medium", launcher().state.value.picker.effortLabel)
    }

    @Test
    fun aRecentPickSetsTheAgentTheModelAndTheEffortAtOnce() = runTest(main.dispatcher) {
        val other = Fixtures.gemini.configId
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini)
        uses.used(ModelUse(ws.hostId, other, "swe", "SWE-2", "High", "effort", mapOf("effort" to JsonPrimitive("high"))))
        uses.used(ModelUse(ws.hostId, agent, "auto", "Auto"))
        uses.used(ModelUse(ws.hostId, "gone", "x", "X"))
        ws.historyControls["c1"] = on("opus")
        ws.agentCatalogs.value = mapOf(other to AgentCatalog().startedWith(on("opus"), now))
        val vm = launcher()
        val recent = vm.state.value.picker.recent
        assertEquals(listOf("Auto null", "SWE-2 High"), recent.map { "${it.model} ${it.effort?.name}" })

        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        on(vm, ModelPickerEvent.Open, ModelPickerEvent.PickRecent(recent.last()), ModelPickerEvent.Close)
        answer.complete(Unit)
        runCurrent()
        assertEquals("the answer came after the sheet closed", "SWE-2 High. High. Gemini CLI", pillDescription(vm.state.value.picker))
        send(vm)
        assertEquals("swe" to effort("effort" to "high"), ws.newChatPicks.single())
    }

    @Test
    fun aRecentPickGoesOutBeforeItsAgentSaidWhatItHas() = runTest(main.dispatcher) {
        val other = Fixtures.gemini.configId
        ws.agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini)
        uses.used(ModelUse(ws.hostId, other, "swe", "SWE-2", "High", "effort", mapOf("effort" to JsonPrimitive("high"))))
        val vm = launcher()
        ws.agentStart = { CompletableDeferred<Unit>().await() }
        on(vm, ModelPickerEvent.Open, ModelPickerEvent.PickRecent(vm.state.value.picker.recent.single()), ModelPickerEvent.Close)
        send(vm)
        assertEquals("swe" to effort("effort" to "high"), ws.newChatPicks.single())
    }

    @Test
    fun aModelWithNothingToSetDoesNotSpeakForItsAgent() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("opus")
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("opus"), now).learned("auto", emptyList(), now))
        val picker = on(launcher(), ModelPickerEvent.SelectModel("auto"))
        assertEquals(ModelSettings.None, picker.settings)
        assertEquals(AgentSettings(setsEffortItself = false), picker.agentSettings)
    }

    @Test
    fun aLevelTheAgentRefusedIsSaidInTheChatAndNotRemembered() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        ws.newChatResult = NewChatResult.Started(
            SessionId("c-new"),
            AgentId("agent-new"),
            cwd = null,
            prompt = null,
            runsOn = on("opus"),
            refused = RefusedPick(ControlPick.Option("effort", JsonPrimitive("medium")), "Claude Code did not switch to the setting shown."),
        )
        val vm = launcher()
        val chat = chat(vm.starts)
        on(vm, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SetOption("effort", "medium"))
        send(vm)
        assertEquals("opus" to effort("effort" to "medium", "speed" to "standard", "ultra" to "off"), ws.newChatPicks.single())

        chat.show("c-new")
        runCurrent()
        val notice = chat.composer.value.notice as ComposerNotice.TurnError
        assertEquals("The setting was not changed. Claude Code did not switch to the setting shown.", "${notice.title} ${notice.message}")
        assertEquals("Low", uses.uses.value.single().effort)
        assertEquals("the next chat of this project", "Low", launcher().state.value.picker.effortLabel)
    }

    @Test
    fun anAgentWithoutModelsThatJustAnsweredIsNotLoadedAgain() = runTest(main.dispatcher) {
        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(SessionControls(), now))
        ws.beforeStoredControls = { CompletableDeferred<Unit>().await() }
        assertEquals(ModelListState.UntilStart, on(launcher(), ModelPickerEvent.Open).models)
        assertTrue(ws.asked.isEmpty())
    }

    // In a chat.

    @Test
    fun noPageSaysThatTheAgentCouldNotBeAskedBeforeItWas() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe", settings = false)
        ws.liveControls["c2"] = MutableStateFlow(on("swe").copy(configOptions = emptyList(), settingsUnknown = true))
        val kept = CompletableDeferred<Unit>()
        ws.beforeCatalog = { kept.await() }
        val home = launcher()
        val chat = chat()
        assertEquals(ModelSettings.Asking, on(home, ModelPickerEvent.Open).settings)
        on(chat, ModelPickerEvent.Open)
        assertEquals(ModelSettings.Asking, chat.composer.value.picker.settings)
        assertTrue("what the computer keeps comes first", ws.asked.isEmpty())

        kept.complete(Unit)
        runCurrent()
        assertEquals(listOf("Medium", "Medium"), listOf(home.state.value.picker, chat.composer.value.picker).map { it.effortLabel })
    }

    @Test
    fun aModelPickedAgainInAChatThatRestsGetsItsLevels() = runTest(main.dispatcher) {
        ws.asksOneAtATime = true
        ws.liveControls["c2"] = MutableStateFlow(on("swe").copy(configOptions = emptyList(), settingsUnknown = true))
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        val vm = chat()
        listOf(ModelPickerEvent.Open, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SelectModel("auto"), ModelPickerEvent.SelectModel("opus")).forEach { on(vm, it) }
        assertEquals(ModelSettings.Asking, vm.composer.value.picker.settings)
        answer.complete(Unit)
        runCurrent()
        assertEquals("Low", vm.composer.value.picker.effortLabel)
    }

    @Test
    fun theListOfAChatFollowsWhatTheAgentSaysAndWhatRanLast() = runTest(main.dispatcher) {
        fun ModelPickerState.opus() = (models as ModelListState.Loaded).models.single { it.id == "opus" }
        ws.liveControls["c2"] = MutableStateFlow(on("swe"))
        val vm = chat()
        assertNull("nobody knows yet", vm.composer.value.picker.opus().hasSettings)

        ws.agentCatalogs.value = mapOf(agent to AgentCatalog().startedWith(on("swe"), now).learned("opus", byModel.getValue("opus"), now))
        uses.used(ModelUse(ws.hostId, agent, "opus", "Opus 5.6", "Medium", "effort", mapOf("effort" to JsonPrimitive("medium"))))
        runCurrent()
        val picker = vm.composer.value.picker
        assertEquals(true to "Medium", picker.opus().run { hasSettings to lastEffort })
        assertEquals(listOf("Opus 5.6"), picker.recent.map { it.model })
    }

    @Test
    fun aRecentPickInAChatIsTheModelThenItsEffort() = runTest(main.dispatcher) {
        uses.used(ModelUse(ws.hostId, agent, "opus", "Opus 5.6", "Medium", "effort", mapOf("effort" to JsonPrimitive("medium"))))
        uses.used(ModelUse(ws.hostId, Fixtures.gemini.configId, "opus", "Opus 5.6"))
        ws.liveControls["c2"] = MutableStateFlow(on("swe"))
        val vm = chat()
        val recent = vm.composer.value.picker.recent
        assertEquals("only those of the agent of the chat", listOf(agent), recent.map { it.agentId })
        on(vm, ModelPickerEvent.PickRecent(recent.single()))
        assertEquals(listOf("c2" to ControlPick.Model("opus")), ws.picks)
        assertEquals(listOf(ControlPick.Option("effort", JsonPrimitive("medium"))), ws.pickedAlong.single())
    }

    private fun TestScope.chat(starts: StateFlow<Map<String, ChatStart>> = MutableStateFlow(emptyMap())): ChatViewModel {
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { now }, compute = main.dispatcher, starts = starts, modelUses = uses, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c2")
        runCurrent()
        return vm
    }

    private fun TestScope.on(vm: ChatViewModel, event: ModelPickerEvent): ModelPickerState {
        vm.onComposer(ComposerEvent.Picker(event))
        runCurrent()
        return vm.composer.value.picker
    }

    @Test
    fun aLevelTheAgentRefusedInAChatIsSaidAndNotRemembered() = runTest(main.dispatcher) {
        ws.liveControls["c2"] = MutableStateFlow(on("opus"))
        uses.used(ModelUse(ws.hostId, agent, "opus", "Opus 5.6", "Medium", "effort", mapOf("effort" to JsonPrimitive("medium"))))
        val vm = chat()
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Next")))
        ws.refusedSettings.emit(
            RefusedSetting(SessionId("c2"), RefusedPick(ControlPick.Option("effort", JsonPrimitive("medium")), "Claude Code did not switch to the setting shown.")),
        )
        runCurrent()

        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals("The setting was not changed. Claude Code did not switch to the setting shown.", "${notice.title} ${notice.message}")
        assertEquals("there is no message to send again", false, notice.canRetry)
        assertEquals("Next", vm.composer.value.draft.text)
        assertEquals("Low", uses.uses.value.single().effort)
    }

    @Test
    fun aLevelThatGotNoAnswerInAChatIsStillTheRememberedOne() = runTest(main.dispatcher) {
        ws.liveControls["c2"] = MutableStateFlow(on("opus"))
        uses.used(ModelUse(ws.hostId, agent, "opus", "Opus 5.6", "Medium", "effort", mapOf("effort" to JsonPrimitive("medium"))))
        val vm = chat()
        val unanswered = RefusedPick(ControlPick.Option("effort", JsonPrimitive("medium")), "Claude Code did not switch to the setting shown.", byAgent = false)
        ws.refusedSettings.emit(RefusedSetting(SessionId("c2"), unanswered))
        runCurrent()
        assertEquals("The setting was not changed.", (vm.composer.value.notice as ComposerNotice.TurnError).title)
        assertEquals("Medium", uses.uses.value.single().effort)

        ws.pickResult = ControlResult.SettingUnanswered
        on(vm, ModelPickerEvent.SelectModel("opus"))
        assertEquals("Medium", uses.uses.value.single().effort)
    }

    @Test
    fun aLevelThatGotNoAnswerInANewChatIsRemembered() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = on("swe")
        val unanswered = RefusedPick(ControlPick.Option("effort", JsonPrimitive("medium")), "Claude Code did not switch to the setting shown.", byAgent = false)
        ws.newChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null, runsOn = on("opus"), refused = unanswered)
        val vm = launcher()
        on(vm, ModelPickerEvent.SelectModel("opus"), ModelPickerEvent.SetOption("effort", "medium"))
        send(vm)
        assertEquals("Medium", uses.uses.value.single().effort)
    }

    @Test
    fun aSwitchInAChatSendsTheAgentsOwnValue() = runTest(main.dispatcher) {
        ws.liveControls["c2"] = MutableStateFlow(on("opus"))
        on(chat(), ModelPickerEvent.ToggleOption("ultra", true))
        assertEquals(listOf("c2" to ControlPick.Option("ultra", JsonPrimitive("on"))), ws.picks)
    }

    @Test
    fun aModelPickedInAChatTakesAlongWhatItWasLastSetTo() = runTest(main.dispatcher) {
        val live = MutableStateFlow(on("opus"))
        ws.liveControls["c2"] = live
        val vm = chat()
        live.value = on("opus").let { it.copy(configOptions = it.configOptions.map { o -> if (o.id == "effort") o.copy(currentValue = JsonPrimitive("medium")) else o }) }
        on(vm, ModelPickerEvent.SetOption("effort", "medium"))
        assertEquals("Medium", uses.uses.value.single().effort)

        live.value = on("swe")
        on(vm, ModelPickerEvent.SelectModel("opus"))
        assertEquals(ControlPick.Option("effort", JsonPrimitive("medium")), ws.pickedAlong.single().first())
    }

    @Test
    fun aRestingChatSaysNothingOfAModelNobodyAskedYet() = runTest(main.dispatcher) {
        ws.liveControls["c2"] = MutableStateFlow(on("opus").copy(configOptions = emptyList(), settingsUnknown = true))
        val picker = chat().composer.value.picker
        assertEquals(ModelSettings.Unknown(), picker.settings)
        assertNull(picker.effortLabel)
    }

    @Test
    fun anOldChatThatOnlyKeptItsModelsAsksForTheSettingsWhenItsSheetOpens() = runTest(main.dispatcher) {
        ws.liveControls["c2"] = MutableStateFlow(on("opus", settings = false).copy(settingsUnknown = true))
        assertEquals("Low", on(chat(), ModelPickerEvent.Open).effortLabel)
        assertEquals(listOf(agent to "opus"), ws.asked)
    }

    @Test
    fun aRunningAgentThatOnlyListsModelsHasNothingToSet() = runTest(main.dispatcher) {
        ws.live("c2")
        ws.liveControls["c2"] = MutableStateFlow(on("opus", settings = false).copy(settingsUnknown = true))
        assertEquals(ModelSettings.None, on(chat(), ModelPickerEvent.Open).settings)
        assertTrue(ws.asked.isEmpty())
    }
}
