package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.mediaOf
import org.junit.Assert.assertSame
import dev.usetroupe.android.feature.projects.shell.SearchFilter
import dev.usetroupe.android.feature.projects.shell.HomeView
import dev.usetroupe.android.feature.projects.shell.DiffStat
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.core.data.domain.OfflineChat
import dev.usetroupe.android.core.data.domain.OfflineChats
import dev.usetroupe.android.core.data.domain.OfflineMessage
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.SwitchMarker
import dev.usetroupe.android.core.data.domain.SwitchAttempt
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.data.domain.HeldBackgroundCommands
import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.hosts.CachedChatUi
import dev.usetroupe.android.feature.hosts.CachedMessageUi
import dev.usetroupe.android.feature.hosts.CachedRole
import dev.usetroupe.android.feature.hosts.ConnectSignInEvent
import dev.usetroupe.android.feature.hosts.OfflineHostChatsEvent
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellSheet
import dev.usetroupe.android.feature.projects.shell.chatMenuItems
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.model.ProjectId
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.yield
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import dev.usetroupe.android.core.data.domain.PromptError
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.transcript.media.replyMediaItem
import dev.usetroupe.android.feature.chat.work.DiffLineType
import dev.usetroupe.android.feature.hosts.DevicePendingEvent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.feature.chat.work.ChangesSource
import dev.usetroupe.android.feature.chat.work.workLine

@OptIn(ExperimentalCoroutinesApi::class)
class ViewModelsTest {
    @get:Rule
    val main = MainDispatcherRule()

    // ---- hosts -----------------------------------------------------------------------------

