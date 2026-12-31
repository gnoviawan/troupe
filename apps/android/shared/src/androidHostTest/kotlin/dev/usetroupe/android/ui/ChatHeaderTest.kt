package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AgentQuestion
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.feature.projects.shell.chatPlace
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** The chat top bar's second line: the place (project and branch) and the one status after it. */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatHeaderTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val idle = ComposerUiState(picker = ChatViewModel.emptyPicker())
    private val question = AgentQuestion(requestId = "q-1", steps = emptyList())
    private val error = ComposerNotice.TurnError(message = "Rate limited")

    private fun status(
        composer: ComposerUiState = idle,
        phase: ChatPhase = ChatPhase.Ready,
        drop: Stage? = null,
    ) = ChatViewModel.headerStatus(phase, composer, drop)

    @Test
    fun anIdleChatShowsNoStatus() {
        assertNull(status())
    }

    @Test
    fun eachChatStateHasItsWord() {
        assertEquals(ChatHeaderStatus.Working, status(idle.copy(busy = true)))
        assertEquals(ChatHeaderStatus.NeedsYou, status(idle.copy(question = question)))
        assertEquals(ChatHeaderStatus.Stopped, status(idle.copy(notice = ComposerNotice.Stopped())))
        assertEquals(ChatHeaderStatus.Failed, status(idle.copy(notice = error)))
        assertEquals(ChatHeaderStatus.Failed, status(idle.copy(notice = ComposerNotice.Limit("Claude limit reached", "Resets at 18:40."))))
        assertEquals("a chat that could not be restored failed", ChatHeaderStatus.Failed, status(phase = ChatPhase.RestoreFailed("gone")))
        assertEquals(ChatHeaderStatus.Failed, status(phase = ChatPhase.SessionGone))
        assertEquals(ChatHeaderStatus.Reconnecting, status(drop = Stage.Reconnecting))
        assertEquals(ChatHeaderStatus.Offline, status(drop = Stage.Offline))
    }

    @Test
    fun theStrongerStateWins() {
        assertEquals("needs you beats a running turn", ChatHeaderStatus.NeedsYou, status(idle.copy(busy = true, question = question)))
        assertEquals("a running turn hides the last turn's error", ChatHeaderStatus.Working, status(idle.copy(busy = true, notice = error)))
        assertEquals("a dropped link makes the rest stale", ChatHeaderStatus.Reconnecting, status(idle.copy(question = question), drop = Stage.Reconnecting))
        val viewOnly = idle.copy(question = question, viewOnly = ViewOnlyCard(hostName = "Studio"))
        assertEquals("a view-only phone cannot answer, but the chat has not finished", ChatHeaderStatus.WaitsForAnswer, status(viewOnly))
    }

    @Test
    fun thePlaceIsTheProjectThenTheBranch() {
        assertEquals("troupe-web \u00B7 main", chatPlace("troupe-web", "main"))
        assertEquals("troupe-web", chatPlace("troupe-web", null))
        assertEquals("troupe-web", chatPlace("troupe-web", " "))
        val projects = Fixtures.projects
        assertEquals("troupe-web", ShellMapping.place(projects, Fixtures.chats[0]))
        assertEquals("billing-api", ShellMapping.place(projects, Fixtures.chats[2]))
        assertEquals("Quick chat", ShellMapping.place(projects, Fixtures.chats[3]))
        assertEquals("No project", ShellMapping.place(projects, Fixtures.chats[0].copy(projectId = null)))
    }

    @Test
    fun aWorktreeChatNamesItsBranchElseItsFolder() {
        val chat = Fixtures.chats[0]
        val worktree = chat.copy(worktreePath = "/src/.worktrees/fix-login", worktreeBranch = "chat/fix-login")
        assertEquals(ChatViewModel.BranchSource.Named("chat/fix-login"), ChatViewModel.branchSource(worktree))
        assertEquals(ChatViewModel.BranchSource.Named("fix-login"), ChatViewModel.branchSource(worktree.copy(worktreeBranch = null)))
        assertEquals(ChatViewModel.BranchSource.Folder("/src/troupe-web"), ChatViewModel.branchSource(chat))
        assertNull("a quick chat has no branch", ChatViewModel.branchSource(Fixtures.chats[3]))
        assertNull(ChatViewModel.branchSource(null))
    }

    @Test
    fun theFolderBranchReadsTheCommitContext() {
        fun context(branch: String?, hasHead: Boolean) =
            WorkspaceResult.Ok(GitCommitContext(branch, hasUpstream = false, ahead = 0, behind = 0, stagedCount = 0, hasHead = hasHead))
        assertEquals("main", ChatViewModel.folderBranch(context("main", hasHead = true)))
        assertEquals("Detached HEAD", ChatViewModel.folderBranch(context(null, hasHead = true)))
        assertNull("no git: the project alone", ChatViewModel.folderBranch(context(null, hasHead = false)))
        assertNull(ChatViewModel.folderBranch(WorkspaceResult.Failed("GIT_COMMIT_CONTEXT_ERROR", "not a repository")))
    }

    private fun TestScope.branchOf(ws: FakeWorkspace, chatId: String = "c1"): ChatViewModel {
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { vm.branch.collect {} }
        vm.show(chatId)
        runCurrent()
        return vm
    }

    @Test
    fun aProjectFolderChatShowsTheCheckedOutBranchAndAsksAgainAfterATurn() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = branchOf(ws)
        assertEquals("main", vm.branch.value)

        ws.files.branch = "feature/dark-mode"
        ws.chats.value = ws.chats.value.map { if (it.id.value == "c1") it.copy(turnEnd = ChatTurnEnd(seq = 9, logEpoch = "e1")) else it }
        runCurrent()
        assertEquals("feature/dark-mode", vm.branch.value)
    }

    @Test
    fun backInAChatItsBranchIsThereBeforeTheComputerAnswers() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = branchOf(ws)
        vm.show(Fixtures.chats[3].id.value)
        runCurrent()
        assertNull("a quick chat has none", vm.branch.value)

        ws.files.branchGate = CompletableDeferred()
        vm.show("c1")
        runCurrent()
        assertEquals("main", vm.branch.value)
    }

    @Test
    fun aDetachedCheckoutAndAFolderWithoutGitReadAsTheyAre() = runTest(main.dispatcher) {
        val detached = FakeWorkspace().apply { files.branch = null }
        assertEquals("Detached HEAD", branchOf(detached).branch.value)
        val plain = FakeWorkspace().apply { files.isRepo = false }
        assertNull(branchOf(plain).branch.value)
    }

    @Test
    fun aWorktreeChatShowsItsOwnBranchWithoutAskingTheHost() = runTest(main.dispatcher) {
        val chats = Fixtures.chats.map { if (it.id.value == "c1") it.copy(worktreePath = "/src/.worktrees/fix-login", worktreeBranch = "chat/fix-login") else it }
        val ws = FakeWorkspace(chats = chats).apply { files.isRepo = false }
        assertEquals("chat/fix-login", branchOf(ws).branch.value)
        assertNull("a quick chat shows no branch", branchOf(FakeWorkspace(), chatId = "c4").branch.value)
    }
}
