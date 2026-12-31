package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.StoredAgentConfig
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.BannerAction
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The agent of a first message when the reader picked none. */
@OptIn(ExperimentalCoroutinesApi::class)
class LaunchAgentTest {
    @get:Rule
    val main = MainDispatcherRule()

    private fun agent(id: String, stored: Boolean = true, ready: Boolean = true) = ComposerAgentEntry(
        id = id,
        configId = "acp-registry:$id",
        name = id,
        config = StoredAgentConfig(id = "acp-registry:$id", name = id, command = "npx"),
        status = if (ready) AgentStatus.Ready else AgentStatus.InstallRequired,
        stored = stored,
    )

    private val claude = agent("claude-acp")
    private val codex = agent("codex-acp")
    private val goose = agent("goose")
    private val opencode = agent("opencode")

    private fun chat(id: String, on: ComposerAgentEntry, project: String? = "p-web", ageMs: Long = 60_000) =
        Fixtures.chat(id, id, project, ageMs = ageMs).copy(stableAgentNamespace = "config:${on.configId}")

    private fun defaultOf(
        entries: List<ComposerAgentEntry>,
        chats: List<ChatSummary> = emptyList(),
        projectId: String? = "p-web",
        kept: ComposerAgentEntry? = null,
        lastPick: ComposerAgentEntry? = null,
        listed: Boolean = true,
    ) = defaultAgent(entries, chats, projectId, kept?.configId, lastPick?.configId, listed)?.id

    private val all = listOf(goose, claude, codex, opencode)

    @Test
    fun theLastPickInTheProjectComesFirst() {
        assertEquals("goose", defaultOf(all, listOf(chat("c1", claude)), kept = goose, lastPick = opencode))
        assertEquals("one that cannot start is passed over", "claude-acp", defaultOf(all - goose + goose.copy(status = AgentStatus.Unavailable), listOf(chat("c1", claude)), kept = goose))
    }

    @Test
    fun thenTheAgentOfTheNewestChatInTheProject() {
        val chats = listOf(chat("old", goose, ageMs = 9_000_000), chat("new", opencode), chat("elsewhere", claude, project = "p-api", ageMs = 1_000), chat("quick", goose, project = null, ageMs = 1_000))
        assertEquals("opencode", defaultOf(all, chats, lastPick = goose))
        assertEquals("quick chats are a place of their own", "goose", defaultOf(all, chats, projectId = null, lastPick = claude))
    }

    @Test
    fun thenTheLastPickOnTheComputerAndTheAgentOfItsNewestChat() {
        val elsewhere = listOf(chat("a", goose, project = "p-api"), chat("b", claude, project = "p-api", ageMs = 9_000_000))
        assertEquals("opencode", defaultOf(all, elsewhere, lastPick = opencode))
        assertEquals("goose", defaultOf(all, elsewhere))
    }

    @Test
    fun thenAConfiguredAgentInTheDesktopsOrder() {
        assertEquals("codex-acp", defaultOf(all))
        assertEquals("claude-acp", defaultOf(all - codex + codex.copy(stored = false)))
        assertEquals("opencode", defaultOf(listOf(goose, opencode)))
        assertEquals("one the desktop does not name", "goose", defaultOf(listOf(agent("amp", stored = false), goose)))
    }

    @Test
    fun aReadyAgentNobodyConfiguredIsTheLastResort() {
        assertEquals("amp", defaultOf(listOf(agent("zed", stored = false, ready = false), agent("amp", stored = false))))
        assertEquals("its banner says why it cannot start", "claude-acp", defaultOf(listOf(claude.copy(status = AgentStatus.InstallRequired))))
        assertNull(defaultOf(emptyList()))
    }

    @Test
    fun anAgentThatIsGoneGivesWayToTheNextStep() {
        val chats = listOf(chat("c1", goose), chat("c2", claude, ageMs = 9_000_000))
        val entries = listOf(claude, codex, opencode)
        assertEquals("not the agent of an older chat", "opencode", defaultOf(entries, chats, lastPick = opencode))
        assertEquals("codex-acp", defaultOf(entries, chats))
    }

    @Test
    fun untilTheListsAreThereOnlyTheProjectsOwnPickAnswers() {
        assertNull(defaultOf(all, listOf(chat("c1", claude)), lastPick = goose, listed = false))
        assertEquals("goose", defaultOf(all, kept = goose, listed = false))
    }

    private val picks = InMemoryLaunchPicksStore()