    @Test
    fun theGateFollowsSavedHostsAndTheAccount() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = null)
        val vm = HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
        assertEquals(Gate.Loading, vm.gate.value)
        hosts.hosts.value = emptyList()
        assertEquals(Gate.SignIn, vm.gate.value)
        hosts.account.value = hosts.account.value.copy(signedIn = true)
        assertEquals(Gate.NoHosts, vm.gate.value)
        hosts.hosts.value = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))
        assertEquals(Gate.Shell, vm.gate.value)
    }

    @Test
    fun opensTheLastHostAtStart() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"), Fixtures.host(Fixtures.HOST_B, "Laptop")))
        HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore(LastPlace(hostId = Fixtures.HOST_B)))
        runCurrent()
        assertEquals(listOf(Fixtures.HOST_B), hosts.opened)
    }

    @Test
    fun signInStartsTheBrowserPollAndResumePollsAtOnce() = runTest(main.dispatcher) {
        val signIn = FakeSignIn()
        val vm = HostsViewModel(FakeHostsPort(), FakeSessions(), signIn, InMemoryLastPlaceStore())
        backgroundScope.launch { vm.signInState.collect {} }
        vm.onSignIn(ConnectSignInEvent.SignIn)
        assertEquals(1, signIn.starts)
        vm.onResume()
        assertEquals(1, signIn.polls)
    }

    @Test
    fun aDeepLinkPairsTheHost() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort()
        val vm = HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        assertFalse(vm.onDeepLink("https://example.com/other"))
        assertTrue(vm.onDeepLink("troupe://pair#pair=ABCD&host=host-a&key=abc"))
        runCurrent()
        assertEquals(listOf("host-a"), hosts.paired.map { it.hostId })
    }

    @Test
    fun pickingAnotherHostOpensIt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"), Fixtures.host(Fixtures.HOST_B, "Laptop")))
        val vm = HostsViewModel(hosts, FakeSessions(ws), FakeSignIn(), InMemoryLastPlaceStore())
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        assertTrue(vm.onPicker(HostPickerEvent.SelectHost(Fixtures.HOST_B)))
        runCurrent()
        assertTrue(Fixtures.HOST_B in hosts.opened)
        assertEquals(listOf(HostsNav.BackToShell), navs)
    }

    @Test
    fun aRetryingHostShowsWhyOnItsRowAndTheLogCopies() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val sessions = FakeSessions(ws, LinkState.Reconnecting(4, detail = "Relay refused (503 computer offline)"))
        val log = mutableListOf<String?>()
        val vm = HostsViewModel(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))),
            sessions,
            FakeSignIn(),
            InMemoryLastPlaceStore(),
            clock = { Fixtures.NOW },
            connectionLog = { hostId ->
                log += hostId
                listOf("12:00:00.000 [$hostId] session#1 open relay wss://connect.example.dev/v1/relay/$hostId/ws")
            },
        )
        backgroundScope.launch { vm.picker.collect {} }
        val copied = mutableListOf<String>()
        backgroundScope.launch { vm.clipboard.collect { copied += it } }
        runCurrent()

        val row = vm.picker.value.hosts.single()
        assertEquals("Relay refused (503 computer offline)", row.statusDetail)

        assertFalse(vm.onPicker(HostPickerEvent.CopyConnectionLog))
        runCurrent()
        assertEquals(listOf<String?>(Fixtures.HOST_A), log)
        val text = copied.single()
        assertTrue(text, text.contains("Computer: Studio (${Fixtures.HOST_A})"))
        assertTrue(text, text.contains("reconnecting, attempt 4: Relay refused (503 computer offline)"))
        assertTrue(text, text.contains("open relay wss://connect.example.dev/v1/relay/${Fixtures.HOST_A}/ws"))
        assertTrue(vm.picker.value.logCopied)
        assertTrue(vm.onPicker(HostPickerEvent.Close))
        runCurrent()
        assertFalse(vm.picker.value.logCopied)
    }

    @Test
    fun aPendingLinkCoversTheShell() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val sessions = FakeSessions(ws, LinkState.Pending("K7Q2"))
        val vm = HostsViewModel(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), sessions, FakeSignIn(), InMemoryLastPlaceStore())
        backgroundScope.launch { vm.cover.collect {} }
        runCurrent()
        assertTrue(vm.cover.value is HostCover.Pending)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(HostCover.None, vm.cover.value)
    }

    @Test
    fun anUnreachableHostListsItsCachedChatsAndOpensOneReadOnly() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val sessions = FakeSessions(ws)
        val cached = object : OfflineChats {
            override fun chats(hostId: String) = flowOf(
                if (hostId == Fixtures.HOST_A) listOf(OfflineChat("chat-1", "Fix the login", "All green.", Fixtures.NOW - 5 * 60_000)) else emptyList(),
            )

            override suspend fun messages(hostId: String, chatId: String) =
                listOf(OfflineMessage(fromUser = true, text = "fix it"), OfflineMessage(fromUser = false, text = "All green."))
        }
        val vm = HostsViewModel(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))),
            sessions,
            FakeSignIn(),
            InMemoryLastPlaceStore(),
            clock = { Fixtures.NOW },
            offlineChats = cached,
        )
        backgroundScope.launch { vm.cover.collect {} }

        sessions.setLink(LinkState.Reconnecting(attempt = 1))
        advanceTimeBy(29_000)
        runCurrent()
        assertEquals("under 30 s the header says it", HostCover.None, vm.cover.value)

        advanceTimeBy(1_001)
        runCurrent()
        val away = (vm.cover.value as HostCover.Offline).state
        assertEquals(OfflineWhy.CantReach(reason = null), away.why)
        val offline = away.chats
        assertFalse(offline.loading)
        assertEquals(listOf(CachedChatUi("chat-1", "Fix the login", "All green.", "5m")), offline.chats)

        vm.onOffline(OfflineHostEvent.Chats(OfflineHostChatsEvent.OpenChat("chat-1")))
        runCurrent()
        val reader = (vm.cover.value as HostCover.Offline).state.chats.reader
        assertEquals("Fix the login", reader?.title)
        assertEquals(
            listOf(CachedMessageUi(CachedRole.User, "fix it"), CachedMessageUi(CachedRole.Agent, "All green.")),
            reader?.messages,
        )

        vm.onOffline(OfflineHostEvent.Chats(OfflineHostChatsEvent.BackToChats))
        runCurrent()
        assertNull((vm.cover.value as HostCover.Offline).state.chats.reader)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(HostCover.None, vm.cover.value)
    }

    // ---- shell -----------------------------------------------------------------------------

    @Test
    fun pickingAProjectSetsWhereANewChatGoesWithoutTouchingTheConnection() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
        val places = InMemoryLastPlaceStore()
        val vm = ShellViewModel(FakeSessions(ws), hosts, places, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        send(vm, ShellEvent.SetFilter(ChatFilter.Project("p-api")))
        assertEquals(listOf(ProjectId("p-api")), ws.selected)
        assertEquals(ChatFilter.Project("p-api"), vm.state.value.filter)
        assertEquals("billing-api", vm.state.value.composerTarget.projectName)
        assertTrue(hosts.opened.isEmpty())
        assertEquals("p-api", places.load().projectId)

        send(vm, ShellEvent.SetFilter(ChatFilter.Quick))
        assertNull("Quick starts a quick chat", vm.state.value.composerTarget.projectId)

        send(vm, ShellEvent.SetFilter(ChatFilter.All))
        assertEquals("All starts in the active project", "billing-api", vm.state.value.composerTarget.projectName)
    }

    /** The page that asks can show Home at once, and its composer is on the right project. */
    @Test
    fun theComposerIsSetToAProjectBeforeItOpens() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val vm = ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        for (target in listOf("p-api", null, "p-web")) {
            val done = launch { vm.composeIn(target) }
            runCurrent()
            assertTrue("$target", done.isCompleted)
            assertEquals(target, vm.state.value.composerTarget.projectId)
        }
        val gone = launch { vm.composeIn("p-gone") }
        runCurrent()
        assertTrue("a project that was removed keeps nobody waiting", gone.isCompleted)
    }

    @Test
    fun anArchivedChatLeavesEveryCount() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(chats = Fixtures.chats.map { if (it.id.value == "c2") it.copy(needsYou = true) else it })
        val vm = shell(ws)
        assertEquals(1, vm.state.value.attentionCount)

        ws.setArchived(SessionId("c2"), true)
        runCurrent()

        assertEquals(0, vm.state.value.attentionCount)
    }

    @Test
    fun theChatOnScreenLeavesTheCountAndTitlesItsTopBar() = runTest(main.dispatcher) {
        val chats = Fixtures.chats.map { if (it.id.value == "c2") it.copy(needsYou = true) else it }
        val vm = shell(FakeWorkspace(chats = chats))
        assertEquals(1, vm.state.value.attentionCount)
        vm.setChatOnScreen("c2")
        runCurrent()
        assertEquals(0, vm.state.value.attentionCount)
        assertEquals("Add dark mode to settings", vm.state.value.title)
        assertEquals("troupe-web", vm.state.value.place)
        assertEquals("Claude Code", vm.state.value.agentName)
        assertEquals("claude-acp", vm.state.value.agentLogo?.templateId)
    }

    @Test
    fun tappingAChatOrAStarterAsksToOpenIt() = runTest(main.dispatcher) {
        val vm = shell(FakeWorkspace())
        val navs = mutableListOf<ShellNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        send(vm, ShellEvent.SelectChat("c2"))
        send(vm, ShellEvent.StartFromStarter("Find a failing test and fix it"))
        send(vm, ShellEvent.OpenSearch)
        send(vm, ShellEvent.SetFilter(ChatFilter.Quick))
        send(vm, ShellEvent.StartFromStarter(""))
        send(vm, ShellEvent.NewTask("p-api"))
        runCurrent()
        assertEquals(
            listOf(
                ShellNav.OpenChat("c2"),
                ShellNav.NewChat("p-web", "Find a failing test and fix it"),
                ShellNav.OpenSearch,
                ShellNav.NewChat(null, ""),
                ShellNav.NewChat("p-api"),
            ),
            navs,
        )
    }

    @Test
    fun searchKeepsItsOwnStateAndStartsOverEachTime() = runTest(main.dispatcher) {
        val chats = Fixtures.chats.map { if (it.id.value == "c3") it.copy(worktreeBranch = "chat/limits", modelName = "Opus 5.6", needsYou = true) else it }
        val vm = shell(FakeWorkspace(chats = chats))
        backgroundScope.launch { vm.search.collect {} }
        val home = vm.state.value
        send(vm, ShellEvent.SetSearch("chat/lim opus"))
        send(vm, ShellEvent.SetSearchFilter(SearchFilter.NeedsYou))
        assertEquals(listOf("c3"), vm.search.value.rows.map { it.id })
        assertSame("typing does not lay out Home again", home, vm.state.value)
        send(vm, ShellEvent.OpenSearch)
        assertEquals("" to null, vm.search.value.query to vm.search.value.filter)
        assertEquals(chats.size, vm.search.value.rows.size)
    }

    @Test
    fun aSecondSearchStartsEmptyHoweverLongTheFirstOneWasLeft() = runTest(main.dispatcher) {
        val vm = shell(FakeWorkspace())
        val page = backgroundScope.launch { vm.search.collect {} }
        send(vm, ShellEvent.OpenSearch)
        send(vm, ShellEvent.SetSearch("webhook"))
        assertEquals(listOf("c3"), vm.search.value.rows.map { it.id })
        page.cancel()
        advanceTimeBy(6_000)
        runCurrent()
        assertEquals("the page that comes back has its words", "webhook", vm.search.value.query)
        send(vm, ShellEvent.OpenSearch)
        assertEquals("" to emptyList<String>(), vm.search.value.query to vm.search.value.rows.map { it.id })
        backgroundScope.launch { vm.search.collect {} }
        runCurrent()
        assertEquals("" to Fixtures.chats.size, vm.search.value.query to vm.search.value.rows.size)
    }

    @Test
    fun aChatOfAnArchivedProjectHasNoFilesOrTerminalToOpen() = runTest(main.dispatcher) {
        val projects = Fixtures.projects.copy(projects = Fixtures.projects.projects.map { if (it.id.value == "p-api") it.copy(archived = true) else it })
        val ws = FakeWorkspace(projects = projects)
        val vm = shell(ws)
        val seen = mutableListOf<ShellNav>()
        backgroundScope.launch { vm.nav.collect { seen += it } }
        vm.setChatOnScreen("c3")
        runCurrent()
        send(vm, ShellEvent.OpenChatMenu())
        assertFalse("Open files" in vm.rows())
        send(vm, ShellEvent.OpenFiles)
        send(vm, ShellEvent.OpenTerminalHere)
        assertEquals(emptyList<ShellNav>(), seen)
        assertEquals("p-web", vm.state.value.project?.id)
    }

    @Test
    fun onlyAChatOfAProjectInUseOffersOpenInGit() = runTest(main.dispatcher) {
        val projects = Fixtures.projects.copy(projects = Fixtures.projects.projects.map { if (it.id.value == "p-api") it.copy(archived = true) else it })
        val ws = FakeWorkspace(projects = projects)
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        val offered = listOf("c1", "c3", "c4").map { id ->
            vm.show(id)
            runCurrent()
            vm.work.value.canOpenGit
        }
        assertEquals("in use, archived, quick", listOf(true, false, false), offered)
    }

    @Test
    fun aViewOnlyPhoneHasNoProjectActions() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws, FakeSessions(ws, LinkState.Connected(write = false)))
        send(vm, ShellEvent.OpenScope())
        send(vm, ShellEvent.OpenProjectActions("p-api"))
        assertEquals(ShellSheet.Scope(), vm.state.value.sheet)
    }

    @Test
    fun theAppGoesOnInTheProjectOfTheChatBeforeItsFilesOrATerminalOpen() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        val seen = mutableListOf<Pair<ShellNav, String?>>()
        backgroundScope.launch { vm.nav.collect { seen += it to vm.state.value.project?.id } }
        vm.setChatOnScreen("c3")
        send(vm, ShellEvent.OpenFiles)
        runCurrent()
        assertEquals(listOf<Pair<ShellNav, String?>>(ShellNav.OpenFiles to "p-api"), seen)
        assertEquals("All chats stays all chats", ChatFilter.All, vm.state.value.filter)
        assertEquals("billing-api", vm.state.value.composerTarget.projectName)
    }

    @Test
    fun theSheetReadsTheChangesOfEachProjectOnlyWhileItShows() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val folder = Fixtures.projects.projects.first { it.id.value == "p-web" }.path!!
        val vm = shell(ws)
        assertTrue(ws.changes.isEmpty())
        val sheet = backgroundScope.launch { vm.projectChanges.collect {} }
        runCurrent()
        val changes = ws.changes.getValue(folder)
        changes.value = GitDiffStat(added = 214, removed = 38, files = emptyMap(), root = folder)
        runCurrent()
        assertEquals(mapOf("p-web" to DiffStat(214, 38)), vm.projectChanges.value)
        changes.value = GitDiffStat(added = 0, removed = 0, files = emptyMap(), root = folder)
        runCurrent()
        assertTrue(vm.projectChanges.value.isEmpty())
        sheet.cancel()
        runCurrent()
        assertEquals(0, changes.subscriptionCount.value)
    }

    @Test
    fun theViewOfHomeIsRemembered() = runTest(main.dispatcher) {
        val places = InMemoryLastPlaceStore()
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
        val vm = ShellViewModel(FakeSessions(FakeWorkspace()), hosts, places, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        send(vm, ShellEvent.SetHomeView(HomeView.ByProject))
        runCurrent()
        val again = ShellViewModel(FakeSessions(FakeWorkspace()), hosts, places, clock = { Fixtures.NOW })
        backgroundScope.launch { again.state.collect {} }
        runCurrent()
        assertEquals(HomeView.ByProject, again.state.value.homeView)
    }

    @Test
    fun renamingAProjectAsksTheComputerAndSaysWhenItDidNot() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        suspend fun rename(to: String) {
            send(vm, ShellEvent.OpenScope())
            send(vm, ShellEvent.OpenProjectActions("p-web"))
            send(vm, ShellEvent.StartRenameProject)
            send(vm, ShellEvent.ChangeRenameDraft(to))
            send(vm, ShellEvent.CommitRenameProject)
        }
        rename(" web ")
        assertEquals(listOf("p-web" to "web"), ws.projectRenames)
        assertNull(vm.state.value.sheet)
        assertNull(vm.state.value.toast)
        ws.projectRenameResult = RenameProjectResult.Failed(null)
        rename("site")
        assertEquals(ShellViewModel.PROJECT_RENAME_FAILED, vm.state.value.toast?.message)
    }

    @Test
    fun renamingAChatStoresTheTitleAndClosesTheSheet() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        send(vm, ShellEvent.OpenChatMenu("c2"))
        assertEquals(listOf("Pin", "Rename", "Open files", "Open terminal here", "Archive", "More", "Delete chat"), vm.rows())
        send(vm, ShellEvent.StartRenameChat)
        send(vm, ShellEvent.ChangeRenameDraft("  Dark mode everywhere "))
        send(vm, ShellEvent.CommitRenameChat)
        runCurrent()
        assertEquals(listOf("c2" to "  Dark mode everywhere "), ws.renames)
        assertNull(vm.state.value.sheet)
        assertNull(vm.state.value.toast)
    }

    @Test
    fun aBlankRenameStoresNothing() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        send(vm, ShellEvent.OpenChatMenu("c2"))
        send(vm, ShellEvent.StartRenameChat)
        send(vm, ShellEvent.ChangeRenameDraft("   "))
        send(vm, ShellEvent.CommitRenameChat)
        runCurrent()
        assertTrue(ws.renames.isEmpty())
        assertNull(vm.state.value.sheet)
    }

    @Test
    fun closingTheSheetMidEditCommitsLikeABlur() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        send(vm, ShellEvent.OpenChatMenu("c2"))
        send(vm, ShellEvent.StartRenameChat)
        send(vm, ShellEvent.ChangeRenameDraft("Settings polish"))
        send(vm, ShellEvent.CloseSheet)
        runCurrent()
        assertEquals(listOf("c2" to "Settings polish"), ws.renames)
    }

    @Test
    fun aRefusedRenameShowsTheToast() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { renameResult = RenameResult.Failed("not_found", "persisted session not found") }
        val vm = shell(ws)
        rename(vm, "c2", "Nope")
        assertEquals(ShellViewModel.RENAME_FAILED, vm.state.value.toast?.message)
        assertTrue(vm.state.value.toast?.error == true)
        send(vm, ShellEvent.DismissToast)
        assertNull(vm.state.value.toast)
    }

    @Test
    fun aRenameWithNoConnectionFailsAtOnce() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val sessions = FakeSessions(ws, LinkState.Reconnecting(attempt = 2))
        val vm = shell(ws, sessions)
        assertTrue("the row stays offline", vm.state.value.chats.first { it.id == "c2" }.canRename)
        rename(vm, "c2", "Offline title")
        assertTrue(ws.renames.isEmpty())
        assertEquals(ShellViewModel.RENAME_FAILED, vm.state.value.toast?.message)
    }

    @Test
    fun deletingTheChatOnScreenLeavesItAndDropsTheRow() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val place = InMemoryLastPlaceStore(LastPlace(hostId = Fixtures.HOST_A, chatId = "c2"))
        val vm = shell(ws, place = place)
        val navs = mutableListOf<ShellNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.setChatOnScreen("c2")
        send(vm, ShellEvent.OpenChatMenu("c2"))
        send(vm, ShellEvent.RequestDeleteChat("c2"))
        assertEquals("Delete “Add dark mode to settings”?", vm.state.value.confirm?.title)
        send(vm, ShellEvent.ConfirmDeleteChat)
        runCurrent()
        assertEquals(listOf("c2"), ws.deletes)
        assertEquals(listOf<ShellNav>(ShellNav.CloseChat), navs)
        assertNull(vm.state.value.confirm)
        assertFalse(vm.state.value.chats.any { it.id == "c2" })
        assertNull(place.load().chatId)
    }

    @Test
    fun aChatThatSwitchedAgentsIsOneRowForEverySessionInIt() = runTest(main.dispatcher) {
        val chats = Fixtures.chats.map { if (it.id.value == "c2") it.copy(chainIds = listOf(SessionId("c0"), SessionId("c2"))) else it }
        val ws = FakeWorkspace(chats = chats)
        val vm = shell(ws)
        val navs = mutableListOf<ShellNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.setChatOnScreen("c0")
        runCurrent()
        assertEquals("the earlier session titles the bar as its row", "Add dark mode to settings", vm.state.value.title)
        send(vm, ShellEvent.RequestDeleteChat("c2"))
        send(vm, ShellEvent.ConfirmDeleteChat)
        runCurrent()
        assertEquals("newest first, then the session it continued", listOf("c2", "c0"), ws.deletes)
        assertEquals(listOf<ShellNav>(ShellNav.CloseChat), navs)
    }

    @Test
    fun aRefusedDeleteKeepsTheRowAndShowsTheToast() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { deleteResult = DeleteResult.Failed("SESSION_DELETE_FAILED", "failed") }
        val vm = shell(ws)
        send(vm, ShellEvent.RequestDeleteChat("c2"))
        send(vm, ShellEvent.CancelDeleteChat)
        assertTrue(ws.deletes.isEmpty())
        send(vm, ShellEvent.RequestDeleteChat("c2"))
        send(vm, ShellEvent.ConfirmDeleteChat)
        runCurrent()
        assertEquals(listOf("c2"), ws.deletes)
        assertTrue(vm.state.value.chats.any { it.id == "c2" })
        assertEquals(ShellViewModel.DELETE_FAILED, vm.state.value.toast?.message)
    }

    @Test
    fun closingAChatEndsItsSessionAndLeavesTheScreen() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val place = InMemoryLastPlaceStore(LastPlace(hostId = Fixtures.HOST_A, chatId = "c1"))
        val vm = shell(ws, place = place)
        val navs = mutableListOf<ShellNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.setChatOnScreen("c1")
        runCurrent()
        send(vm, ShellEvent.OpenChatMenu())
        send(vm, ShellEvent.MoreOfChatMenu)
        assertTrue("Close chat" in vm.rows())
        send(vm, ShellEvent.CloseChat)
        runCurrent()
        assertEquals(listOf("c1"), ws.closes)
        assertEquals("Chat closed", vm.state.value.toast?.message)
        assertEquals(listOf<ShellNav>(ShellNav.CloseChat), navs)
        assertNull(place.load().chatId)
    }

    @Test
    fun aViewOnlyDeviceGetsNoRenameOrDelete() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws, FakeSessions(ws, LinkState.Connected(write = false)))
        assertTrue(vm.state.value.chats.none { it.canRename || it.canDelete })
        send(vm, ShellEvent.OpenChatMenu("c2"))
        assertEquals(listOf("Open files", "Open terminal here", "More"), vm.rows())
        vm.setChatOnScreen("c2")
        send(vm, ShellEvent.CloseChat)
        runCurrent()
        assertTrue("a view-only close sends nothing", ws.closes.isEmpty())
    }

    @Test
    fun anOlderChatCanBeDeletedButNotRenamed() = runTest(main.dispatcher) {
        val older = Fixtures.chat("c9", "Imported long ago", project = null).copy(quick = false, legacy = true)
        val ws = FakeWorkspace(chats = Fixtures.chats + older)
        val vm = shell(ws)
        val row = vm.state.value.chats.first { it.id == "c9" }
        assertFalse(row.canRename)
        assertTrue(row.canDelete)
    }

    @Test
    fun anAnswerOfTheComputerBeforeIsNotSaidOnTheNextOne() = runTest(main.dispatcher) {
        val gate = CompletableDeferred<Unit>()
        val studio = FakeWorkspace().apply {
            projectRenameResult = RenameProjectResult.Failed("project not found")
            projectRenameGate = gate
        }
        val laptop = FakeWorkspace(hostId = Fixtures.HOST_B)
        val sessions = FakeSessions(studio)
        val vm = shell(studio, sessions)
        send(vm, ShellEvent.OpenScope())
        send(vm, ShellEvent.OpenProjectActions("p-web"))
        send(vm, ShellEvent.StartRenameProject)
        send(vm, ShellEvent.ChangeRenameDraft("web"))
        send(vm, ShellEvent.CommitRenameProject)
        send(vm, ShellEvent.OpenScope())
        send(vm, ShellEvent.OpenProjectActions("p-web"))

        sessions.links.value = sessions.links.value + (laptop.hostId to LinkState.Connected(write = true))
        sessions.activeHostId.value = laptop.hostId
        sessions.workspace.value = laptop
        runCurrent()
        assertNull("a sheet about the other computer's project closes", vm.state.value.sheet)
        gate.complete(Unit)
        runCurrent()
        assertEquals(listOf("p-web" to "web"), studio.projectRenames)
        assertNull(vm.state.value.toast)
    }

    @Test
    fun settingTheDefaultProjectToastsTheOutcome() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(ws)
        send(vm, ShellEvent.SetProjectDefault("p-api"))
        runCurrent()
        assertEquals(listOf("p-api"), ws.defaults)
        assertEquals("\"billing-api\" is now the default project", vm.state.value.toast?.message)
        assertFalse(vm.state.value.toast?.error == true)

        ws.defaultResult = SetDefaultResult.Failed("not_found", "project not found")
        send(vm, ShellEvent.SetProjectDefault("p-api"))
        runCurrent()
        assertEquals("Could not set the default project: project not found", vm.state.value.toast?.message)
        assertTrue(vm.state.value.toast?.error == true)
    }

    private fun TestScope.shell(
        ws: FakeWorkspace,
        sessions: FakeSessions = FakeSessions(ws),
        place: InMemoryLastPlaceStore = InMemoryLastPlaceStore(),
    ): ShellViewModel {
        val vm = ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), place, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        return vm
    }

    private fun ShellViewModel.rows() = chatMenuItems(state.value.sheet as ShellSheet.ChatMenu, state.value).map { it.label }

    private suspend fun TestScope.rename(vm: ShellViewModel, chatId: String, title: String) {
        send(vm, ShellEvent.OpenChatMenu(chatId))
        send(vm, ShellEvent.StartRenameChat)
        send(vm, ShellEvent.ChangeRenameDraft(title))
        send(vm, ShellEvent.CommitRenameChat)
    }

    /** One tap, then the state settles before the next (frames apart on a phone). */
    private suspend fun TestScope.send(vm: ShellViewModel, event: ShellEvent) {
        vm.onEvent(event)
        runCurrent()
        yield()
    }

    // ---- chat ------------------------------------------------------------------------------

    @Test
    fun aChatThatHasItsMessagesIsReadyBeforeItsPageSlidesIn() = runTest(main.dispatcher) {
        val vm = ChatViewModel(FakeSessions(FakeWorkspace()), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        vm.showBeforePage("c1")
        assertEquals("c1", vm.transcript.value.chatId)
        assertEquals(ChatPhase.Ready, vm.transcript.value.phase)
        assertTrue(vm.transcript.value.rows.isNotEmpty())
    }

    @Test
    fun aChatShowsItsTranscriptAndSendsToItsAgent() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val sessions = FakeSessions(ws)
        val places = InMemoryLastPlaceStore()
        val vm = ChatViewModel(sessions, places, compute = main.dispatcher, mediaLoader = mediaOf(sessions))
        backgroundScope.launch { vm.transcript.collect {} }
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        assertEquals(ChatPhase.Ready, vm.transcript.value.phase)
        assertTrue(vm.transcript.value.rows.isNotEmpty())
        assertEquals("c1", places.load().chatId)
        assertEquals(listOf(Fixtures.HOST_A to listOf(dev.usetroupe.android.core.model.SessionId("c1"))), sessions.visible)

        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Run it again")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals(listOf(Triple("c1", dev.usetroupe.android.core.model.AgentId("agent-1"), "Run it again")), ws.submitted)
        assertEquals("", vm.composer.value.draft.text)

        vm.onComposer(ComposerEvent.Stop)
        runCurrent()
        assertEquals(listOf("c1"), ws.stops)
    }

    @Test
    fun oneTranscriptUpdateIsProjectedOnceForTheTranscriptAndTheWorkChrome() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val projected = mutableListOf<TranscriptModel>()
        val vm = ChatViewModel(
            FakeSessions(ws),
            InMemoryLastPlaceStore(),
            compute = main.dispatcher,
            project = { model -> projected += model; WorkMapping.project(model) },
            mediaLoader = mediaOf(),
        )
        backgroundScope.launch { vm.transcript.collect {} }
        backgroundScope.launch { vm.work.collect {} }
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        assertEquals(1, projected.size)
        assertTrue(vm.transcript.value.rows.isNotEmpty())

        // A live event: one new model, one projection shared by both screens.
        val model = ws.transcriptOf("c1")
        model.value = model.value.copy(items = model.value.items + TranscriptItem.AssistantText("m-live", 99, "m-live", "more", streaming = false))
        runCurrent()
        assertEquals(2, projected.size)
        assertTrue(vm.transcript.value.rows.any { it.key == "m-live" })

        // Neither the chat list nor the draft changes the model: nothing is projected again.
        ws.chats.value = ws.chats.value.map { if (it.id.value == "c2") it.copy(title = "Renamed elsewhere") else it }
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("typing")))
        runCurrent()
        assertEquals(2, projected.size)
    }

    @Test
    fun aSwitchThatLandsOnScreenMovesToTheNewSessionKeepingTheDraft() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val places = InMemoryLastPlaceStore()
        val vm = ChatViewModel(FakeSessions(ws), places, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.transcript.collect {} }
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c2")
        runCurrent()
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("half typed")))
        val marker = SwitchMarker("switch:seq-9", 9, "claude-acp", "codex-acp", SessionId("c9"), "summary")
        ws.transcriptOf("c2").update { it.copy(switches = listOf(marker)) }
        runCurrent()
        assertEquals("the marker alone does not move: the list has not linked c9 back", "c2", places.load().chatId)
        val c2 = ws.chats.value.first { it.id.value == "c2" }
        ws.chats.value = ws.chats.value.filterNot { it == c2 } +
            c2.copy(id = SessionId("c9"), chainIds = listOf(SessionId("c2"), SessionId("c9")))
        runCurrent()
        assertEquals("c9", places.load().chatId)
        assertEquals("half typed", vm.composer.value.draft.text)
    }

    @Test
    fun sendingToAStoppedChatReopensItFirst() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c2")
        runCurrent()
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep going")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals("agent-reopened", ws.submitted.single().second.value)
    }

    @Test
    fun aPermissionAnswerGoesToTheHost() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "allow-once"))
        runCurrent()
        assertEquals(listOf("req-1" to "allow-once"), ws.answers)
    }

    @Test
    fun theChatHeaderSaysADropAfterASecondAndOfflineAfter30() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val vm = ChatViewModel(sessions, InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf(sessions))
        backgroundScope.launch { vm.status.collect {} }
        runCurrent()
        sessions.setLink(LinkState.Reconnecting(1))
        advanceTimeBy(900)
        assertNull(vm.status.value)
        advanceTimeBy(200)
        assertEquals(ChatHeaderStatus.Reconnecting, vm.status.value)
        advanceTimeBy(29_000)
        assertEquals(ChatHeaderStatus.Offline, vm.status.value)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertNull(vm.status.value)
    }

    @Test
    fun aViewOnlyConnectionLocksTheComposer() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = ChatViewModel(FakeSessions(ws, LinkState.Connected(write = false)), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        assertFalse(vm.composer.value.enabled)
        // c1 is busy, but a viewer cannot stop it.
        assertFalse(vm.composer.value.busy)
    }

    private fun runningSubagentChat(): FakeWorkspace {
        val settled = WorkFixtures.transcript()
        val running = settled.copy(
            items = settled.items.map { item ->
                if (item is TranscriptItem.ToolCall && item.toolCallId == WorkFixtures.DISPATCH) {
                    item.copy(status = ToolCallStatus.InProgress, meta = WorkFixtures.subagentMeta(activity = "running", reason = null, endedAt = null))
                } else {
                    item
                }
            },
        )
        // No repository: the Changes list falls back to the files this chat's calls changed.
        return FakeWorkspace(files = FakeWorkspaceApi(isRepo = false)).apply {
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, running)
        }
    }

    @Test
    fun theWorkSurfaceStopsASubagentOnTheHostAndMarksAnOpenedDiffSeen() = runTest(main.dispatcher) {
        val ws = runningSubagentChat()
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        val work = vm.work.value
        assertTrue("its turn is over", work.plan.isEmpty())
        assertEquals(1, work.workLine()?.subagents)
        val row = work.subagents.single()
        assertEquals(SubagentStatus.Running, row.status)
        assertTrue(row.canStop)

        vm.onWork(WorkEvent.StopSubagent(WorkFixtures.DISPATCH))
        runCurrent()
        assertEquals(listOf(Triple(WorkFixtures.CHAT, "agent-1", WorkFixtures.SUBAGENT_ID)), ws.subagentStops)
        assertTrue(vm.work.value.subagents.single().stopping)
        // The agent never confirmed: the button frees itself again.
        advanceTimeBy(ChatViewModel.STOP_CONFIRM_TIMEOUT_MS + 1)
        assertFalse(vm.work.value.subagents.single().stopping)

        val file = vm.work.value.changes.files.first()
        assertTrue(file.unseen)
        vm.onWork(WorkEvent.OpenChangedFile(file.path))
        runCurrent()
        val after = vm.work.value.changes.files
        assertFalse("an opened diff loses its blue dot", after.first { it.path == file.path }.unseen)
        assertTrue("the others keep theirs", after.filter { it.path != file.path }.all { it.unseen })
    }

    @Test
    fun aViewerCannotStopASubagent() = runTest(main.dispatcher) {
        val ws = runningSubagentChat()
        val vm = ChatViewModel(FakeSessions(ws, LinkState.Connected(write = false)), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        assertFalse(vm.work.value.subagents.single().canStop)
        assertFalse("a viewer cannot reply, so a failed step offers no actions", vm.work.value.canReply)
    }

    @Test
    fun aFailedStepRetriesTheTurnOrAsksTheAgentToFixIt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live(WorkFixtures.CHAT); transcript(WorkFixtures.CHAT, WorkFixtures.transcript()) }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        val prompt = (WorkFixtures.transcript().items.last { it is TranscriptItem.UserMessage } as TranscriptItem.UserMessage).text

        vm.onWork(WorkEvent.RetryTurn)
        runCurrent()
        vm.onWork(WorkEvent.AskToFix("This step failed: Ran bun run lint."))
        runCurrent()
        assertEquals(listOf(prompt, "This step failed: Ran bun run lint."), ws.submitted.map { it.third })

        // A subagent's screen never sends for its parent.
        vm.onWork(WorkEvent.RetryTurn, subagentId = WorkFixtures.DISPATCH)
        runCurrent()
        assertEquals(2, ws.submitted.size)
    }

    @Test
    fun backgroundCommandsComeFromTheLiveAgentsNewestList() = runTest(main.dispatcher) {
        val agent = dev.usetroupe.android.core.model.AgentId("agent-1")
        fun command(id: String, state: BackgroundCommandState) = BackgroundCommand(id, id, "bun run $id", Fixtures.NOW - 60_000, state)
        val snapshot = HeldBackgroundCommands(agent, 3, listOf(command("dev", BackgroundCommandState.Running)))
        val ws = FakeWorkspace().apply {
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript())
            background[WorkFixtures.CHAT] = snapshot
        }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        assertEquals(listOf("dev"), vm.work.value.background.map { it.command.toolCallId })
        assertEquals("1 command running", vm.work.value.workLine()?.text)

        // A newer live event from the same agent replaces the snapshot; an older one does not.
        val live = HeldBackgroundCommands(agent, 4, listOf(command("dev", BackgroundCommandState.Ended)))
        ws.transcriptOf(WorkFixtures.CHAT).value = WorkFixtures.transcript().copy(backgroundCommands = live)
        runCurrent()
        assertEquals(BackgroundCommandState.Ended, vm.work.value.background.single().command.state)
        ws.transcriptOf(WorkFixtures.CHAT).value = WorkFixtures.transcript().copy(backgroundCommands = live.copy(revision = 2))
        runCurrent()
        assertEquals(BackgroundCommandState.Running, vm.work.value.background.single().command.state)

        // Another agent's list is not this chat's.
        ws.transcriptOf(WorkFixtures.CHAT).value = WorkFixtures.transcript().copy(
            backgroundCommands = HeldBackgroundCommands(dev.usetroupe.android.core.model.AgentId("agent-2"), 9, emptyList()),
        )
        runCurrent()
        assertEquals(listOf("dev"), vm.work.value.background.map { it.command.toolCallId })
    }

    // ---- Changes from git (C3) ---------------------------------------------------------------

    private fun gitChat(): Pair<FakeWorkspace, FakeWorkspaceApi> {
        val settings = WorkFixtures.SETTINGS.removePrefix(WorkFixtures.CWD + "/")
        val api = FakeWorkspaceApi(files = mapOf(settings to "old", "README.md" to "# Alpha"))
        api.disk[settings] = "new\nlines"
        // Someone else's edit in the same checkout: git lists it, this chat never touched it.
        api.disk["README.md"] = "# Beta"
        val ws = FakeWorkspace(files = api).apply { live(WorkFixtures.CHAT); transcript(WorkFixtures.CHAT, WorkFixtures.transcript()) }
        return ws to api
    }

    @Test
    fun theChangesListIsGitsUncommittedFilesThatThisChatTouched() = runTest(main.dispatcher) {
        val (ws, _) = gitChat()
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        advanceTimeBy(ChatGitSource.REFRESH_DEBOUNCE_MS + 1)
        runCurrent()
        val changes = vm.work.value.changes
        assertEquals(ChangesSource.Git, changes.source)
        assertEquals(listOf(WorkFixtures.SETTINGS), changes.files.map { it.path })
        assertEquals("the line counts are git's, not the summed history", 2 to 1, changes.added to changes.removed)
        assertTrue(changes.canDiscard)
    }

    @Test
    fun discardAllRevertsEachListedFileInTheRepositoryRoot() = runTest(main.dispatcher) {
        val (ws, api) = gitChat()
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        advanceTimeBy(ChatGitSource.REFRESH_DEBOUNCE_MS + 1)
        runCurrent()

        vm.onWork(WorkEvent.DiscardAll, subagentId = WorkFixtures.DISPATCH)
        runCurrent()
        assertTrue("a subagent's screen never discards", api.discarded.isEmpty())

        vm.onWork(WorkEvent.DiscardAll)
        runCurrent()
        assertEquals(listOf(WorkFixtures.CWD to WorkFixtures.SETTINGS.removePrefix(WorkFixtures.CWD + "/")), api.discarded)
        assertFalse(vm.work.value.changes.discarding)
    }

    // ---- taps that used to do nothing (U01) --------------------------------------------------

    @Test
    fun aChangedFileRowOpensItsDiff() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(files = FakeWorkspaceApi(isRepo = false)).apply { live(WorkFixtures.CHAT); transcript(WorkFixtures.CHAT, WorkFixtures.transcript()) }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        val navs = mutableListOf<ChatNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        val row = vm.work.value.changes.files.first()
        assertEquals(WorkFixtures.SETTINGS, row.path)

        vm.onWork(WorkEvent.OpenChangedFile(row.path))
        runCurrent()
        assertEquals(listOf<ChatNav>(ChatNav.OpenDiff(WorkFixtures.CHAT, WorkFixtures.SETTINGS, null)), navs)

        val diff = vm.diff(WorkFixtures.SETTINGS, null).first()!!
        assertEquals(1, diff.edits.size)
        assertTrue(diff.edits.single().flatMap { it.lines }.any { it.type == DiffLineType.Added && "useThemeChoice" in it.text })
        assertEquals(1 to 2, diff.position to diff.total)
        assertEquals(WorkFixtures.THEME_CHOICE, diff.next)
        assertNull(diff.previous)
    }

    @Test
    fun aSubagentRowOpensTheSubagentAsAChat() = runTest(main.dispatcher) {
        val child = TranscriptItem.ToolCall(
            key = "tool:sub-read",
            seq = 11,
            toolCallId = "sub-read",
            title = "Read tokens.css",
            kind = ToolKind.Read,
            status = ToolCallStatus.Completed,
            meta = buildJsonObject { putJsonObject("claudeCode") { put("parentToolUseId", WorkFixtures.DISPATCH) } },
        )
        val ws = FakeWorkspace().apply {
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript().let { it.copy(items = it.items + child) })
        }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        val navs = mutableListOf<ChatNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        backgroundScope.launch { vm.work.collect {} }
        vm.show(WorkFixtures.CHAT)
        runCurrent()

        vm.onWork(WorkEvent.OpenSubagent(WorkFixtures.DISPATCH, listOf(WorkFixtures.DISPATCH)))
        runCurrent()
        assertEquals(listOf<ChatNav>(ChatNav.OpenSubagent(WorkFixtures.CHAT, WorkFixtures.DISPATCH)), navs)

        val screen = vm.subagent(WorkFixtures.DISPATCH).first()
        assertEquals("Check theme contrast", screen.title)
        assertEquals("Add dark mode to settings", screen.parentTitle)
        assertEquals(ChatPhase.Ready, screen.transcript.phase)
        assertFalse(screen.transcript.editEnabled)
        val rows = screen.transcript.rows
        assertTrue(rows.first() is TranscriptRow.User)
        assertTrue(rows.any { it is TranscriptRow.AgentWork })
        assertTrue(rows.any { it is TranscriptRow.Assistant && "Checked 14 colour tokens" in it.markdown })
        // The parent's own reply and plan are not the subagent's.
        assertFalse(rows.any { it is TranscriptRow.Assistant && "Dark mode" in it.markdown })
        assertTrue(screen.work.plan.isEmpty())
        // Only two things differ from the main chat: the subtitle and "From <agent>".
        assertEquals("Claude Code", (rows.first() as TranscriptRow.User).from)
        assertFalse("a subagent's screen cannot send", screen.work.canReply)

        // A changed file opened from the subagent's screen lists the subagent's files.
        vm.onWork(WorkEvent.OpenChangedFile("/x"), subagentId = WorkFixtures.DISPATCH)
        runCurrent()
        assertEquals(ChatNav.OpenDiff(WorkFixtures.CHAT, "/x", WorkFixtures.DISPATCH), navs.last())
    }

    @Test
    fun aSubagentTheChatNoLongerHoldsSaysSo() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live(WorkFixtures.CHAT); transcript(WorkFixtures.CHAT, WorkFixtures.transcript()) }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        vm.show(WorkFixtures.CHAT)
        runCurrent()
        val screen = vm.subagent("gone").first()
        assertEquals(ChatPhase.RestoreFailed(ChatViewModel.SUBAGENT_GONE), screen.transcript.phase)
    }

    @Test
    fun theLightboxSavesAndSharesThroughTheApp() = runTest(main.dispatcher) {
        val vm = ChatViewModel(FakeSessions(FakeWorkspace()), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        val navs = mutableListOf<ChatNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        val image = replyMediaItem("https://example.com/a.png", "footer")
        vm.onTranscript(TranscriptEvent.SaveMedia(image))
        vm.onTranscript(TranscriptEvent.ShareMedia(image))
        runCurrent()
        assertEquals(listOf(ChatNav.SaveMedia(image), ChatNav.ShareMedia(image)), navs)
    }

    @Test
    fun steerPutsThePromptFirstAndStopsTheTurn() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        val prompt = ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>
        prompt.value = PromptState(running = true, queued = listOf(QueuedPrompt("q1", "first", 1), QueuedPrompt("q2", "second", 2)))
        runCurrent()
        assertTrue(vm.composer.value.busy)

        vm.onComposer(ComposerEvent.MoveQueued("q1", 1))
        runCurrent()
        assertEquals(listOf("q2", "q1"), prompt.value.queued.map { it.id })

        vm.onComposer(ComposerEvent.SendQueuedNow("q1"))
        runCurrent()
        assertEquals(listOf("q1", "q2"), prompt.value.queued.map { it.id })
        assertEquals(listOf("c1"), ws.stops)
        assertTrue(ws.submitted.isEmpty())
    }

    @Test
    fun turnErrorDetailsStayOpenOnceToggled() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        val prompt = ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>
        prompt.value = PromptState(lastError = PromptError("rate_limited", "Slow down"))
        runCurrent()
        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertFalse(notice.detailsOpen)

        vm.onComposer(ComposerEvent.ToggleErrorDetails)
        runCurrent()
        assertTrue((vm.composer.value.notice as ComposerNotice.TurnError).detailsOpen)

        prompt.value = PromptState(lastError = PromptError("internal", "It broke"))
        runCurrent()
        assertFalse("another failure starts closed", (vm.composer.value.notice as ComposerNotice.TurnError).detailsOpen)
    }

    @Test
    fun aRefusedMessageThatWaitsInTheQueueIsNotSentAgain() {
        val refused = PromptState(lastError = PromptError(null, "Codex did not switch to the mode you picked.", queued = true))
        val notice = ChatMapping.notice(null, refused) as ComposerNotice.TurnError
        assertEquals("The message was not sent.", notice.title)
        assertEquals("Codex did not switch to the mode you picked.", notice.message)
        assertFalse("Try again would send the message before it a second time", notice.canRetry)
    }

    @Test
    fun anOpenChatListsEveryAgentOnTheHost() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        assertEquals(listOf(Fixtures.claude.configId, Fixtures.codex.configId), vm.composer.value.picker.agents.map { it.id })
        assertEquals(Fixtures.claude.configId, vm.composer.value.picker.agentId)
    }

    private fun TestScope.switchingChat(ws: FakeWorkspace): Pair<ChatViewModel, MutableList<ChatNav>> {
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        val navs = mutableListOf<ChatNav>()
        backgroundScope.launch { vm.composer.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.show("c2")
        runCurrent()
        return vm to navs
    }

    private fun ChatViewModel.pick(agentId: String) {
        onComposer(ComposerEvent.Picker(ModelPickerEvent.Open))
        onComposer(ComposerEvent.Picker(ModelPickerEvent.PickAgent(agentId)))
    }

    @Test
    fun pickingAnotherAgentArmsThePillForTheNextMessage() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.codex, Fixtures.gemini))
        val (vm, _) = switchingChat(ws)

        vm.pick(Fixtures.codex.configId)
        runCurrent()
        assertEquals("an agent that is not installed only browses", SwitchState.Idle, ws.switchFlow("c2").value)

        vm.pick(Fixtures.gemini.configId)
        runCurrent()
        val composer = vm.composer.value
        assertEquals("→ Gemini CLI", composer.picker.label)
        assertEquals(ChatViewModel.ARMED_HINT, composer.picker.note)
        assertEquals("the armed agent answers next", "Gemini CLI", composer.agentName)
        assertTrue("the sheet stays and shows who is next", composer.picker.sheetOpen)
        assertEquals(Fixtures.gemini.configId, composer.picker.pickedId)

        vm.pick(Fixtures.claude.configId)
        runCurrent()
        assertEquals("the chat's own agent cancels", SwitchState.Idle, ws.switchFlow("c2").value)
        assertEquals("Claude Code", vm.composer.value.agentName)
    }

    @Test
    fun aSendWhileArmedSwitchesWithoutReopeningAndContinuesInTheNewChat() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini))
        val (vm, navs) = switchingChat(ws)
        vm.pick(Fixtures.gemini.configId)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Carry on")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()

        assertEquals(listOf("c2" to "Carry on"), ws.switchSends.map { it.first to it.second.text })
        assertTrue("no reopen of the old agent and no plain send", ws.submitted.isEmpty())
        assertNull(ws.agentFor(SessionId("c2")))
        assertEquals(listOf<ChatNav>(ChatNav.Continue("c-switched")), navs)
    }

    @Test
    fun aSwitchRefusedWhileATurnRunsKeepsItArmedAndPutsTheDraftBack() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini))
        val (vm, navs) = switchingChat(ws)
        ws.chats.value = ws.chats.value.map { if (it.id.value == "c2") it.copy(busy = true) else it }
        runCurrent()
        vm.pick(Fixtures.gemini.configId)
        runCurrent()
        assertEquals("a running turn does not block arming", "→ Gemini CLI", vm.composer.value.picker.label)

        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("After the turn")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()

        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals(ChatViewModel.switchRefusal(dev.usetroupe.android.core.data.domain.SwitchBlock.TurnRunning), notice.message)
        assertEquals("After the turn", vm.composer.value.draft.text)
        assertEquals("→ Gemini CLI", vm.composer.value.picker.label)
        assertTrue(navs.isEmpty())
    }

    @Test
    fun aBlockOtherThanATurnRefusesThePickWithThePwaReason() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini))
        val (vm, _) = switchingChat(ws)
        (ws.prompt(SessionId("c2")) as MutableStateFlow<PromptState>).value = PromptState(queued = listOf(QueuedPrompt("q1", "later", 1)))
        runCurrent()

        vm.pick(Fixtures.gemini.configId)
        runCurrent()

        assertFalse("the reason is on the page", vm.composer.value.picker.sheetOpen)
        assertEquals(SwitchState.Idle, ws.switchFlow("c2").value)
        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals("Could not switch agent: queued prompts are waiting — let them send before switching", notice.message)
        // Retry would send the draft to the agent the user wants to leave.
        assertFalse(notice.canRetry)
    }

    @Test
    fun aRolledBackSwitchPutsTheDraftBackWithTheReason() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini)).apply {
            switchResult = { SwitchOutcome.RolledBack(it, SwitchStep.Session, "npx not found") }
        }
        val (vm, navs) = switchingChat(ws)
        vm.pick(Fixtures.gemini.configId)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Try the other one")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()

        assertEquals("Could not switch agent: npx not found", (vm.composer.value.notice as ComposerNotice.TurnError).message)
        assertEquals("Try the other one", vm.composer.value.draft.text)
        assertEquals("Claude Code", vm.composer.value.agentName)
        assertTrue(navs.isEmpty())
    }

    @Test
    fun aMarkerThatWasNotSavedWarnsOnTheNewChat() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini)).apply {
            switchResult = { SwitchOutcome.Switched(it, SessionId("c-switched"), markerSaved = false, handoffError = null) }
        }
        val (vm, navs) = switchingChat(ws)
        vm.pick(Fixtures.gemini.configId)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Go")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        vm.show((navs.single() as ChatNav.Continue).chatId)
        runCurrent()

        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals(ChatViewModel.MARKER_NOT_SAVED, notice.message)
        assertFalse("the message went out", notice.canRetry)
    }

    @Test
    fun aRunningSwitchShowsTheSendInFlightAndIgnoresAnotherSend() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini))
        val (vm, _) = switchingChat(ws)
        val target = SwitchTarget(Fixtures.gemini.configId, Fixtures.gemini.name)
        ws.switchFlow("c2").value = SwitchState.Running(
            target,
            SwitchAttempt(CommandId("s"), CommandId("c"), CommandId("r"), CommandId("k"), dev.usetroupe.android.core.model.TurnId("h")),
            SwitchStep.Session,
        )
        runCurrent()
        assertTrue(vm.composer.value.sending)

        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("again")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertTrue(ws.switchSends.isEmpty())
        assertTrue(ws.submitted.isEmpty())
    }

    @Test
    fun cancellingTheOnlyPendingComputerGoesToAddHost() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace(), LinkState.Pending("K7Q2"))
        val vm = HostsViewModel(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), sessions, FakeSignIn(), InMemoryLastPlaceStore())
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        runCurrent()
        vm.onPending(DevicePendingEvent.Cancel)
        runCurrent()
        assertEquals(listOf<HostsNav>(HostsNav.AddHost), navs)
    }

    // ---- launcher --------------------------------------------------------------------------

    @Test
    fun theLauncherCreatesNothingUntilSend() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        val navs = mutableListOf<LauncherNav>()
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.open("p-web")
        runCurrent()
        assertEquals("troupe-web", vm.state.value.projectName)
        assertEquals("Claude Code", vm.state.value.picker.agentName)
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes")))
        runCurrent()
        assertTrue(ws.newChats.isEmpty())

        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("p-web", ws.newChats.single().first?.id?.value)
        assertEquals("Write the release notes", ws.newChats.single().second)
        val start = vm.starts.value.values.single()
        assertEquals("the screen changes at the tap", listOf<LauncherNav>(LauncherNav.Starting(start.id)), navs)
        assertEquals("c-new", start.startedAs?.value)
    }

    @Test
    fun aMessageSentWhileTheComputerIsAwayGoesOutWhenItIsBack() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val sessions = FakeSessions(ws, LinkState.Offline)
        val vm = LauncherViewModel(sessions, compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes")))
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertTrue(ws.newChats.isEmpty())

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals("Write the release notes", ws.newChats.single().second)
    }

    @Test
    fun aFailedStartShowsTheSetupBannerAndKeepsTheDraft() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { newChatResult = NewChatResult.Failed("spawn_failed", "npx not found") }
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open(null)
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("hello")))
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("npx not found", vm.state.value.banner?.body)
        assertEquals("hello", vm.state.value.draft.text)
        assertNull(vm.state.value.projectName)
    }

    @Test
    fun homesComposerTakesItsDraftToThePickedProjectAndSaysWhyAStartFailed() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { newChatResult = NewChatResult.Failed("spawn_failed", "npx not found") }
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Fix the login test")))
        runCurrent()
        vm.onEvent(LauncherEvent.PickProject("p-api"))
        runCurrent()
        assertEquals("the draft follows the pick", "Fix the login test", vm.state.value.draft.text)
        assertEquals("billing-api", vm.state.value.projectName)
        assertEquals("Claude Code", vm.state.value.picker.agentName)
        assertTrue(vm.state.value.canLaunch)

        vm.open("p-api", "Explain how billing-api is laid out")
        runCurrent()
        assertEquals("a starter replaces the draft", "Explain how billing-api is laid out", vm.state.value.draft.text)

        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("npx not found", vm.state.value.banner?.body)
        assertEquals("the draft survives a failed start", "Explain how billing-api is laid out", vm.state.value.draft.text)
        assertTrue("no chat is left behind", vm.starts.value.isEmpty())
    }
}
