package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.core.data.workspace.ProjectWorktrees
import dev.usetroupe.android.core.data.workspace.Worktree
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.BannerAction
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.LauncherWorkspace
import dev.usetroupe.android.feature.chat.composer.LauncherWorktree
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.WorkspaceMode
import dev.usetroupe.android.feature.chat.composer.launcherModes
import dev.usetroupe.android.session.LinkState
import java.util.Base64
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** What the chips of a new chat say, and what each choice starts. */
@OptIn(ExperimentalCoroutinesApi::class)
class LauncherChoicesTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private val sent = mutableListOf<HttpInvokeRequest>()

    /** The computer does not say which branches there are. */
    private var branchesLost = false

    /** Requests to make a worktree that get no answer. */
    private var createsLost = 0
    /** Done once the computer gets to making a worktree. */
    private var creates = CompletableDeferred(Unit)
    private var defaultBase = "main"
    private var createReply = """{"success":true,"data":{"name":"fix-login","branch":"fix-login","path":"/src/troupe-web/.termul/worktrees/fix-login","headCommit":"c"}}"""

    /** troupe-web is on `dev`, with one worktree that a chat uses and one outside the project; billing-api is no repository. */
    private val worktrees = WorktreeApi(
        WorkspaceHttp {
            sent += it
            if (branchesLost && it.path.startsWith("/worktree/branches")) return@WorkspaceHttp WsResult.Failed(RequestFailure.Closed)
            if (it.path == "/worktree/create") creates.await()
            if (it.path == "/worktree/create" && createsLost-- > 0) return@WorkspaceHttp WsResult.Failed(RequestFailure.Closed)
            val web = "troupe-web" in it.path || it.bodyB64?.let { body -> "troupe-web" in String(Base64.getDecoder().decode(body)) } == true
            val body = when {
                !web -> """{"success":false,"error":"Not a git repository.","code":"NOT_A_GIT_REPO"}"""
                it.path == "/worktree/resolve-base-branch" -> """{"success":true,"data":{"defaultBase":"$defaultBase","currentBranch":"dev","isDetached":false}}"""
                it.path.startsWith("/worktree/branches") -> """{"success":true,"data":[{"name":"dev"},{"name":"main"},{"name":"next"}]}"""
                it.path == "/worktree/list" ->
                    """{"success":true,"data":[{"name":"rate-limit","branch":"feat/rate-limit","path":"/src/troupe-web/.termul/worktrees/rate-limit"},{"name":"old","branch":"old","path":"/old","outsideProjectRoot":true}]}"""
                it.path == "/worktree/create" -> createReply
                else -> """{"success":true,"data":{"ran":0,"copied":0,"skipped":[]}}"""
            }
            WsResult.Ok(HttpInvokeReply(200, emptyMap(), Base64.getEncoder().encodeToString(body.toByteArray())))
        },
    )
    private val ws = FakeWorkspace(
        chats = listOf(Fixtures.chat("c1", "Add rate limiting").copy(worktreePath = "/src/troupe-web/.termul/worktrees/rate-limit")),
    ).also { it.worktrees = worktrees }
    private val picks = InMemoryLaunchPicksStore()

    private fun TestScope.launcher(sessions: FakeSessions = FakeSessions(ws), projectId: String? = "p-web", drafts: DraftKeeper? = null): LauncherViewModel {
        val vm = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = drafts, lastPicks = picks)
        backgroundScope.launch { vm.state.collect {} }
        vm.open(projectId)
        runCurrent()
        return vm
    }

    private fun TestScope.on(vm: LauncherViewModel, vararg events: LauncherEvent): LauncherUiState {
        events.forEach {
            vm.onEvent(it)
            runCurrent()
        }
        return vm.state.value
    }

    private val type = LauncherEvent.DraftChanged(ComposerDraft("Fix the login"))

    private fun pick(event: ModelPickerEvent) = LauncherEvent.Picker(event)

    @Test
    fun aRepositoryOffersItsFolderItsWorktreesAndANewOne() = runTest(main.dispatcher) {
        val state = launcher().state.value
        val workspace = state.workspace!!
        assertTrue(state.isGitRepo)
        assertEquals("dev", state.branchLabel)
        assertEquals(WorkspaceMode.Current, workspace.mode)
        assertEquals("main", workspace.baseBranch)
        assertEquals(listOf("dev", "main", "next"), workspace.bases)
        assertTrue(workspace.newBranch, Regex("chat/[0-9a-f]{8}").matches(workspace.newBranch))
        assertEquals(
            listOf(
                LauncherWorktree("/src/troupe-web/.termul/worktrees/rate-limit", "rate-limit", "feat/rate-limit", usedBy = "Add rate limiting"),
                LauncherWorktree("/old", "old", "old", disabledReason = LauncherWorkspace.OUTSIDE),
            ),
            workspace.worktrees,
        )
    }

    @Test
    fun aWorktreeNamesTheChatThatTheHostKnowsOnlyByItsFolder() {
        val path = "/src/troupe-web/.termul/worktrees/1a2b3c4d"
        val found = ProjectWorktrees("dev", "main", listOf("dev", "main"), listOf(Worktree("1a2b3c4d", "chat/1a2b3c4d", path)))
        val chats = listOf(Fixtures.chat("c1", "In the project"), Fixtures.chat("c2", "Fix the login").copy(cwd = "$path/"))
        assertEquals("Fix the login", workspaceOf(found, PlacePick(), chats, canChange = true).worktrees.single().usedBy)
        assertEquals(null, workspaceOf(found, PlacePick(), chats.take(1), canChange = true).worktrees.single().usedBy)
    }

    @Test
    fun aProjectThatIsNoRepositoryAndAQuickChatHaveNoBranch() = runTest(main.dispatcher) {
        ws.files.isRepo = false
        val vm = launcher(projectId = "p-api")
        assertNull(vm.state.value.workspace)
        assertNull(vm.state.value.branchLabel)
        assertNull(on(vm, LauncherEvent.PickProject(null)).workspace)
    }

    @Test
    fun aChatStartsInTheProjectsFolderUnlessAskedOtherwise() = runTest(main.dispatcher) {
        on(launcher(), type, LauncherEvent.Launch)
        assertEquals(listOf(null to null), ws.newChatPlaces)
        assertTrue(sent.none { it.path == "/worktree/create" })
    }

    @Test
    fun aChatStartsInAnExistingWorktree() = runTest(main.dispatcher) {
        val vm = launcher()
        assertEquals(WorkspaceMode.Current, on(vm, LauncherEvent.UseWorktree("/old")).workspace?.mode)
        assertEquals("feat/rate-limit", on(vm, LauncherEvent.UseWorktree("/src/troupe-web/.termul/worktrees/rate-limit")).branchLabel)
        on(vm, type, LauncherEvent.Launch)
        assertEquals("/src/troupe-web/.termul/worktrees/rate-limit" to null, ws.newChatPlaces.single())
        assertEquals("feat/rate-limit", vm.starts.value.values.single().chat.worktreeBranch)
        assertTrue(sent.none { it.path == "/worktree/create" })
        assertEquals("the next chat is back in the project's folder", "dev", vm.state.value.branchLabel)
    }

    @Test
    fun aChatStartsInANewWorktreeUnderTheNameTheUserTyped() = runTest(main.dispatcher) {
        val vm = launcher()
        val state = on(vm, LauncherEvent.OpenWorkspace, LauncherEvent.PickBase("next"), LauncherEvent.NameNewWorktree("fix login"), LauncherEvent.UseNewWorktree)
        assertEquals("New worktree", state.branchLabel)
        assertEquals("fix-login", state.workspace?.newBranch)
        on(vm, type, LauncherEvent.Launch)

        val create = sent.single { it.path == "/worktree/create" }
        assertEquals(
            Json.parseToJsonElement("""{"projectPath":"/src/troupe-web","name":"fix-login","branch":"fix-login","isNewBranch":true,"startRef":"next"}"""),
            Json.parseToJsonElement(String(Base64.getDecoder().decode(create.bodyB64))),
        )
        assertEquals("/src/troupe-web/.termul/worktrees/fix-login" to null, ws.newChatPlaces.single())
    }

    @Test
    fun aWorktreeThatIsNotMadeStartsNoChatAndGivesTheMessageBack() = runTest(main.dispatcher) {
        createReply = """{"success":false,"error":"Branch 'main' not found.","code":"BRANCH_NOT_FOUND"}"""
        val vm = launcher()
        val state = on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        assertTrue(ws.newChats.isEmpty())
        assertTrue(vm.starts.value.isEmpty())
        assertEquals("Fix the login", state.draft.text)
        assertEquals("Worktree creation failed: Branch 'main' not found.", state.banner?.body)
        assertEquals("the choice stays for Retry", WorkspaceMode.New, state.workspace?.mode)
    }

    @Test
    fun aWorktreeThatIsNotMadeWhileAnotherProjectIsShownGivesTheMessageBackToItsOwn() = runTest(main.dispatcher) {
        createReply = """{"success":false,"error":"Branch 'main' not found.","code":"BRANCH_NOT_FOUND"}"""
        creates = CompletableDeferred()
        val store = FileDraftStore(temp.root, clock = { Fixtures.NOW }, io = main.dispatcher)
        val vm = launcher(drafts = DraftKeeper(store, backgroundScope))
        on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        vm.open("p-api")
        runCurrent()
        on(vm, LauncherEvent.DraftChanged(ComposerDraft("For the server")))
        creates.complete(Unit)
        runCurrent()

        assertTrue(ws.newChats.isEmpty())
        assertTrue(vm.starts.value.isEmpty())
        assertEquals("For the server", vm.state.value.draft.text)
        assertEquals("troupe-web: the chat did not start", vm.state.value.banner?.title)
        assertEquals("on the phone at once", "Fix the login", store.read(DraftKey.of("p-web"))?.text)
        vm.open("p-web")
        runCurrent()
        assertEquals("Fix the login", vm.state.value.draft.text)
        assertNull(vm.state.value.banner)
    }

    @Test
    fun retryAfterTheAgentFailedRunsInTheWorktreeThatWasMade() = runTest(main.dispatcher) {
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val vm = launcher()
        val state = on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        assertEquals("fix-login", state.branchLabel)
        on(vm, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        assertEquals(1, sent.count { it.path == "/worktree/create" })
        assertEquals(List(2) { "/src/troupe-web/.termul/worktrees/fix-login" to null }, ws.newChatPlaces)
    }

    @Test
    fun aPhoneThatMayOnlyLookMakesNoWorktree() = runTest(main.dispatcher) {
        val vm = launcher(FakeSessions(ws, link = LinkState.Connected(write = false)))
        assertEquals("Messages are off on this phone", vm.state.value.workspace?.disabledReasons?.get(WorkspaceMode.New))
        assertEquals(WorkspaceMode.Current, on(vm, LauncherEvent.UseNewWorktree).workspace?.mode)
    }

    @Test
    fun theModeShownIsTheModeTheFirstTurnRunsIn() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        val vm = launcher()
        assertEquals("Ask", vm.state.value.mode?.chip)
        val asking = on(vm, pick(ModelPickerEvent.Open), pick(ModelPickerEvent.RequestBypass("mode", "bypassPermissions")))
        assertEquals("Bypass waits for its yes", "Ask", asking.mode?.chip)
        assertTrue(asking.picker.path.last() is ModelSheetRoute.ConfirmBypass)

        assertEquals("Bypass", on(vm, pick(ModelPickerEvent.SetOption("mode", "bypassPermissions"))).mode?.chip)
        on(vm, type, LauncherEvent.Launch)
        assertEquals(null to "bypassPermissions", ws.newChatPlaces.single())
        assertEquals("the next chat asks for that yes again", "Ask", vm.state.value.mode?.chip)
    }

    @Test
    fun bypassForOneProjectIsNotCarriedToAnother() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        val vm = launcher()
        assertEquals("Bypass", on(vm, pick(ModelPickerEvent.SetOption("mode", "bypassPermissions"))).mode?.chip)
        assertEquals("Ask", on(vm, LauncherEvent.PickProject("p-api")).mode?.chip)
    }

    @Test
    fun aStartThatFailsLaterLeavesTheProjectPickedSinceAlone() = runTest(main.dispatcher) {
        val agent = CompletableDeferred<Unit>()
        ws.agentStart = { agent.await() }
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val vm = launcher()
        on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch, LauncherEvent.PickProject("p-api"), LauncherEvent.PickProject(null))
        agent.complete(Unit)
        runCurrent()
        on(vm, LauncherEvent.Launch)
        assertEquals("the quick chat has no folder", null, ws.newChatPlaces.last().first)
    }

    @Test
    fun aProjectIsOfferedWhatWasPickedInItLast() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        on(
            launcher(),
            pick(ModelPickerEvent.SelectModel("opus")),
            pick(ModelPickerEvent.SetOption("thought_level", "low")),
            LauncherEvent.UseNewWorktree,
            type,
            LauncherEvent.Launch,
        )

        val later = launcher()
        assertEquals("Opus 5.5", later.state.value.modelLabel)
        assertEquals("Low", later.state.value.effortLabel)
        assertEquals("never the worktree", "dev", later.state.value.branchLabel)
        assertEquals("another project has none", "Sonnet 5.5", launcher(projectId = "p-api").state.value.modelLabel)
    }

    @Test
    fun anAgentNobodyAskedYetSaysItsModelsOnceItsListIsOpen() = runTest(main.dispatcher) {
        val answer = CompletableDeferred<Unit>()
        ws.agentStart = { answer.await() }
        ws.askResult = AskResult.Offered(Fixtures.controls)
        val vm = launcher()
        assertEquals("Default model", vm.state.value.modelLabel)
        assertNull(vm.state.value.mode)
        assertTrue("nothing starts before its models are looked at", ws.asked.isEmpty())

        assertEquals(ModelListState.Loading(), on(vm, pick(ModelPickerEvent.Open)).picker.models)
        answer.complete(Unit)
        runCurrent()
        assertEquals("Sonnet 5.5", vm.state.value.modelLabel)
        assertEquals(1, ws.asked.size)
        assertTrue("no chat was made", ws.newChats.isEmpty())
    }

    @Test
    fun anAgentThatDoesNotAnswerSaysWhyAndCanBeAskedAgain() = runTest(main.dispatcher) {
        ws.askResult = AskResult.Failed("spawn_failed", "npx not found")
        val vm = launcher()
        val state = on(vm, pick(ModelPickerEvent.Open))
        assertEquals(ModelListState.Failed("Claude Code did not list its models", "npx not found", listOf("Try again", "Open Agents")), state.picker.models)
        assertEquals("Default model", state.modelLabel)
        assertTrue("it can still start", on(vm, type).canLaunch)

        ws.askResult = AskResult.Offered(Fixtures.controls)
        assertEquals("Sonnet 5.5", on(vm, pick(ModelPickerEvent.ListAction("Try again"))).modelLabel)
    }

    @Test
    fun theSheetLeadsToTheAgentsAndTheAccounts() = runTest(main.dispatcher) {
        val vm = launcher()
        val navs = mutableListOf<LauncherNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        on(vm, pick(ModelPickerEvent.Open))
        assertFalse(on(vm, pick(ModelPickerEvent.OpenAgents)).picker.sheetOpen)
        on(vm, pick(ModelPickerEvent.Open), pick(ModelPickerEvent.OpenAccounts))
        on(vm, pick(ModelPickerEvent.Open), pick(ModelPickerEvent.ListAction("Open Agents")))
        assertEquals(listOf(LauncherNav.Agents, LauncherNav.Accounts, LauncherNav.Agents), navs)
        assertFalse(vm.state.value.picker.sheetOpen)
    }

    @Test
    fun anAgentWithAChatIsNotAsked() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        on(launcher(), pick(ModelPickerEvent.Open))
        assertFalse(Fixtures.claude.configId in ws.asked)
    }

    private val bypass = pick(ModelPickerEvent.SetOption("mode", "bypassPermissions"))
    private val elsewhere = "/src/troupe-web/.termul/worktrees/rate-limit"

    /** An agent with one chat in troupe-web that ran in the first of [modes]; the phone has no list of its own. */
    private fun agent(name: String, vararg modes: String = arrayOf("default")): Pair<ComposerAgentEntry, FakeWorkspace> {
        val entry = Fixtures.gemini.copy(id = name, configId = "acp-registry:$name", name = name)
        val chat = Fixtures.chat("a1", "Earlier").copy(stableAgentNamespace = "config:acp-registry:$name")
        val ws = FakeWorkspace(chats = listOf(chat), entries = listOf(entry))
        ws.historyControls["a1"] = Fixtures.controls.copy(modes = SessionModeState(modes.first(), modes.map { SessionMode(it, it) }))
        return entry to ws
    }

    @Test
    fun anAgentsModeIsOnlyGuessedWhenItAsks() = runTest(main.dispatcher) {
        val (_, goose) = agent("goose", "auto", "approve", "smart_approve", "chat")
        val vm = launcher(FakeSessions(goose))
        assertEquals("approve", vm.state.value.mode?.id)
        on(vm, type, LauncherEvent.Launch)
        assertEquals(null to "approve", goose.newChatPlaces.single())

        val (_, unclear) = agent("somebody", "turbo", "auto")
        val second = launcher(FakeSessions(unclear))
        assertNull("nobody knows what it starts in", second.state.value.mode)
        assertEquals("it can still be picked", listOf("turbo", "auto"), second.state.value.picker.launcherModes.map { it.id })
        on(second, type, LauncherEvent.Launch)
        assertEquals("the agent keeps its own", null to null, unclear.newChatPlaces.single())
    }

    @Test
    fun aChatStartsWithTheModeShownAndWhetherItWasPicked() = runTest(main.dispatcher) {
        val modes = SessionModeState("auto", listOf(SessionMode("default", "Default"), SessionMode("auto", "Auto"), SessionMode("bypassPermissions", "Bypass")))
        for (own in listOf("auto", "bypassPermissions")) {
            ws.agentCatalogs.value = mapOf(Fixtures.claude.configId to Fixtures.controls.copy(modes = modes.copy(currentModeId = own)))
            val vm = launcher()
            assertEquals(own, vm.state.value.mode?.id)
            on(vm, type, LauncherEvent.Launch)
            assertEquals(null to own, ws.newChatPlaces.last())
            assertFalse(ws.newChatModesPicked.last())
        }
        on(launcher(), pick(ModelPickerEvent.SetOption("mode", "default")), type, LauncherEvent.Launch)
        assertEquals(null to "default", ws.newChatPlaces.last())
        assertTrue(ws.newChatModesPicked.last())
    }

    @Test
    fun aKeptModeTheAgentNoLongerHasIsNoPick() = runTest(main.dispatcher) {
        picks.save(ws.hostId, "p-web", LaunchPicks(Fixtures.claude.configId, modeId = "gone"))
        ws.historyControls["c1"] = Fixtures.controls
        on(launcher(), type, LauncherEvent.Launch)
        assertEquals(null to "default", ws.newChatPlaces.single())
        assertFalse(ws.newChatModesPicked.single())
    }

    @Test
    fun aQuickChatOpenedBeforeTheComputerAnswersIsOfferedItsLastPicks() = runTest(main.dispatcher) {
        picks.save(ws.hostId, null, LaunchPicks(Fixtures.claude.configId, modelId = "opus"))
        ws.historyControls["c1"] = Fixtures.controls
        val sessions = FakeSessions(ws).also { it.workspace.value = null }
        val vm = launcher(sessions, projectId = null)
        on(vm, type)
        sessions.workspace.value = ws
        runCurrent()
        assertEquals("Opus 5.5" to "Fix the login", vm.state.value.modelLabel to vm.state.value.draft.text)
    }

    @Test
    fun aModeThatNeverAsksIsNotKeptForTheNextChat() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        on(launcher(), pick(ModelPickerEvent.SelectModel("opus")), bypass, type, LauncherEvent.Launch)
        assertEquals(LaunchPicks(Fixtures.claude.configId, modelId = "opus"), picks.last(ws.hostId, "p-web"))

        val (entry, devin) = agent("devin", "accept-edits", "bypass")
        val vm = launcher(FakeSessions(devin))
        assertEquals(listOf(false, true), vm.state.value.picker.launcherModes.map { it.risky })
        on(vm, pick(ModelPickerEvent.SetOption("mode", "bypass")), type, LauncherEvent.Launch)
        assertEquals(null to "bypass", devin.newChatPlaces.single())
        assertEquals(LaunchPicks(entry.configId), picks.last(devin.hostId, "p-web"))
    }

    @Test
    fun aModeOfAnAgentSetUpByHandIsJudgedByTheAgentItWasMadeFrom() = runTest(main.dispatcher) {
        val (made, _) = agent("my-goose")
        val goose = made.copy(config = made.config!!.copy(templateId = "goose"))
        val picked = LaunchPicks(made.configId, modeId = "auto")
        assertEquals("auto never asks in Goose", LaunchPicks(made.configId), picked.withoutRisk(listOf(goose)))
        assertEquals("the name alone does not say so", picked, picked.withoutRisk(listOf(made)))
    }

    @Test
    fun aSecondMessageDoesNotRunOnTheYesOfTheFirst() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        val agent = CompletableDeferred<Unit>()
        ws.agentStart = { agent.await() }
        val vm = launcher()
        val left = on(vm, bypass, LauncherEvent.UseWorktree(elsewhere), type, LauncherEvent.Launch)
        assertEquals("Ask" to "dev", left.mode?.chip to left.branchLabel)
        on(vm, type, LauncherEvent.Launch)
        assertEquals(listOf(elsewhere to "bypassPermissions", null to "default"), ws.newChatPlaces)
    }

    @Test
    fun whatIsPickedWhileAChatStartsStays() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        for (result in listOf(ws.newChatResult, NewChatResult.Failed("spawn_failed", "npx not found"))) {
            val agent = CompletableDeferred<Unit>()
            ws.agentStart = { agent.await() }
            ws.newChatResult = result
            val vm = launcher()
            on(vm, LauncherEvent.UseNewWorktree, bypass, type, LauncherEvent.Launch, LauncherEvent.UseWorktree(elsewhere), LauncherEvent.DraftChanged(ComposerDraft("Next")))
            agent.complete(Unit)
            runCurrent()
            assertEquals("$result", "feat/rate-limit", vm.state.value.branchLabel)
            assertEquals("a message that is being written needs its own yes", "Ask", vm.state.value.mode?.chip)
        }
    }

    @Test
    fun aStartThatFailsGivesItsChoicesBack() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val state = on(launcher(), LauncherEvent.UseWorktree(elsewhere), bypass, type, LauncherEvent.Launch)
        assertEquals("Bypass" to "feat/rate-limit", state.mode?.chip to state.branchLabel)
        assertEquals("Fix the login", state.draft.text)
    }

    /** Holds each start until its own gate opens; what a start then answers is [FakeWorkspace.newChatResult]. */
    private fun gates(count: Int): List<CompletableDeferred<Unit>> {
        val gates = List(count) { CompletableDeferred<Unit>() }
        val waiting = ArrayDeque(gates)
        ws.agentStart = { waiting.removeFirst().await() }
        return gates
    }

    @Test
    fun theFirstOfTwoStartsGetsItsWorktreeBackWithItsBypass() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val (first, second) = gates(3)
        val vm = launcher()
        on(vm, LauncherEvent.UseNewWorktree, bypass, type, LauncherEvent.Launch, LauncherEvent.DraftChanged(ComposerDraft("Second")), LauncherEvent.Launch)
        assertEquals("Ask" to "dev", vm.state.value.mode?.chip to vm.state.value.branchLabel)

        first.complete(Unit)
        runCurrent()
        assertEquals("Fix the login", vm.state.value.draft.text)
        assertEquals("Bypass" to "fix-login", vm.state.value.mode?.chip to vm.state.value.branchLabel)

        second.complete(Unit)
        runCurrent()
        assertEquals("the second one leaves the worktree alone", "fix-login", vm.state.value.branchLabel)
        on(vm, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        assertEquals("/src/troupe-web/.termul/worktrees/fix-login" to "bypassPermissions", ws.newChatPlaces.last())
        assertEquals(1, sent.count { it.path == "/worktree/create" })
    }

    @Test
    fun aStartThatFailsAfterALaterOneStillGetsItsWorktreeBack() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val (first, second) = gates(2)
        val vm = launcher()
        on(vm, LauncherEvent.UseNewWorktree, bypass, type, LauncherEvent.Launch, LauncherEvent.DraftChanged(ComposerDraft("Second")), LauncherEvent.Launch)
        second.complete(Unit)
        runCurrent()
        first.complete(Unit)
        runCurrent()
        assertEquals("the yes was not for both messages", "Ask" to "fix-login", vm.state.value.mode?.chip to vm.state.value.branchLabel)
    }

    @Test
    fun aBypassDoesNotComeBackForAnotherFolder() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        for (since in listOf(LauncherEvent.UseWorktree(elsewhere), LauncherEvent.UseProjectFolder)) {
            val (start) = gates(1)
            val vm = launcher()
            on(vm, LauncherEvent.UseNewWorktree, bypass, type, LauncherEvent.Launch, since)
            val picked = vm.state.value.branchLabel
            start.complete(Unit)
            runCurrent()
            assertEquals("Fix the login", vm.state.value.draft.text)
            assertEquals("Ask" to picked, vm.state.value.mode?.chip to vm.state.value.branchLabel)
        }
    }

    @Test
    fun aYesForAQuickChatIsNotForAnotherComputer() = runTest(main.dispatcher) {
        ws.historyControls["c1"] = Fixtures.controls
        val other = FakeWorkspace(hostId = Fixtures.HOST_B, chats = listOf(Fixtures.chat("c1", "There"))).apply { historyControls["c1"] = Fixtures.controls }
        val sessions = FakeSessions(ws)
        val vm = launcher(sessions, projectId = null)
        assertEquals("Bypass", on(vm, bypass).mode?.chip)
        sessions.links.value += Fixtures.HOST_B to LinkState.Connected(write = true)
        sessions.workspace.value = other
        vm.open(null)
        runCurrent()
        assertEquals("Ask", vm.state.value.mode?.chip)
        on(vm, type, LauncherEvent.Launch)
        assertEquals(null to "default", other.newChatPlaces.single())
    }

    @Test
    fun aChatThatStartsNamesTheWorktreeItGot() = runTest(main.dispatcher) {
        ws.agentStart = { CompletableDeferred<Unit>().await() }
        val vm = launcher()
        on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        val chat = vm.starts.value.values.single().chat
        assertEquals("fix-login" to "/src/troupe-web/.termul/worktrees/fix-login", chat.worktreeBranch to chat.cwd)
    }

    @Test
    fun retryAfterNoAnswerKeepsTheBaseItAskedWith() = runTest(main.dispatcher) {
        createsLost = 3
        val vm = launcher()
        on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        defaultBase = "next"
        on(vm, LauncherEvent.OpenWorkspace, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        assertEquals(1, sent.filter { it.path == "/worktree/create" }.map { it.headers["x-command-id"] to it.bodyB64 }.distinct().size)
        assertEquals(1, ws.newChats.size)
    }

    @Test
    fun aMessageSentWhileAwayGetsItsWorktreeFromThePickedBase() = runTest(main.dispatcher) {
        val sessions = FakeSessions(ws)
        val vm = launcher(sessions)
        sendForAWorktreeWhileAway(sessions, vm)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(listOf(JsonPrimitive("next")), startRefs())
        assertEquals("/src/troupe-web/.termul/worktrees/fix-login" to null, ws.newChatPlaces.single())
    }

    @Test
    fun retryKeepsThePickedBaseWhenTheBranchesWereNotThere() = runTest(main.dispatcher) {
        val sessions = FakeSessions(ws)
        val vm = launcher(sessions)
        sendForAWorktreeWhileAway(sessions, vm)

        branchesLost = true
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals("Fix the login", vm.state.value.draft.text)
        assertEquals("Worktree creation failed: The computer did not list its branches.", vm.state.value.banner?.body)
        assertTrue(startRefs().isEmpty())

        branchesLost = false
        on(vm, LauncherEvent.OpenWorkspace, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        assertEquals(listOf(JsonPrimitive("next")), startRefs())
    }

    /** Picks a worktree from `next`. Then the computer goes, so nobody knows its branches, and the message is sent. */
    private fun TestScope.sendForAWorktreeWhileAway(sessions: FakeSessions, vm: LauncherViewModel) {
        on(vm, LauncherEvent.OpenWorkspace, LauncherEvent.PickBase("next"), LauncherEvent.UseNewWorktree, type)
        sessions.setLink(LinkState.Reconnecting(attempt = 1))
        sessions.workspace.value = null
        runCurrent()
        sessions.workspace.value = ws
        runCurrent()
        assertNull(vm.state.value.workspace)
        assertEquals("", on(vm, LauncherEvent.Launch).draft.text)
        assertTrue(startRefs().isEmpty())
    }

    /** What each new worktree was asked to start from. */
    private fun startRefs() = sent.filter { it.path == "/worktree/create" }
        .map { Json.parseToJsonElement(String(Base64.getDecoder().decode(it.bodyB64))).jsonObject["startRef"] }

    @Test
    fun retryAfterNoAnswerAsksForTheSameWorktree() = runTest(main.dispatcher) {
        createsLost = 3
        val vm = launcher()
        val state = on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch)
        assertEquals("Worktree creation failed: The computer did not answer.", state.banner?.body)
        on(vm, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        val creates = sent.filter { it.path == "/worktree/create" }
        assertEquals(4, creates.size)
        assertEquals("the computer's ledger answers with the first one", 1, creates.map { it.headers["x-command-id"] to it.bodyB64 }.distinct().size)
        assertEquals(1, ws.newChats.size)

        createReply = """{"success":false,"error":"Branch 'main' not found.","code":"BRANCH_NOT_FOUND"}"""
        sent.clear()
        on(vm, LauncherEvent.UseNewWorktree, type, LauncherEvent.Launch, LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        assertEquals("a refusal is asked anew", 2, sent.filter { it.path == "/worktree/create" }.map { it.headers["x-command-id"] }.distinct().size)
    }
}
