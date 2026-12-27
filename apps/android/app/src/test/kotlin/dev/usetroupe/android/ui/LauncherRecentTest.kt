package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.pillDescription
import dev.usetroupe.android.feature.chat.composer.RecentStatus
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LauncherRecentTest {
    @get:Rule
    val main = MainDispatcherRule()

    @Test
    fun newChatListsTheProjectsLatestChatsNewestFirst() {
        val chats = Fixtures.chats + listOf(
            Fixtures.chat("c5", "Old refactor", ageMs = 86_400_000),
            Fixtures.chat("c6", "Older notes", ageMs = 2 * 86_400_000),
        )
        val rows = LauncherViewModel.recentChats(chats, listOf(Fixtures.claude), "p-web", Fixtures.NOW)
        assertEquals("three at most, this project only, newest first", listOf("c1", "c2", "c5"), rows.map { it.id })
        assertEquals("Fix the flaky login test", rows[0].title)
        assertEquals("Claude Code", rows[0].agentName)
        assertEquals(RecentStatus.Working, rows[0].status)
        assertEquals(RecentStatus.Done, rows[1].status)
        assertEquals("1m", rows[0].time)
        assertEquals("Fix the flaky login test, Working, 1m", rows[0].label)
    }

    @Test
    fun aQuickChatTargetListsQuickChats() {
        val rows = LauncherViewModel.recentChats(Fixtures.chats, emptyList(), projectId = null, now = Fixtures.NOW)
        assertEquals(listOf("c4"), rows.map { it.id })
        assertEquals(null, rows.single().agentName)
    }

    @Test
    fun anArchivedChatIsNotARecentOne() {
        val chats = Fixtures.chats.map { if (it.id.value == "c1") it.copy(archivedAt = Fixtures.NOW) else it }
        assertEquals(listOf("c2"), LauncherViewModel.recentChats(chats, emptyList(), "p-web", Fixtures.NOW).map { it.id })
    }

    @Test
    fun tappingARecentChatOpensItAndCreatesNothing() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        val navs = mutableListOf<LauncherNav>()
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.open("p-web")
        runCurrent()
        assertEquals("Recent in troupe-web", vm.state.value.recentTitle)
        assertEquals(listOf("c1", "c2"), vm.state.value.recent.map { it.id })

        vm.onEvent(LauncherEvent.OpenRecent("c2"))
        runCurrent()
        assertEquals(listOf<LauncherNav>(LauncherNav.OpenChat("c2")), navs)
        assertTrue(ws.newChats.isEmpty())
    }

    @Test
    fun pickingAgentAndModelBeforeSendCreatesNoChat() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        val picker = vm.state.value.picker
        assertEquals("with no model known the pill names the agent alone", "Claude Code", picker.label)
        assertEquals("Default model. Claude Code", pillDescription(picker))
        assertEquals(ModelListState.UntilStart, picker.models)

        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.Open))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.codex.configId)))
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes")))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.claude.configId)))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.Close))
        vm.onEvent(LauncherEvent.OpenProjects)
        vm.onEvent(LauncherEvent.PickProject("p-api"))
        runCurrent()
        assertTrue("nothing starts before Send", ws.newChats.isEmpty())
        assertEquals("Claude Code", vm.state.value.picker.agentName)

        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("p-api", ws.newChats.single().first?.id?.value)
    }

    /** The agent's newest chat says what the next one starts on; its mode stays behind. */
    @Test
    fun thePillShowsTheAgentsLastModelAndEffortAndSendUsesThem() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls }
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals("Sonnet 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
        assertEquals("a new chat never inherits Bypass", "default", vm.state.value.picker.modeId)

        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SelectModel("opus")))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SetOption("thought_level", "low")))
        vm.open(null)
        runCurrent()
        assertEquals("the picks follow a new target", "Opus 5.5. Low. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Go")))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("opus" to ("thought_level" to JsonPrimitive("low")), ws.newChatPicks.single())
    }

    @Test
    fun anotherAgentNeverShowsThisAgentsModel() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls }
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SelectModel("opus")))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.codex.configId)))
        runCurrent()
        assertEquals("Default model. Codex", pillDescription(vm.state.value.picker))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.claude.configId)))
        runCurrent()
        assertEquals("the old pick is gone", "Sonnet 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
    }

    /** The phone still holds a closed chat's controls; the computer may have changed them since. */
    @Test
    fun thePillFollowsTheHostOverAClosedChatsControls() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            liveControls["c1"] = MutableStateFlow(Fixtures.controls)
            historyControls["c1"] = Fixtures.controls.copy(models = Fixtures.controls.models!!.copy(currentModelId = "opus"))
        }
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals("Opus 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
    }

    @Test
    fun anotherComputerNeverShowsThisOnesModel() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls })
        val vm = LauncherViewModel(sessions, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals("Sonnet 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        val answer = CompletableDeferred<Unit>()
        sessions.workspace.value = FakeWorkspace().apply { beforeStoredControls = { answer.await() } }
        runCurrent()
        assertEquals("while the other computer has not answered", "Default model. Claude Code", pillDescription(vm.state.value.picker))
    }

    @Test
    fun aNewerChatTakesTheOlderChatsModelOffThePillAtOnce() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls }
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals("Sonnet 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        val answer = CompletableDeferred<Unit>()
        ws.beforeStoredControls = { answer.await() }
        ws.historyControls["c9"] = Fixtures.controls.copy(models = Fixtures.controls.models!!.copy(currentModelId = "opus"))
        ws.chats.value += Fixtures.chat("c9", "Newest", ageMs = 1_000)
        runCurrent()
        assertEquals("while the host has not answered", "Default model. Claude Code", pillDescription(vm.state.value.picker))
        answer.complete(Unit)
        runCurrent()
        assertEquals("Opus 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
    }

    @Test
    fun theNextChatIsOfferedThePicksOfTheLastOne() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls }
        val started = ws.newChatResult
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SelectModel("opus")))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SetOption("thought_level", "low")))
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Go")))
        runCurrent()
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("Opus 5.5. Low. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        ws.newChatResult = started
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        val picks = "opus" to ("thought_level" to JsonPrimitive("low"))
        assertEquals(listOf(picks, picks), ws.newChatPicks)
        assertEquals("the next chat is offered them again", "Opus 5.5. Low. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
    }

    @Test
    fun aComputerWithoutThePickedAgentTakesNoneOfItsPicks() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace().apply { historyControls["c1"] = Fixtures.controls })
        val vm = LauncherViewModel(sessions, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SelectModel("opus")))
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SetOption("thought_level", "low")))
        runCurrent()
        assertEquals("Opus 5.5. Low. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        val chat = Fixtures.chat("g1", "Tidy the docs").copy(stableAgentNamespace = "config:${Fixtures.gemini.configId}")
        sessions.workspace.value = FakeWorkspace(chats = listOf(chat), entries = listOf(Fixtures.gemini)).apply { historyControls["g1"] = Fixtures.controls }
        runCurrent()
        assertEquals("Sonnet 5.5. High. Ask first mode. Gemini CLI", pillDescription(vm.state.value.picker))
    }

    @Test
    fun anEffortThatIsNoLongerOfferedFallsBackToTheHosts() = runTest(main.dispatcher) {
        val live = MutableStateFlow(Fixtures.controls)
        val ws = FakeWorkspace().apply {
            liveControls["c1"] = live
            historyControls["c1"] = Fixtures.controls
        }
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.SetOption("thought_level", "low")))
        runCurrent()
        assertEquals("Sonnet 5.5. Low. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))

        val effort = Fixtures.controls.thoughtLevelOption!!
        live.value = Fixtures.controls.copy(configOptions = listOf(effort.copy(options = listOf(ConfigSelectEntry.Option("high", "High")))))
        runCurrent()
        assertEquals("Sonnet 5.5. High. Ask first mode. Claude Code", pillDescription(vm.state.value.picker))
    }
}
