package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.DEFAULT_MODEL_LABEL
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.RecentStatus
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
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
        assertEquals("the model is the agent's default until the chat starts", DEFAULT_MODEL_LABEL, picker.label)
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
}