    private fun TestScope.launcher(ws: FakeWorkspace, projectId: String? = "p-web"): LauncherViewModel {
        val vm = LauncherViewModel(FakeSessions(ws), clock = { Fixtures.NOW }, lastPicks = picks, compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open(projectId)
        runCurrent()
        return vm
    }

    private val LauncherViewModel.agent get() = state.value.picker.agentId.removePrefix("acp-registry:")

    @Test
    fun aChatThatMovesOnDoesNotChangeTheAgentUnderTheReader() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(chat("c1", claude)), entries = all)
        val vm = launcher(ws)
        assertEquals("claude-acp", vm.agent)
        advanceTimeBy(2_000)
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Fix the login")))

        ws.chats.value += chat("c2", goose, ageMs = 1_000)
        runCurrent()
        assertEquals("claude-acp", vm.agent)
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals(1, ws.newChats.size)
        assertEquals("the chat went to the agent on screen", "claude-acp", picks.last(ws.hostId, "p-web")?.agentId?.removePrefix("acp-registry:"))
    }

    /** A computer can list its agents bit by bit. */
    @Test
    fun anAgentThatIsListedAMomentLaterStillAnswers() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(chat("c1", goose)), entries = listOf(claude))
        val vm = launcher(ws)
        assertEquals("claude-acp", vm.agent)
        advanceTimeBy(500)
        ws.agentEntries.value = all
        runCurrent()
        assertEquals("goose", vm.agent)

        advanceTimeBy(2_000)
        ws.chats.value += chat("c2", claude, ageMs = 1_000)
        runCurrent()
        assertEquals("and then it stays", "goose", vm.agent)
    }

    @Test
    fun anotherProjectAsksAgainAndAPickGoesAlong() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(chat("c1", claude), chat("c2", goose, project = "p-api", ageMs = 9_000_000)), entries = all)
        val vm = launcher(ws)
        advanceTimeBy(2_000)
        vm.onEvent(LauncherEvent.PickProject("p-api"))
        runCurrent()
        assertEquals("the project's own", "goose", vm.agent)

        vm.onEvent(LauncherEvent.Picker(ModelPickerEvent.PickAgent(opencode.configId)))
        vm.onEvent(LauncherEvent.PickProject("p-web"))
        runCurrent()
        assertEquals("the reader's pick", "opencode", vm.agent)
    }

    @Test
    fun theProjectsLastPickComesBackBeforeItsNewestChat() = runTest(main.dispatcher) {
        picks.save(Fixtures.HOST_A, "p-web", LaunchPicks(goose.configId))
        val vm = launcher(FakeWorkspace(chats = listOf(chat("c1", claude)), entries = all))
        assertEquals("goose", vm.agent)
    }

    @Test
    fun sendWaitsUntilTheComputerListedItsAgents() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(chat("c1", goose)), entries = listOf(claude)).apply { agentsLoaded.value = false }
        val vm = launcher(ws)
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Fix the login")))
        runCurrent()
        assertFalse(vm.state.value.canLaunch)
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertTrue(ws.newChats.isEmpty())
        assertEquals("the words stay", "Fix the login", vm.state.value.draft.text)

        ws.agentEntries.value = all
        ws.agentsLoaded.value = true
        runCurrent()
        assertEquals("goose", vm.agent)
        assertTrue(vm.state.value.canLaunch)
    }

    @Test
    fun agentsThatCouldNotBeReadSaySoAndCanBeReadAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(chat("c1", goose)), entries = emptyList()).apply { agentsLoaded.value = false }
        val sessions = FakeSessions(ws)
        val vm = LauncherViewModel(sessions, computerName = flowOf("Studio"), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertNull("they are on their way", vm.state.value.banner)

        ws.agentsUnread.value = true
        runCurrent()
        assertEquals("Could not read the agents on Studio.", vm.state.value.banner?.title)
        assertEquals("Try again", vm.state.value.banner?.action?.label)
        val answer = CompletableDeferred<Unit>()
        ws.agentReads = answer
        vm.onEvent(LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        vm.onEvent(LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        runCurrent()
        assertEquals("a second tap asks nothing more", 1, ws.agentRefreshes)
        assertEquals("Reading the agents on Studio…", vm.state.value.banner?.title)
        assertNull("it works on it", vm.state.value.banner?.action)
        answer.complete(Unit)
        runCurrent()
        assertEquals("Could not read the agents on Studio.", vm.state.value.banner?.title)

        sessions.setLink(LinkState.Reconnecting(attempt = 1))
        runCurrent()
        assertNull("the page says that the computer is away", vm.state.value.banner)

        sessions.setLink(LinkState.Connected(write = true))
        ws.agentsUnread.value = false
        ws.agentEntries.value = all
        ws.agentsLoaded.value = true
        runCurrent()
        assertNull(vm.state.value.banner)
        assertEquals("goose", vm.agent)
    }
}
