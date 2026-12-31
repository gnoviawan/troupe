package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ListAnswer
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatFailure
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.projects.shell.CardButton
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.DiffStat
import dev.usetroupe.android.feature.projects.shell.HomeBody
import dev.usetroupe.android.feature.projects.shell.HomeChatUi
import dev.usetroupe.android.feature.projects.shell.HomeView
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.nav.SeenComputer
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class HomeViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private class Home(val ws: FakeWorkspace, val sessions: FakeSessions, val shell: ShellViewModel, val vm: HomeViewModel) {
        val body: HomeBody get() = vm.state.value.body

        /** Each group as `label: chat ids`. */
        val groups: List<String>
            get() = (body as HomeBody.Inbox).groups.map { group -> "${group.kind.label}: ${group.chats.joinToString(" ") { it.row.id }}" }

        fun chat(id: String): HomeChatUi = (body as HomeBody.Inbox).groups.flatMap { it.chats }.single { it.row.id == id }
    }

    private fun TestScope.home(ws: FakeWorkspace, link: LinkState = LinkState.Connected(write = true), kept: LastPlaceStore = InMemoryLastPlaceStore()): Home {
        val sessions = FakeSessions(ws, link)
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
        val shell = ShellViewModel(sessions, hosts, kept, clock = { Fixtures.NOW })
        val vm = HomeViewModel(sessions, shell.state, shell.projectChanges, shell.failures, shell.seen, clock = { Fixtures.NOW }, compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        return Home(ws, sessions, shell, vm)
    }

    private fun waiting(id: String, ageMs: Long) = Fixtures.chat(id, "Chat $id", ageMs = ageMs).copy(needsYou = true)

    private fun ask(id: String) = ChatDetail(
        ask = ChatAsk(
            kind = ChatAskKind.Permission,
            requestId = "r-$id",
            text = "bun run build",
            tool = ToolKind.Execute,
            options = listOf(PermissionOption("yes", "Yes", PermissionOptionKind.AllowOnce), PermissionOption("no", "No", PermissionOptionKind.RejectOnce)),
        ),
    )

    /** Two chats that wait with a command each. */
    private fun twoWait(answer: ListAnswer) = FakeWorkspace(chats = listOf(waiting("a", 60_000), waiting("b", 120_000))).apply {
        chatDetails.value = mapOf(SessionId("a") to ask("a"), SessionId("b") to ask("b"))
        listAnswer = answer
    }

    private fun ChatSummary.busyAgain() = copy(needsYou = false, busy = true)

    @Test
    fun chatsOfEveryProjectAreGroupedByWhatTheyDo() = runTest(main.dispatcher) {
        val home = home(
            FakeWorkspace(
                chats = listOf(
                    Fixtures.chat("c1", "Fix the flaky login test", busy = true),
                    waiting("c2", 3_600_000),
                    Fixtures.chat("c3", "Billing webhook retries", project = "p-api", ageMs = 7_200_000),
                    Fixtures.chat("c4", "Quick question about regex", project = null, ageMs = 600_000),
                    waiting("c5", 9_000_000),
                ),
            ),
        )
        assertEquals(listOf("Needs you: c2 c5", "Working: c1", "Today: c4 c3"), home.groups)
        assertEquals("billing-api", home.chat("c3").row.place)
    }

    @Test
    fun theHeadersPickIsWhatTheListShows() = runTest(main.dispatcher) {
        val home = home(FakeWorkspace())
        home.shell.onEvent(ShellEvent.SetFilter(ChatFilter.Project("p-api")))
        runCurrent()
        assertEquals(listOf("Today: c3"), home.groups)
        home.shell.onEvent(ShellEvent.SetFilter(ChatFilter.Quick))
        runCurrent()
        assertEquals(listOf("Today: c4"), home.groups)
    }

    private suspend fun saidBefore() = InMemoryLastPlaceStore().apply { saveSeenComputers(mapOf(Fixtures.HOST_A to SeenComputer(saysWhatChatsAsk = true))) }

    @Test
    fun aChatThatWaitsHasTheRoomOfItsQuestionBeforeTheComputerSaysIt() = runTest(main.dispatcher) {
        val kept = InMemoryLastPlaceStore()
        assertNull("this computer never said what a chat asks", home(FakeWorkspace(chats = listOf(waiting("a", 60_000))), kept = kept).chat("a").card)
        home(twoWait(ListAnswer.Done), kept = kept)

        val home = home(FakeWorkspace(chats = listOf(waiting("a", 60_000))), kept = kept)
        assertEquals(true, home.chat("a").card?.coming)
        assertEquals("Review it", home.chat("a").card?.button?.label)

        home.ws.chatDetails.value = mapOf(SessionId("a") to ask("a"))
        runCurrent()
        assertEquals("bun run build", home.chat("a").card?.command)
        assertEquals(false, home.chat("a").card?.coming)
    }

    @Test
    fun aComputerThatSaysItNoMoreLosesTheRoomForIt() = runTest(main.dispatcher) {
        val kept = saidBefore()
        val home = home(FakeWorkspace(chats = listOf(waiting("a", 60_000))), LinkState.Connecting, kept)
        advanceTimeBy(10_000)
        assertEquals("the wait starts when the computer is there", true, home.chat("a").card?.coming)

        home.sessions.setLink(LinkState.Connected(write = true))
        advanceTimeBy(3_001)
        runCurrent()
        assertNull(home.chat("a").card)
        assertNull("nor the next time", home(FakeWorkspace(chats = listOf(waiting("a", 60_000))), kept = kept).chat("a").card)
    }

    @Test
    fun theFirstDayIsSaidOnlyOnceTheComputerListedItsChats() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = emptyList()).apply { chatsLoaded.value = false }
        val home = home(ws)
        assertEquals(HomeBody.Loading, home.body)
        ws.chatsLoaded.value = true
        runCurrent()
        assertEquals(HomeBody.FirstDay("Studio", hasProject = true), home.body)
    }

    @Test
    fun anAnswerIsReadThenTheChatGoesOnAndTheNextOneAsks() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Done))
        assertEquals("r-a", home.chat("a").card?.requestId)
        assertNull(home.chat("b").card)

        home.vm.answer("a", "r-a", allow = true)
        runCurrent()
        assertEquals(listOf<Pair<String, Any?>>("r-a" to "yes"), home.ws.listAnswers)
        assertEquals("Allowed once", home.chat("a").card?.said?.words)

        // The computer drops the request at once; the card stays for as long as it takes to read it.
        home.ws.chats.value = home.ws.chats.value.map { if (it.id.value == "a") it.busyAgain() else it }
        home.ws.chatDetails.value = mapOf(SessionId("b") to ask("b"))
        advanceTimeBy(799)
        runCurrent()
        assertEquals("Allowed once", home.chat("a").card?.said?.words)
        assertEquals(listOf("Needs you: a b"), home.groups)

        advanceTimeBy(2)
        runCurrent()
        assertEquals(listOf("Needs you: b", "Working: a"), home.groups)
        assertEquals("r-b", home.chat("b").card?.requestId)
    }

    @Test
    fun aRejectSendsTheRejectOption() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Done))
        home.vm.answer("a", "r-a", allow = false)
        runCurrent()
        assertEquals(listOf<Pair<String, Any?>>("r-a" to "no"), home.ws.listAnswers)
        assertEquals("Rejected", home.chat("a").card?.said?.words)
    }

    @Test
    fun anAnswerThatDidNotCountSaysSoAndCanBeGivenAgain() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Lost))
        home.vm.answer("a", "r-a", allow = true)
        runCurrent()
        val card = home.chat("a").card
        assertNull(card?.said)
        assertEquals("No reply came back. Your answer may not have arrived.", card?.problem)
        assertEquals(CardButton.Allow("Allow once"), card?.button)

        home.ws.listAnswer = ListAnswer.NotAllowed
        home.vm.answer("a", "r-a", allow = true)
        runCurrent()
        assertEquals("This phone is not allowed to answer.", home.chat("a").card?.problem)
        assertEquals("only the chat is left", CardButton.Open("Review it"), home.chat("a").card?.button)

        home.ws.listAnswer = ListAnswer.Refused("The agent stopped.")
        home.vm.answer("a", "r-a", allow = true)
        runCurrent()
        assertEquals("The agent stopped.", home.chat("a").card?.problem)
    }

    @Test
    fun aRequestAnotherDeviceAnsweredSaysSoAndLeaves() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Gone))
        home.vm.answer("a", "r-a", allow = true)
        runCurrent()
        assertEquals("Answered elsewhere, or not needed any more", home.chat("a").card?.said?.words)
        advanceTimeBy(1_801)
        runCurrent()
        assertEquals(listOf("Needs you: b", "Working: a"), home.groups)
    }

    @Test
    fun anAnswerTheComputerNeverActsOnComesBack() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Done))
        home.vm.answer("a", "r-a", allow = true)
        advanceTimeBy(1_000)
        assertEquals(listOf("Needs you: b", "Working: a"), home.groups)
        advanceTimeBy(11_000)
        runCurrent()
        assertEquals(listOf("Needs you: b a"), home.groups.map { it })
    }

    @Test
    fun aTapForARequestThatIsNoLongerThereSendsNothing() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Done))
        home.vm.answer("a", "r-older", allow = true)
        runCurrent()
        assertEquals(emptyList<Pair<String, Any?>>(), home.ws.listAnswers)
    }

    @Test
    fun aTimeOnTheScreenFollowsTheClockSettingWhenItChanges() = runTest(main.dispatcher) {
        val home = home(FakeWorkspace(chats = listOf(Fixtures.chat("a", "Upgrade to React 20", ageMs = 24 * 3_600_000L))))
        fun time() = home.chat("a").row.time.orEmpty()
        assertEquals(listOf("Yesterday: a"), home.groups)
        try {
            assertTrue(time(), Regex("""\d\d:\d\d""").matches(time()))
            PhoneClock.set(hours24 = false)
            runCurrent()
            assertTrue(time(), Regex("""\d{1,2}:\d\d\D+""").matches(time()))
        } finally {
            PhoneClock.set(hours24 = true)
        }
    }

    @Test
    fun aFailedChatCountsOnTheTabUntilItGoesOn() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(Fixtures.chat("a", "Billing webhook retries", unread = true)))
        val home = home(ws)
        assertEquals(0, home.shell.state.value.attentionCount)

        ws.chatDetails.value = mapOf(SessionId("a") to ChatDetail(failure = ChatFailure("Usage limit, resets 18:40")))
        runCurrent()
        assertEquals(listOf("Needs you: a"), home.groups)
        assertEquals("Usage limit, resets 18:40", home.chat("a").row.note)
        assertEquals(1, home.shell.state.value.attentionCount)

        ws.chats.value = ws.chats.value.map { it.copy(unread = false) }
        runCurrent()
        assertEquals("read", listOf("Today: a"), home.groups)
        assertEquals(0, home.shell.state.value.attentionCount)
    }

    @Test
    fun whatChangedInAProjectIsReadOnlyForTheViewThatShowsIt() = runTest(main.dispatcher) {
        val home = home(FakeWorkspace())
        assertEquals(emptyMap<String, Any>(), home.ws.changes)

        home.shell.onEvent(ShellEvent.SetHomeView(HomeView.ByProject))
        runCurrent()
        home.ws.changes.getValue("/src/billing-api").value = GitDiffStat(added = 12, removed = 3, files = emptyMap(), root = "/src/billing-api")
        runCurrent()
        assertEquals(
            listOf("troupe-web" to null, "billing-api" to DiffStat(12, 3), "Quick chats" to null),
            (home.body as HomeBody.Projects).groups.map { it.name to it.changes },
        )
    }

    @Test
    fun whatChangedIsReadOnlyInProjectsThatHaveAHead() = runTest(main.dispatcher) {
        val chats = listOf(Fixtures.chat("a", "Fix the flaky login test"), Fixtures.chat("b", "Billing webhook retries", project = "p-api").copy(archivedAt = Fixtures.NOW))
        val home = home(FakeWorkspace(chats = chats))
        home.shell.onEvent(ShellEvent.SetHomeView(HomeView.ByProject))
        runCurrent()
        assertEquals(listOf("troupe-web"), (home.body as HomeBody.Projects).groups.map { it.name })
        assertEquals(setOf("/src/troupe-web"), home.ws.changes.keys)

        home.ws.chats.value += Fixtures.chat("c", "Tax rounding on invoices", project = "p-api")
        runCurrent()
        assertEquals(setOf("/src/troupe-web", "/src/billing-api"), home.ws.changes.keys)
    }

    @Test
    fun aChatThatFailsWhileAnotherTabShowsIsCountedThere() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = listOf(Fixtures.chat("a", "Billing webhook retries", unread = true)))
        val sessions = FakeSessions(ws, LinkState.Connected(write = true))
        val shell = ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
        val vm = HomeViewModel(sessions, shell.state, shell.projectChanges, shell.failures, shell.seen, clock = { Fixtures.NOW }, compute = main.dispatcher)
        backgroundScope.launch { shell.state.collect {} }
        backgroundScope.launch { vm.followFailures() }
        runCurrent()
        assertEquals(0, shell.state.value.attentionCount)

        ws.chatDetails.value = mapOf(SessionId("a") to ChatDetail(failure = ChatFailure("Usage limit, resets 18:40")))
        runCurrent()
        assertEquals(1, shell.state.value.attentionCount)
    }

    @Test
    fun anOfflineComputerKeepsItsChatsAndSaysNothingRuns() = runTest(main.dispatcher) {
        val home = home(FakeWorkspace())
        assertEquals(listOf("Working: c1", "Today: c4 c2 c3"), home.groups)
        home.sessions.setLink(LinkState.Offline)
        runCurrent()
        assertEquals(listOf("Today: c1 c4 c2 c3"), home.groups)
    }

    @Test
    fun aPhoneThatMayOnlyLookGetsNoAnswerButtons() = runTest(main.dispatcher) {
        val home = home(twoWait(ListAnswer.Done), LinkState.Connected(write = false))
        val card = home.chat("a").card
        assertEquals(CardButton.Open("Review it"), card?.button)
        assertEquals(false, card?.canReject)
    }
}
