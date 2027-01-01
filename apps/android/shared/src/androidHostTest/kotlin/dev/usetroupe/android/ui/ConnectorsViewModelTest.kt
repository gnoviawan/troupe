package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.connectors.ChatConnectorList
import dev.usetroupe.android.core.data.connectors.ConnectorAnswer
import dev.usetroupe.android.core.data.connectors.ConnectorSave
import dev.usetroupe.android.core.data.connectors.ConnectorSignIn
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorTool
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.connectors.RestartBlock
import dev.usetroupe.android.core.data.connectors.RestartCheck
import dev.usetroupe.android.core.data.connectors.RestartResult
import dev.usetroupe.android.core.data.connectors.SkippedConnector
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.SwitchAttempt
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.ConnectorTransport
import dev.usetroupe.android.core.model.McpCapabilities
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeConnectors
import dev.usetroupe.android.fakes.FakeConnectors.Companion.connector
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.connectors.ChatConnectorsUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.chat.connectors.ConnectorStatusUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorsUiState
import dev.usetroupe.android.feature.chat.connectors.RestartUi
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import okio.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** V15: the connectors in the composer, from the switch to what a chat starts with. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorsViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val host = FakeConnectors(connector("Linear"), connector("GitHub"), connector("Notion", on = false))
    private val ws = FakeWorkspace().apply { composerConnectors = host }
    private val sessions = FakeSessions(ws)

    /** The browser, as a test plays it: it comes back with [comesBackWith]. */
    private inner class Browser(var comesBackWith: String? = "http://127.0.0.1:41999/oauth/callback?code=c-1&state=s-1") : SignInCallback {
        var listens = true

        /** It stops hearing while the browser is open. */
        var deaf = false

        /** Set to have the person stay in the browser until it is completed. */
        var stays: CompletableDeferred<Unit>? = null
        val states = mutableListOf<String>()

        override suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String? {
            if (!listens) return null
            states += state
            listening()
            stays?.await()
            if (deaf) throw IOException("the socket is gone")
            return comesBackWith
        }
    }

    private val browser = Browser()
    private val vm by lazy { ConnectorsViewModel(sessions, browser) }
    private val place = MutableStateFlow(ConnectorPlace(ws, agentName = "Claude", open = true))
    private var state: ConnectorsUiState? = null

    private fun TestScope.watch() {
        backgroundScope.launch { vm.at(place).collect { state = it } }
        runCurrent()
    }

    private fun names() = state?.rows?.map { it.name }

    private fun works(tools: Int) = ConnectorStatus.Works(List(tools) { ConnectorTool("tool-$it") })

    @Test
    fun aClosedPageAsksForLogosOnlyAndAnOpenOneTriesTheConnectors() = runTest(main.dispatcher) {
        place.value = place.value.copy(open = false)
        watch()
        assertEquals(listOf("Linear", "GitHub", "Notion"), names())
        assertEquals(1, host.logoReads.size)
        assertEquals(emptyList<List<String>>(), host.looks)

        place.value = place.value.copy(open = true)
        runCurrent()
        assertEquals(1, host.looks.size)
    }

    @Test
    fun aSwitchTurnsTheConnectorOffForTheComputer() = runTest(main.dispatcher) {
        watch()
        vm.onEvent(ConnectorEvent.Switch("id-linear", false))
        runCurrent()
        assertEquals(listOf("GitHub"), state?.inUse?.map { it.name })
        assertNull(vm.toast.value)
    }

    @Test
    fun aSwitchTheComputerDidNotSaveSaysWhatIsStillTrue() = runTest(main.dispatcher) {
        host.refusal = ConnectorSave.Failed("INTERNAL", "disk full")
        watch()
        vm.onEvent(ConnectorEvent.Switch("id-linear", false))
        runCurrent()
        assertEquals("Couldn't save. Linear is still on.", vm.toast.value?.text)
        assertEquals(true, state?.rows?.first { it.name == "Linear" }?.on)
        vm.toastGone()
        assertNull(vm.toast.value)
    }

    @Test
    fun aBrokenConnectorGoesFirstAndStaysThereWhileItIsTriedAgain() = runTest(main.dispatcher) {
        watch()
        host.statuses.value = mapOf("id-linear" to works(24), "id-github" to ConnectorStatus.Checking)
        runCurrent()
        assertEquals(listOf("Linear", "GitHub", "Notion"), names())

        host.statuses.value = mapOf("id-linear" to works(24), "id-github" to ConnectorStatus.Unreachable)
        runCurrent()
        assertEquals(listOf("GitHub", "Linear", "Notion"), names())
        assertEquals(listOf("Unreachable", "24 tools", null), state?.rows?.map { it.status?.words })

        vm.onEvent(ConnectorEvent.TryAgain("id-github"))
        assertEquals(listOf("GitHub"), host.again)
        host.statuses.value = mapOf("id-linear" to works(24), "id-github" to ConnectorStatus.Checking)
        runCurrent()
        assertEquals(listOf("GitHub", "Linear", "Notion"), names())

        // Off under the finger: it keeps its place, and says nothing about how it does.
        vm.onEvent(ConnectorEvent.Switch("id-github", false))
        runCurrent()
        assertEquals("GitHub", names()?.first())
        assertNull(state?.rows?.first()?.status)
    }

    @Test
    fun aComputerThatTellsNothingLeavesOnAndOff() = runTest(main.dispatcher) {
        watch()
        assertEquals(listOf(true, true, false), state?.rows?.map { it.on })
        assertTrue(state!!.rows.all { it.status == null })
    }

    @Test
    fun aComputerThatWasNotAskedYetSaysCheckingFromTheStart() = runTest(main.dispatcher) {
        host.tells.value = null
        watch()
        assertEquals(listOf("Checking", "Checking", null), state?.rows?.map { it.status?.words })

        host.tells.value = false
        runCurrent()
        assertTrue(state!!.rows.all { it.status == null })
    }

    @Test
    fun aConnectorTheAgentCannotReachNamesTheAgent() = runTest(main.dispatcher) {
        host.capabilities.value = AgentCapabilities(mcpCapabilities = McpCapabilities(http = false))
        watch()
        assertEquals(listOf("Claude", "Claude", "Claude"), state?.rows?.map { it.unsupportedBy })
        assertEquals(emptyList<Any>(), state?.inUse)
    }

    @Test
    fun signInOpensTheBrowserAndTradesTheAddressItComesBackWith() = runTest(main.dispatcher) {
        val pages = mutableListOf<String>()
        var back = 0
        backgroundScope.launch { vm.signInPages.collect { pages += it } }
        backgroundScope.launch { vm.signedIn.collect { back++ } }
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(listOf("https://sign.in/authorize?state=s-1&x=1"), pages)
        assertEquals(listOf("s-1"), browser.states)
        assertEquals(listOf("http://127.0.0.1:41999/oauth/callback?code=c-1&state=s-1"), host.finished)
        assertEquals(1, back)
        assertEquals(listOf("Linear"), host.again)
        assertNull(vm.toast.value)
    }

    @Test
    fun aSignInThatIsBeingFinishedIsNotStartedOver() = runTest(main.dispatcher) {
        host.statuses.value = mapOf("id-linear" to ConnectorStatus.SignInNeeded)
        host.tradeHold = CompletableDeferred()
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        val row = state?.rows?.first { it.id == "id-linear" }
        assertEquals(ConnectorStatusUi.NeedsSignIn(finishing = true), row?.status)
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(1, browser.states.size)

        host.tradeHold?.complete(Unit)
        runCurrent()
        assertEquals(1, host.finished.size)
        assertEquals(listOf("Linear"), host.again)
        assertNull(vm.signIn.value)
    }

    @Test
    fun aLostAnswerToTheSignInAsksTheComputerBeforeItSendsTheAddressAgain() = runTest(main.dispatcher) {
        host.finishes += ConnectorAnswer.Failed("UNREACHABLE", "The computer did not answer.")
        host.holdsSignIn = true
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(1, host.finished.size)
        assertEquals(listOf("Linear"), host.again)

        host.finishes += ConnectorAnswer.Failed("UNREACHABLE", "The computer did not answer.")
        host.holdsSignIn = false
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(3, host.finished.size)
    }

    @Test
    fun aSignInThatCannotStartOrIsRefusedSaysSo() = runTest(main.dispatcher) {
        watch()
        browser.listens = false
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals("Couldn't start the sign-in to Linear. Try again.", vm.toast.value?.text)

        browser.listens = true
        host.finishes += ConnectorAnswer.Failed("BAD_REQUEST", "access_denied")
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals("The sign-in to Linear did not finish. Try again.", vm.toast.value?.text)
        assertEquals(emptyList<String>(), host.again)
    }

    @Test
    fun aSignInAddressThatIsNoWebPageOpensNothing() = runTest(main.dispatcher) {
        val pages = mutableListOf<String>()
        backgroundScope.launch { vm.signInPages.collect { pages += it } }
        host.signInStart = ConnectorAnswer.Ok(ConnectorSignIn("intent://pay?state=s-1#Intent;end", "http://127.0.0.1:41999/oauth/callback"))
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(emptyList<String>(), pages)
        assertEquals("Couldn't start the sign-in to Linear. Try again.", vm.toast.value?.text)
    }

    /** A closed browser tab is a change of mind, not a failure. */
    @Test
    fun aPhoneThatStopsHearingTheBrowserSaysSoAndTakesThePageAway() = runTest(main.dispatcher) {
        var back = 0
        backgroundScope.launch { vm.signedIn.collect { back++ } }
        browser.deaf = true
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals("The sign-in to Linear did not finish. Try again.", vm.toast.value?.text)
        assertEquals(1, back)
    }

    @Test
    fun aSignInNobodyFinishedIsQuiet() = runTest(main.dispatcher) {
        browser.comesBackWith = null
        watch()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(emptyList<String>(), host.finished)
        assertNull(vm.toast.value)
    }

    @Test
    fun aPageThatDidNotComeBackIsFinishedWithItsAddress() = runTest(main.dispatcher) {
        backgroundScope.launch { vm.shownInSettings(ws.hostId) }
        browser.stays = CompletableDeferred()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(true, vm.signIn.value?.inBrowser)

        vm.paste("https://sign.in/authorize?state=s-1&code=c-9")
        runCurrent()
        vm.paste("http://127.0.0.1:41999/oauth/callback?code=c-9&state=another")
        runCurrent()
        assertEquals("That is not where this sign-in ended. Copy the whole address of the page.", vm.toast.value?.text)
        assertEquals(emptyList<String>(), host.finished)

        vm.paste(" http://127.0.0.1:41999/oauth/callback?code=c-9&state=s-1 ")
        runCurrent()
        assertEquals(listOf("http://127.0.0.1:41999/oauth/callback?code=c-9&state=s-1"), host.finished)
        assertEquals(listOf("Linear"), host.again)
        assertNull(vm.signIn.value)
    }

    @Test
    fun aPortThatIsTakenStillOpensThePageInSettings() = runTest(main.dispatcher) {
        val pages = mutableListOf<String>()
        backgroundScope.launch { vm.signInPages.collect { pages += it } }
        backgroundScope.launch { vm.shownInSettings(ws.hostId) }
        browser.listens = false
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(listOf("https://sign.in/authorize?state=s-1&x=1"), pages)
        vm.paste("http://127.0.0.1:41999/oauth/callback?code=c-9&state=s-1")
        runCurrent()
        assertEquals(1, host.finished.size)
        assertNull(vm.toast.value)
    }

    /** An address that was pasted for one sign-in is not for the next. */
    @Test
    fun anAddressFromBeforeEndsNoLaterSignIn() = runTest(main.dispatcher) {
        backgroundScope.launch { vm.shownInSettings(ws.hostId) }
        vm.paste("http://127.0.0.1:41999/oauth/callback?code=old&state=s-1")
        browser.stays = CompletableDeferred()
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        assertEquals(emptyList<String>(), host.finished)
    }

    @Test
    fun theGearAndAddOpenThePagesInSettings() = runTest(main.dispatcher) {
        val asked = mutableListOf<ConnectorEvent>()
        backgroundScope.launch { vm.pages.collect { asked += it } }
        vm.onEvent(ConnectorEvent.Manage)
        vm.onEvent(ConnectorEvent.Add)
        runCurrent()
        assertEquals(listOf(ConnectorEvent.Manage, ConnectorEvent.Add), asked)
    }

    @Test
    fun aPhoneThatCanOnlyWatchAsksForAccess() = runTest(main.dispatcher) {
        sessions.setLink(LinkState.Connected(write = false))
        sessions.setDeviceChanges(DeviceChangesBannerUi(status = ChangesRequestStatus.Available, hostName = "Studio"))
        watch()
        assertEquals(ChangesRequest.Available, state?.viewOnly?.request)
        vm.onEvent(ConnectorEvent.AskForAccess)
        assertEquals(listOf(ws.hostId), sessions.asks)
    }

    @Test
    fun aPhoneThatMayMakeChangesNowHasTheConnectorsTriedAgain() = runTest(main.dispatcher) {
        sessions.setLink(LinkState.Connected(write = false))
        watch()
        assertEquals(1, host.looks.size)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(2, host.looks.size)
    }

    /** Lets the computer answer only after the person went on to another one. */
    private fun TestScope.answersAfterASwitch(act: () -> Unit) {
        sessions.workspace.value = ws
        runCurrent()
        val answer = CompletableDeferred<Unit>().also { host.hold = it }
        act()
        runCurrent()
        sessions.workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B)
        runCurrent()
        answer.complete(Unit)
        runCurrent()
    }

    @Test
    fun aLateAnswerOfOneComputerSaysNothingOnAnother() = runTest(main.dispatcher) {
        val chat = openChat()
        watch()
        val restart = ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat()))

        host.refusal = ConnectorSave.Failed("INTERNAL", "disk full")
        answersAfterASwitch { vm.onEvent(ConnectorEvent.Switch("id-linear", false)) }
        assertNull(vm.toast.value)

        answersAfterASwitch { chat.onComposer(restart) }
        assertEquals(listOf("c1"), host.restarts)
        assertNull(vm.toast.value)

        host.restartResult = RestartResult.Restarted(AgentId("agent-2"), LaunchConnectors.Unread)
        answersAfterASwitch { chat.onComposer(restart) }
        assertEquals(listOf("c1", "c1"), host.restarts)
        assertNull(vm.toast.value)
    }

    @Test
    fun aNoteLeavesWithItsComputer() = runTest(main.dispatcher) {
        host.refusal = ConnectorSave.Failed("INTERNAL", "disk full")
        watch()
        vm.onEvent(ConnectorEvent.Switch("id-linear", false))
        runCurrent()
        assertEquals("Couldn't save. Linear is still on.", vm.toast.value?.text)
        sessions.workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B)
        runCurrent()
        assertNull(vm.toast.value)
    }

    @Test
    fun aSlowSignInOpensNoPageOverAnotherComputerOrAClosedSheet() = runTest(main.dispatcher) {
        val pages = mutableListOf<String>()
        backgroundScope.launch { vm.signInPages.collect { pages += it } }
        watch()
        answersAfterASwitch { vm.onEvent(ConnectorEvent.SignIn("id-linear")) }
        assertEquals(emptyList<String>(), pages)
        assertNull(vm.toast.value)

        sessions.workspace.value = ws
        val answer = CompletableDeferred<Unit>().also { host.hold = it }
        vm.onEvent(ConnectorEvent.SignIn("id-linear"))
        runCurrent()
        place.value = place.value.copy(open = false)
        runCurrent()
        answer.complete(Unit)
        runCurrent()
        assertEquals(emptyList<String>(), pages)
        assertNull(vm.toast.value)
    }

    private fun TestScope.openChat(): ChatViewModel {
        ws.live("c1")
        val chat = ChatViewModel(sessions, InMemoryLastPlaceStore(), compute = main.dispatcher, connectors = vm, mediaLoader = mediaOf(sessions))
        backgroundScope.launch { chat.composer.collect {} }
        chat.show("c1")
        runCurrent()
        return chat
    }

    private fun TestScope.openPage(chat: ChatViewModel) {
        chat.onComposer(ComposerEvent.Assist(AssistEvent.OpenPage(AddPage.Connectors)))
        runCurrent()
    }

    private fun ChatViewModel.connectors() = composer.value.assist.connectors?.chat

    @Test
    fun anOpenChatIsComparedOnlyWhileThePageShows() = runTest(main.dispatcher) {
        val chat = openChat()
        assertEquals(0, host.compared)
        assertNull(chat.connectors())
        openPage(chat)
        assertEquals(1, host.compared)
        assertEquals(ChatConnectorsUi.Current, chat.connectors())
    }

    @Test
    fun aChatWithTheOldListOffersARestartOrSaysWhyNot() = runTest(main.dispatcher) {
        val chat = openChat()
        openPage(chat)
        host.check = RestartCheck.Blocked(RestartBlock.Busy)
        host.chatList.value = ChatConnectorList.Previous
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Blocked("Wait until this reply finishes.")), chat.connectors())

        host.check = RestartCheck.Ready(stopsBackgroundWork = true)
        host.restarting.value = setOf(SessionId("c1"))
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Restarting), chat.connectors())
        host.restarting.value = emptySet()
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true)), chat.connectors())

        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat())))
        runCurrent()
        assertEquals(listOf("c1"), host.restarts)
        assertEquals("Chat restarted", vm.toast.value?.text)
    }

    @Test
    fun aChatOnItsWayToAnotherAccountCannotRestart() = runTest(main.dispatcher) {
        val chat = openChat()
        openPage(chat)
        host.chatList.value = ChatConnectorList.Previous
        ws.movingChats.value = mapOf(SessionId("c1") to AccountId("work"))
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Blocked("This chat is moving to another account.")), chat.connectors())
        ws.movingChats.value = emptyMap()
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = false)), chat.connectors())
    }

    @Test
    fun aChatOnItsWayToAnotherAgentCannotRestart() = runTest(main.dispatcher) {
        val chat = openChat()
        openPage(chat)
        host.chatList.value = ChatConnectorList.Previous
        ws.switchFlow("c1").value = SwitchState.Running(
            SwitchTarget("codex", "Codex"),
            SwitchAttempt(CommandId("1"), CommandId("2"), CommandId("3"), CommandId("4"), TurnId("5")),
            SwitchStep.Spawning,
        )
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Blocked("This chat is moving to another agent.")), chat.connectors())
    }

    @Test
    fun workThatStartedMeanwhileBringsTheQuestionAndTheYesGoesAlong() = runTest(main.dispatcher) {
        val chat = openChat()
        openPage(chat)
        host.chatList.value = ChatConnectorList.Previous
        host.restartResult = RestartResult.StopsWork
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = false)), chat.connectors())

        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat())))
        runCurrent()
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true, asks = true)), chat.connectors())
        assertNull(vm.toast.value)

        host.restartResult = RestartResult.Restarted(AgentId("agent-2"), LaunchConnectors.None)
        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat(mayStopWork = true))))
        runCurrent()
        assertEquals(listOf(false, true), host.mayStop)
        assertEquals("Chat restarted", vm.toast.value?.text)
    }

    @Test
    fun theQuestionOfARestartGoesWithTheAnswerThePageAndTheWork() = runTest(main.dispatcher) {
        val chat = openChat()
        openPage(chat)
        host.chatList.value = ChatConnectorList.Previous
        host.restartResult = RestartResult.StopsWork
        fun refused() {
            chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat())))
            runCurrent()
            assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true, asks = true)), chat.connectors())
        }
        val quiet = ChatConnectorsUi.Previous(RestartUi.Ready())

        refused()
        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.KeepChat)))
        runCurrent()
        assertEquals("Cancel", quiet, chat.connectors())

        refused()
        chat.onComposer(ComposerEvent.Assist(AssistEvent.OpenPage(AddPage.Skills)))
        runCurrent()
        openPage(chat)
        assertEquals("another page", quiet, chat.connectors())

        refused()
        fun works(it: Boolean) {
            host.check = RestartCheck.Ready(stopsBackgroundWork = it)
            ws.chats.value = ws.chats.value.map { row -> if (row.id.value == "c1") row.copy(title = "Work: $it") else row }
            runCurrent()
        }
        works(true)
        assertEquals(ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true, asks = true)), chat.connectors())
        works(false)
        assertEquals("the work ended", quiet, chat.connectors())
    }

    @Test
    fun aRestartWhoseAgentDidNotTakeTheModeSaysSo() = runTest(main.dispatcher) {
        host.restartResult = RestartResult.Restarted(AgentId("agent-2"), LaunchConnectors.None, notice = "Claude Code did not switch to the mode shown.")
        val chat = openChat()
        host.chatList.value = ChatConnectorList.Previous
        runCurrent()

        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat())))
        runCurrent()
        assertEquals("Chat restarted. Claude Code did not switch to the mode shown.", vm.toast.value?.text)
    }

    @Test
    fun aRestartThatLeftTheChatClosedSaysHowToOpenIt() = runTest(main.dispatcher) {
        host.restartResult = RestartResult.Failed(null, "spawn failed", closed = true)
        val chat = openChat()
        chat.onComposer(ComposerEvent.Assist(AssistEvent.Connectors(ConnectorEvent.RestartChat())))
        runCurrent()
        assertEquals("The chat closed and did not open again. Send a message to open it.", vm.toast.value?.text)
    }

    @Test
    fun newChatShowsWhatIsOnAndTheLogosOpenThePage() = runTest(main.dispatcher) {
        val launcher = LauncherViewModel(sessions, compute = main.dispatcher, connectors = vm)
        backgroundScope.launch { launcher.state.collect {} }
        launcher.open("p-web")
        runCurrent()
        assertEquals(listOf("Linear", "GitHub"), launcher.state.value.connectors.map { it.name })

        launcher.onEvent(LauncherEvent.OpenConnectors)
        runCurrent()
        assertEquals(LauncherSheet.Add, launcher.state.value.sheet)
        assertEquals(AddPage.Connectors, launcher.state.value.assist.local.page)
        launcher.onEvent(LauncherEvent.Assist(AssistEvent.Connectors(ConnectorEvent.Switch("id-linear", false))))
        runCurrent()
        assertEquals(listOf("GitHub"), launcher.state.value.connectors.map { it.name })
        assertNull(launcher.state.value.assist.connectors?.chat)
    }

    private fun TestScope.start(launcher: LauncherViewModel, with: LaunchConnectors) {
        ws.newChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null, connectors = with)
        launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("hi")))
        launcher.onEvent(LauncherEvent.Launch)
        runCurrent()
    }

    @Test
    fun aChatThatStartsWithoutAConnectorSaysItOnce() = runTest(main.dispatcher) {
        val launcher = LauncherViewModel(sessions, compute = main.dispatcher, connectors = vm)
        backgroundScope.launch { launcher.state.collect {} }
        launcher.open("p-web")
        runCurrent()
        val skipped = LaunchConnectors(skipped = listOf(SkippedConnector("id-linear", "Linear", ConnectorTransport.Http)))
        start(launcher, skipped)
        val agent = launcher.state.value.picker.agentName
        assertEquals("$agent cannot use Linear, so this chat does not have it.", vm.toast.value?.text)

        vm.toastGone()
        start(launcher, skipped)
        assertNull(vm.toast.value)

        start(launcher, LaunchConnectors.Unread)
        assertEquals("This chat has no connectors: their list could not be read.", vm.toast.value?.text)
    }
}
