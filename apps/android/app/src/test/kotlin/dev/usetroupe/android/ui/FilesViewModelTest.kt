package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.WritePrecondition
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.feature.chat.files.CommitEvent
import dev.usetroupe.android.feature.chat.files.CommitUiState
import dev.usetroupe.android.feature.chat.files.FileBody
import dev.usetroupe.android.feature.chat.files.FileViewEvent
import dev.usetroupe.android.feature.chat.files.FileViewUiState
import dev.usetroupe.android.feature.chat.files.MarkdownMode
import dev.usetroupe.android.feature.chat.files.SaveState
import dev.usetroupe.android.feature.chat.work.DiffLineType
import dev.usetroupe.android.feature.chat.work.FileDiffUiState
import dev.usetroupe.android.feature.projects.files.FilesEvent
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.files.GitAction
import dev.usetroupe.android.feature.projects.files.GitHelp
import dev.usetroupe.android.feature.projects.files.GitTrouble
import dev.usetroupe.android.feature.projects.files.LoadPhase
import dev.usetroupe.android.feature.projects.files.NewEntry
import dev.usetroupe.android.feature.projects.files.Tick
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

@OptIn(ExperimentalCoroutinesApi::class)
class FilesViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val root = "/src/troupe-web"
    private val readme = "$root/README.md"

    private class Harness(val vm: FilesViewModel, val host: FakeWorkspaceApi, val sessions: FakeSessions, val navs: MutableList<FilesNav>)

    private fun TestScope.harness(link: LinkState = LinkState.Connected(write = true), api: FakeWorkspaceApi = FakeWorkspaceApi()): Harness {
        val sessions = FakeSessions(FakeWorkspace(files = api), link)
        val vm = FilesViewModel(sessions, computerName = { "studio-mac" }, clock = { 0L })
        val navs = mutableListOf<FilesNav>()
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.history.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.open()
        return Harness(vm, api, sessions, navs)
    }

    private fun TestScope.watch(flow: Flow<FileViewUiState?>): () -> FileViewUiState {
        var last: FileViewUiState? = null
        backgroundScope.launch { flow.collect { last = it } }
        return { checkNotNull(last) }
    }

    @Test
    fun theTreeBrowsesFoldersWithCrumbs() = runTest(main.dispatcher) {
        val h = harness()
        val tree = h.vm.state.value.tree
        assertEquals(LoadPhase.Ready, tree.phase)
        assertEquals("troupe-web", h.vm.state.value.projectName)
        assertEquals(setOf("README.md", "docs"), tree.rows.map { it.name }.toSet())

        h.vm.onEvent(FilesEvent.Open(tree.rows.single { it.name == "docs" }))
        val inDocs = h.vm.state.value.tree
        assertEquals(listOf("guide.md"), inDocs.rows.map { it.name })
        assertEquals("docs", inDocs.crumbs.last().label)

        h.vm.onEvent(FilesEvent.GoTo(inDocs.crumbs.first().path))
        assertTrue(h.vm.state.value.tree.rows.any { it.name == "README.md" })
    }

    @Test
    fun openingAFileAsksTheViewerRoute() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(FilesEvent.Open(h.vm.state.value.tree.rows.single { it.name == "README.md" }))
        assertEquals(FilesNav.OpenFile(readme), h.navs.last())
    }

    @Test
    fun markdownOpensInPreviewAndSwitchesToSource() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        val body = file().body as FileBody.Text
        assertTrue(body.markdown)
        assertTrue(body.text.startsWith("# Alpha"))
        assertEquals(MarkdownMode.Preview, file().mode)
        assertEquals("troupe-web", file().folder)

        h.vm.onFile(readme, FileViewEvent.Mode(MarkdownMode.Source))
        assertEquals(MarkdownMode.Source, file().mode)
    }

    @Test
    fun aRelativeLinkOpensInsideTheCheckoutOnly() = runTest(main.dispatcher) {
        val h = harness()
        watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.OpenLink("docs/guide.md#L3"))
        assertEquals(FilesNav.OpenFile("$root/docs/guide.md", 3), h.navs.last())

        val before = h.navs.size
        h.vm.onFile(readme, FileViewEvent.OpenLink("../../etc/passwd"))
        assertEquals(before, h.navs.size)
    }

    @Test
    fun aBinaryFileSaysWhyItCannotShow() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi(files = mapOf("logo.png" to "\u0000PNG")))
        val file = watch(h.vm.file("$root/logo.png"))
        assertTrue(file().body is FileBody.Unsupported)
    }

    @Test
    fun saveSendsTheReadHashAndMarksSaved() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        val original = h.host.disk.getValue("README.md")

        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("$original\nMore.\n"))
        assertEquals(SaveState.Dirty, file().editor?.save)
        assertTrue(file().editor!!.canUndo)

        h.vm.onFile(readme, FileViewEvent.Save)
        assertEquals("$original\nMore.\n", h.host.disk.getValue("README.md"))
        assertEquals(WritePrecondition.Matches(h.host.hashOf(original)), h.host.writes.single().second)
        assertEquals(SaveState.Saved, file().editor?.save)
        assertEquals("$original\nMore.\n", (file().body as FileBody.Text).text)
        assertNotNull("the saved file now shows its Git change", file().git)
    }

    @Test
    fun undoAndRedoWalkTheDraft() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("one"))
        h.vm.onFile(readme, FileViewEvent.Draft("two"))
        h.vm.onFile(readme, FileViewEvent.Undo)
        assertEquals("one", file().editor?.draft)
        h.vm.onFile(readme, FileViewEvent.Redo)
        assertEquals("two", file().editor?.draft)
    }

    @Test
    fun aNewerVersionOnTheComputerBecomesAConflictNotAnOverwrite() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("# Alpha\n\nMine.\n"))
        h.host.changeOnDisk("README.md", "# Alpha\n\nTheirs.\n")

        h.vm.onFile(readme, FileViewEvent.Save)
        assertEquals("# Alpha\n\nTheirs.\n", h.host.disk.getValue("README.md"))
        val conflict = file().editor?.conflict
        assertNotNull(conflict)
        assertEquals("studio-mac", conflict!!.computer)
        assertEquals(SaveState.Dirty, file().editor?.save)

        h.vm.onFile(readme, FileViewEvent.KeepMine)
        assertEquals("# Alpha\n\nMine.\n", h.host.disk.getValue("README.md"))
        assertEquals(WritePrecondition.Matches(h.host.hashOf("# Alpha\n\nTheirs.\n")), h.host.writes.last().second)
        assertNull(file().editor?.conflict)
        assertEquals(SaveState.Saved, file().editor?.save)
    }

    @Test
    fun useTheirsTakesTheComputersVersion() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("mine"))
        h.host.changeOnDisk("README.md", "theirs")
        h.vm.onFile(readme, FileViewEvent.Save)

        h.vm.onFile(readme, FileViewEvent.UseTheirs)
        assertNull(file().editor?.conflict)
        assertEquals("theirs", file().editor?.draft)
        assertEquals(SaveState.Clean, file().editor?.save)
        assertEquals("theirs", (file().body as FileBody.Text).text)
        assertEquals("theirs", h.host.disk.getValue("README.md"))
    }

    @Test
    fun leavingADirtyEditorAsksFirst() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("changed"))
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        assertTrue(file().editor!!.confirmLeave)
        h.vm.onFile(readme, FileViewEvent.DiscardAndClose)
        assertNull(file().editor)
        assertTrue(h.host.writes.isEmpty())
    }

    /** An editor with "changed" in it, and a save that is on its way until the answer is completed. */
    private fun savingEditor(h: Harness): CompletableDeferred<Unit> {
        val answer = CompletableDeferred<Unit>()
        h.host.beforeWrite = { answer.await() }
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("changed"))
        h.vm.onFile(readme, FileViewEvent.Save)
        return answer
    }

    @Test
    fun backWhileASaveRunsLeavesWhenItHasLanded() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        val answer = savingEditor(h)
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        assertEquals("changed", file().editor?.draft)

        answer.complete(Unit)
        assertNull(file().editor)
        assertEquals("changed", h.host.disk.getValue("README.md"))
    }

    @Test
    fun backWhileASaveRunsThatFailsKeepsTheTextAndSaysSo() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        val answer = savingEditor(h)
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        h.host.readOnly = true
        answer.complete(Unit)
        assertEquals("changed", file().editor?.draft)
        assertEquals("Couldn't save: read only", file().editor?.error)
        assertFalse(file().editor!!.confirmLeave)
    }

    @Test
    fun wordsTypedAfterBackStayOpenWhenTheSaveLands() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        val answer = savingEditor(h)
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        h.vm.onFile(readme, FileViewEvent.Draft("changed again"))
        answer.complete(Unit)
        assertEquals("changed again", file().editor?.draft)
        assertEquals(SaveState.Dirty, file().editor?.save)
    }

    @Test
    fun aSecondBackWhileASaveRunsAsks() = runTest(main.dispatcher) {
        val h = harness()
        val file = watch(h.vm.file(readme))
        savingEditor(h)
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        h.vm.onFile(readme, FileViewEvent.CloseEditor)
        assertTrue(file().editor!!.confirmLeave)
    }

    private val Harness.ui get() = vm.state.value

    private fun Harness.tick(name: String) = vm.onEvent(FilesEvent.TickFile(ui.changes.rows.single { it.name == name }))

    /** The tab goes away and comes back. */
    private fun Harness.look() = vm.open()

    @Test
    fun theTabOpensOnChangesOnlyWhenThereAreAny() = runTest(main.dispatcher) {
        assertEquals(FilesSegment.Files, harness().ui.segment)

        val h = harness(api = FakeWorkspaceApi().apply { disk["README.md"] = "edited" })
        assertEquals(FilesSegment.Changes, h.ui.segment)
        assertEquals(1, h.ui.changeCount)

        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Files))
        h.look()
        assertEquals("a choice stays", FilesSegment.Files, h.ui.segment)
    }

    @Test
    fun aPagePickedWhileGitIsStillReadStays() = runTest(main.dispatcher) {
        val changed = FakeWorkspaceApi().apply { disk["README.md"] = "edited" }
        val h = harness(api = changed)
        val answer = CompletableDeferred<Unit>()
        h.host.beforeStatus = { answer.await() }
        h.look()
        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Files))
        answer.complete(Unit)
        assertEquals(FilesSegment.Files, h.ui.segment)

        val fromAChat = harness(api = changed)
        fromAChat.vm.show(FilesSegment.Files)
        fromAChat.look()
        assertEquals("the page another tab asked for", FilesSegment.Files, fromAChat.ui.segment)

        val first = CompletableDeferred<Unit>()
        val inAFolder = harness(api = FakeWorkspaceApi().apply {
            disk["README.md"] = "edited"
            beforeStatus = { first.await() }
        })
        inAFolder.vm.onEvent(FilesEvent.Open(inAFolder.ui.tree.rows.single { it.name == "docs" }))
        first.complete(Unit)
        assertEquals("a folder opened before the first answer", FilesSegment.Files, inAFolder.ui.segment)
    }

    @Test
    fun aCommitHoldsTheTickedFilesThenTheButtonPushes() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "# Alpha\n\nEdited.\n"
        h.host.disk["docs/guide.md"] = "# Guide\n\nEdited.\n"
        h.host.disk["notes.md"] = "mine"
        h.look()
        assertEquals(listOf("README.md", "guide.md", "notes.md"), h.ui.changes.rows.map { it.name })
        assertEquals("nothing is staged, so everything goes in", 3, h.ui.changes.ticked)
        assertEquals(GitAction.Commit(enabled = false), h.ui.changes.action)

        h.tick("notes.md")
        assertEquals(2, h.ui.changes.ticked)
        h.vm.onEvent(FilesEvent.Message("Edit the docs\n\nThey were old."))
        assertEquals(GitAction.Commit(enabled = true), h.ui.changes.action)
        val initial = h.host.commits.last()

        h.vm.onEvent(FilesEvent.Commit)
        assertEquals(listOf(Triple("Edit the docs", "They were old.", initial.hash)), h.host.commitCalls.toList())
        assertEquals("notes.md" in h.host.commits.last().tree, false)
        assertEquals("# Guide\n\nEdited.\n", h.host.commits.last().tree["docs/guide.md"])
        assertEquals("Committed to main", h.ui.toast?.text)
        assertEquals("", h.ui.changes.message)
        assertEquals("main, 1 ahead", h.ui.changes.branchLine)
        assertEquals(listOf("notes.md"), h.ui.changes.rows.map { it.name })
        assertEquals("the file left behind is ticked for the next one", Tick.In, h.ui.changes.rows.single().tick)
        assertEquals(GitAction.Push("Push 1", "Push 1 commit", enabled = true), h.ui.changes.action)

        h.vm.onEvent(FilesEvent.History)
        assertEquals(FilesNav.OpenHistory, h.navs.last())
        h.vm.loadHistory()
        val top = h.vm.history.value.rows.first()
        assertEquals("Edit the docs", top.subject)
        assertTrue(top.isHead)

        h.vm.onEvent(FilesEvent.Push)
        assertEquals("Pushed to origin", h.ui.toast?.text)
        assertEquals("main", h.ui.changes.branchLine)
        assertEquals(GitAction.Commit(enabled = false), h.ui.changes.action)
    }

    @Test
    fun whatIsStagedOnTheComputerIsTheChoiceAndAllAndNoneMoveTheRest() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["docs/guide.md"] = "staged"
        h.host.stage(root, "docs/guide.md")
        h.host.disk["docs/guide.md"] = "staged, and more"
        h.host.disk["notes.md"] = "mine"
        h.look()
        fun ticks() = h.ui.changes.rows.associate { it.name to it.tick }
        assertEquals(mapOf("README.md" to Tick.Out, "guide.md" to Tick.Part, "notes.md" to Tick.Out), ticks())
        assertEquals("staged in part", h.ui.changes.rows.single { it.name == "guide.md" }.note)

        assertEquals(Tick.In, h.ui.changes.tickAll)
        h.vm.onEvent(FilesEvent.TickAll(Tick.In))
        assertEquals(mapOf("README.md" to Tick.In, "guide.md" to Tick.Part, "notes.md" to Tick.In), ticks())
        assertEquals(Tick.Out, h.ui.changes.tickAll)
        h.vm.onEvent(FilesEvent.TickAll(Tick.Out))
        assertEquals(mapOf("README.md" to Tick.Out, "guide.md" to Tick.Part, "notes.md" to Tick.Out), ticks())

        h.vm.onEvent(FilesEvent.Message("The staged part"))
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals("staged", h.host.commits.last().tree["docs/guide.md"])
        assertEquals("staged, and more", h.host.disk["docs/guide.md"])
    }

    @Test
    fun aRefusedCommitKeepsTheMessageAndTheTicks() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["notes.md"] = "mine"
        h.look()
        h.tick("notes.md")
        h.host.commitFailure = WorkspaceResult.Failed("GIT_ERROR", "lint failed")
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals(GitTrouble("Couldn't commit.\nlint failed"), h.ui.changes.trouble)
        assertEquals("Edit", h.ui.changes.message)
        assertEquals(mapOf("README.md" to Tick.In, "notes.md" to Tick.Out), h.ui.changes.rows.associate { it.name to it.tick })
        assertNull(h.ui.toast)

        h.host.commitFailure = null
        h.vm.onEvent(FilesEvent.Commit)
        assertNull(h.ui.changes.trouble)
        assertEquals("edited", h.host.commits.last().tree["README.md"])
        assertFalse("notes.md" in h.host.commits.last().tree)
    }

    private fun Harness.ticks() = ui.changes.rows.associate { it.name to it.tick }

    private suspend fun Harness.staged() = (host.status(root) as WorkspaceResult.Ok).value.filter { it.staged }.map { it.path }

    @Test
    fun aFileThatArrivesAfterTheFirstTickStaysOut() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["docs/guide.md"] = "edited"
        h.look()
        h.vm.onEvent(FilesEvent.TickAll(Tick.Out))
        h.tick("README.md")
        h.host.disk["agent.md"] = "written by an agent"
        h.look()
        assertEquals(mapOf("README.md" to Tick.In, "agent.md" to Tick.Out, "guide.md" to Tick.Out), h.ticks())

        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals(mapOf("README.md" to "edited", "docs/guide.md" to "# Guide\n"), h.host.commits.last().tree)
    }

    @Test
    fun oneTapLeavesTheOtherTicksAsTheyWere() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["docs/guide.md"] = "edited"
        h.host.disk["notes.md"] = "mine"
        h.look()
        h.tick("notes.md")
        assertEquals(mapOf("README.md" to Tick.In, "guide.md" to Tick.In, "notes.md" to Tick.Out), h.ticks())
    }

    @Test
    fun anUntickedFileStaysOutWhenItIsDeleted() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["docs/guide.md"] = "edited"
        h.look()
        h.tick("README.md")
        h.host.disk.remove("README.md")
        h.look()
        assertEquals(mapOf("README.md" to Tick.Out, "guide.md" to Tick.In), h.ticks())
    }

    @Test
    fun aCleanFolderStartsTheTicksAgain() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["notes.md"] = "mine"
        h.look()
        h.tick("notes.md")
        h.host.disk.remove("notes.md")
        h.look()
        h.host.disk["README.md"] = "edited"
        h.look()
        assertEquals(mapOf("README.md" to Tick.In), h.ticks())
    }

    @Test
    fun aCommitStopsWhenTheComputerIsOnAnotherBranch() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.host.branch = "feature"
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals(1, h.host.commits.size)
        assertEquals(emptyList<String>(), h.staged())
        assertEquals("feature", h.ui.changes.branchLine)
        assertEquals(GitTrouble("studio-mac is on feature now, so nothing was committed."), h.ui.changes.trouble)
        assertEquals("Edit", h.ui.changes.message)

        h.vm.onEvent(FilesEvent.Commit)
        assertEquals("Committed to feature", h.ui.toast?.text)
    }

    @Test
    fun aPushStopsWhenTheComputerIsOnAnotherBranch() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.onEvent(FilesEvent.Commit)
        h.host.branch = "feature"
        h.host.hasUpstream = false
        h.vm.onEvent(FilesEvent.Push)
        assertEquals(0, h.host.pushed)
        assertFalse(h.host.hasUpstream)
        assertEquals("feature, 1 ahead", h.ui.changes.branchLine)
        assertEquals(GitTrouble("studio-mac is on feature now, so nothing was pushed."), h.ui.changes.trouble)

        h.vm.onEvent(FilesEvent.Push)
        assertEquals("Published feature", h.ui.toast?.text)
    }

    @Test
    fun nothingIsStagedWhileTheRootOfTheRepositoryIsUnknown() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi().apply {
            disk["README.md"] = "edited"
            diffStatFailure = WorkspaceResult.Failed("GIT_DIFF_STAT_ERROR", "timed out")
        })
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals(1, h.host.commits.size)
        assertEquals(emptyList<String>(), h.staged())
        assertEquals(GitTrouble("studio-mac did not say where this repository starts, so nothing was committed."), h.ui.changes.trouble)

        h.host.diffStatFailure = null
        h.look()
        h.vm.onEvent(FilesEvent.Commit)
        assertEquals("Committed to main", h.ui.toast?.text)
    }

    @Test
    fun aRefusedPushLeadsToATerminalInTheProject() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.onEvent(FilesEvent.Commit)
        h.host.pushFailure = "! [rejected] main -> main (non-fast-forward)"
        h.vm.onEvent(FilesEvent.Push)
        assertEquals(GitTrouble("Origin has commits that main does not have. Pull them on studio-mac, then push again.", GitHelp.Terminal), h.ui.changes.trouble)
        assertEquals("Push 1", (h.ui.changes.action as GitAction.Push).label)

        h.vm.onEvent(FilesEvent.Help(GitHelp.Terminal))
        assertEquals(FilesNav.OpenTerminal(root), h.navs.last())

        h.host.behind = 1
        h.look()
        assertNull("the branch moved, so the reason is old", h.ui.changes.trouble)
    }

    @Test
    fun aNewBranchIsPublished() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi().apply { hasUpstream = false; branch = "feat/x" })
        assertEquals("feat/x", h.ui.changes.branchLine)
        assertEquals(GitAction.Push("Publish", "Publish feat/x", enabled = true), h.ui.changes.action)
        h.vm.onEvent(FilesEvent.Push)
        assertEquals("Published feat/x", h.ui.toast?.text)
        assertNull(h.ui.changes.action)
    }

    @Test
    fun aComputerThatGoesAwayLeavesWhatWasReadAndTurnsTheActionsOff() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        h.vm.onEvent(FilesEvent.Message("Edit"))
        h.vm.loadHistory()
        backgroundScope.launch { h.vm.follow() }

        h.sessions.setLink(LinkState.Offline)
        h.host.readFailure = WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer.")
        h.look()
        assertTrue(h.ui.away)
        assertFalse(h.ui.canWrite)
        assertNull("away is not read-only", h.ui.readOnlyReason)
        assertEquals(LoadPhase.Ready, h.ui.changes.phase)
        assertEquals(listOf("README.md"), h.ui.changes.rows.map { it.name })
        assertEquals("Edit", h.ui.changes.message)
        assertEquals(LoadPhase.Ready, h.ui.tree.phase)
        assertEquals(setOf("README.md", "docs"), h.ui.tree.rows.map { it.name }.toSet())
        h.vm.loadHistory()
        assertEquals(listOf("Initial commit"), h.vm.history.value.rows.map { it.subject })

        val before = h.navs.size
        h.vm.onEvent(FilesEvent.Open(h.ui.tree.rows.single { it.name == "docs" }))
        assertEquals("You can open this when studio-mac is back.", h.ui.toast?.text)
        assertEquals("troupe-web", h.ui.tree.crumbs.last().label)
        assertEquals(before, h.navs.size)

        h.host.readFailure = null
        h.host.disk["notes.md"] = "written meanwhile"
        h.sessions.setLink(LinkState.Connected(write = true))
        assertFalse(h.ui.away)
        assertEquals(listOf("README.md", "notes.md"), h.ui.changes.rows.map { it.name })
    }

    @Test
    fun aReadWithoutAnAnswerWhileConnectedSaysThatTheListMayBeOld() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        h.host.readFailure = WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer.")
        h.look()
        assertFalse(h.ui.away)
        assertEquals(listOf("README.md"), h.ui.changes.rows.map { it.name })
        assertEquals(GitTrouble("studio-mac did not answer. This list may be old."), h.ui.changes.trouble)
        assertEquals("studio-mac did not answer. This list may be old.", h.ui.notice)

        h.host.readFailure = null
        h.look()
        assertNull(h.ui.changes.trouble)
        assertNull(h.ui.notice)
    }

    @Test
    fun anAnswerLostInADropTheHeaderDoesNotSayIsAskedAgain() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.look()
        backgroundScope.launch { h.vm.follow() }
        h.host.readFailure = WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer.")
        h.look()
        assertNotNull(h.ui.changes.trouble)
        assertNotNull(h.ui.notice)

        h.sessions.setLink(LinkState.Reconnecting(1))
        assertFalse("less than a second is not said", h.ui.away)
        val answer = CompletableDeferred<Unit>()
        h.host.readFailure = null
        h.host.beforeStatus = { answer.await() }
        h.host.disk["notes.md"] = "written meanwhile"
        h.sessions.setLink(LinkState.Connected(write = true))
        assertNull("gone before the answer", h.ui.changes.trouble)
        assertNull(h.ui.notice)

        answer.complete(Unit)
        assertEquals(listOf("README.md", "notes.md"), h.ui.changes.rows.map { it.name })
    }

    @Test
    fun nothingIsReadWithTheAppInTheBackAndOnceWhenItComesBack() = runTest(main.dispatcher) {
        val h = harness()
        var reads = 0
        h.host.beforeStatus = { reads++ }
        val front = backgroundScope.launch { h.vm.follow() }
        assertEquals("opening read it", 0, reads)

        front.cancel()
        h.host.disk["README.md"] = "edited"
        h.sessions.setLink(LinkState.Offline)
        h.sessions.setLink(LinkState.Connected(write = true))
        assertEquals(0, reads)
        assertEquals(0, h.ui.changeCount)

        backgroundScope.launch { h.vm.follow() }
        assertEquals(1, reads)
        assertEquals(listOf("README.md"), h.ui.changes.rows.map { it.name })
    }

    @Test
    fun aComputerThatWasNeverReadWaitsWithoutAnError() = runTest(main.dispatcher) {
        val api = FakeWorkspaceApi().apply {
            disk["README.md"] = "edited"
            readFailure = WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer.")
        }
        val h = harness(link = LinkState.Offline, api = api)
        backgroundScope.launch { h.vm.follow() }
        assertEquals(LoadPhase.Loading, h.ui.tree.phase)
        assertEquals(LoadPhase.Loading, h.ui.changes.phase)
        assertNull(h.ui.segment)

        api.readFailure = null
        h.sessions.setLink(LinkState.Connected(write = true))
        assertEquals(FilesSegment.Changes, h.ui.segment)
        assertEquals(LoadPhase.Ready, h.ui.changes.phase)
    }

    @Test
    fun anOlderComputerSaysWhyThereAreNoFiles() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi().apply { readFailure = WorkspaceResult.Failed("not_implemented", "unknown request type") })
        val old = LoadPhase.Failed("studio-mac runs an older Troupe. Update it to see its files here.")
        assertEquals(FilesSegment.Files, h.ui.segment)
        assertEquals(old, h.ui.tree.phase)
        assertEquals(old, h.ui.changes.phase)
    }

    @Test
    fun aFolderWithoutGitShowsItsFiles() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi(isRepo = false))
        assertEquals(FilesSegment.Files, h.ui.segment)
        assertEquals(LoadPhase.Ready, h.ui.tree.phase)
        assertEquals(LoadPhase.Failed(FilesMapping.NOT_A_REPO), h.ui.changes.phase)
    }

    @Test
    fun anAnswerForAnotherProjectIsNotShown() = runTest(main.dispatcher) {
        val h = harness()
        val slow = CompletableDeferred<Unit>()
        h.host.disk["README.md"] = "edited"
        h.host.beforeStatus = { slow.await() }
        h.look()
        h.vm.onEvent(FilesEvent.Message("For the web project"))
        h.sessions.workspace.value = null
        slow.complete(Unit)
        assertEquals(LoadPhase.NoProject, h.ui.changes.phase)
        assertEquals(0, h.ui.changeCount)

        h.host.beforeStatus = {}
        h.sessions.workspace.value = FakeWorkspace(files = h.host)
        assertEquals("the message waits with its project", "For the web project", h.ui.changes.message)
        assertEquals(1, h.ui.changeCount)
    }

    @Test
    fun aNewFileFromTheMenuGoesToTheFiles() = runTest(main.dispatcher) {
        val h = harness(api = FakeWorkspaceApi().apply { disk["README.md"] = "edited" })
        assertEquals(FilesSegment.Changes, h.ui.segment)
        h.vm.onEvent(FilesEvent.StartCreate(NewEntry.File))
        assertEquals(FilesSegment.Files, h.ui.segment)
        assertEquals(NewEntry.File, h.ui.tree.creating)
        h.vm.onEvent(FilesEvent.Create(NewEntry.File, "notes.md"))
        assertEquals("", h.host.disk["notes.md"])
        assertEquals(FilesNav.OpenFile("$root/notes.md"), h.navs.last())
    }

    @Test
    fun theDiffsGoThroughTheOneList() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "edited"
        h.host.disk["docs/guide.md"] = "staged"
        h.host.stage(root, "docs/guide.md")
        h.look()
        val rows = h.ui.changes.rows
        h.vm.onEvent(FilesEvent.OpenChange(rows.single { it.name == "guide.md" }))
        assertEquals(FilesNav.OpenChange("docs/guide.md", staged = true), h.navs.last())
        assertEquals(false, h.vm.showsStaged("README.md"))

        var diff: FileDiffUiState? = null
        backgroundScope.launch { h.vm.gitDiff("README.md", staged = false).collect { diff = it } }
        assertEquals(2, diff?.total)
        assertEquals("docs/guide.md", listOfNotNull(diff?.previous, diff?.next).single())
    }

    @Test
    fun aFileStagedInPartThatGoesInWholeShowsBothItsDiffs() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "first half"
        h.host.stage(root, "README.md")
        h.host.disk["README.md"] = "first half\nsecond half"
        h.look()
        var diff: FileDiffUiState? = null
        backgroundScope.launch { h.vm.gitDiff("README.md", staged = false).collect { diff = it } }
        assertEquals(listOf("Staged", "Not staged"), diff?.labels)
        assertEquals(
            listOf(listOf("first half"), listOf("first half", "second half")),
            diff?.edits?.map { hunks -> hunks.flatMap { it.lines }.filter { it.type == DiffLineType.Added }.map { it.text } },
        )

        backgroundScope.launch { h.vm.gitDiff("README.md", staged = true).collect { diff = it } }
        assertEquals(1, diff?.edits?.size)
        assertEquals(emptyList<String>(), diff?.labels)
    }

    @Test
    fun aCommitShowsItsFilesAndExpandsADiff() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "# Alpha\n\nEdited.\n"
        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Changes))
        h.vm.onEvent(FilesEvent.Message("Edit the readme"))
        h.vm.onEvent(FilesEvent.Commit)
        val hash = h.host.commits.last().hash

        var commit: CommitUiState? = null
        backgroundScope.launch { h.vm.commit(hash).collect { commit = it } }
        assertEquals("Edit the readme", commit?.subject)
        assertEquals(listOf("README.md"), commit?.files?.map { it.path })

        h.vm.onCommit(hash, CommitEvent.Toggle("README.md"))
        assertEquals("README.md", commit?.expanded)
        assertTrue(commit?.expandedLines.orEmpty().isNotEmpty())

        h.vm.onCommit(hash, CommitEvent.OpenFull("README.md"))
        assertEquals(FilesNav.OpenCommitDiff(hash, "README.md"), h.navs.last())
    }

    @Test
    fun aBranchSwitchIsToldOnceTheComputerIsOnIt() = runTest(main.dispatcher) {
        val h = harness()
        assertEquals(emptyList<FilesNav>(), h.navs)
        h.vm.onEvent(FilesEvent.SwitchBranch("feature"))
        assertEquals("feature", h.host.branch)
        assertEquals(listOf<FilesNav>(FilesNav.BranchChanged), h.navs)
        h.vm.onEvent(FilesEvent.Refresh)
        assertEquals(listOf<FilesNav>(FilesNav.BranchChanged), h.navs)
    }

    @Test
    fun aReadOnlyComputerSaysSoAndCannotCommit() = runTest(main.dispatcher) {
        val h = harness(link = LinkState.Connected(write = false))
        h.host.disk["README.md"] = "edited"
        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Changes))
        assertEquals(FilesMapping.READ_ONLY, h.vm.state.value.readOnlyReason)
        assertFalse(h.vm.state.value.canWrite)
    }

    @Test
    fun aRefusedWriteTurnsTheTabReadOnly() = runTest(main.dispatcher) {
        val h = harness()
        h.host.readOnly = true
        val file = watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Edit)
        h.vm.onFile(readme, FileViewEvent.Draft("x"))
        h.vm.onFile(readme, FileViewEvent.Save)
        assertEquals(SaveState.Dirty, file().editor?.save)
        assertNotNull(file().editor?.error)
        assertEquals(FilesMapping.READ_ONLY, h.vm.state.value.readOnlyReason)
    }

    @Test
    fun mentionStartsAChatWithTheFilePicked() = runTest(main.dispatcher) {
        val h = harness()
        watch(h.vm.file(readme))
        h.vm.onFile(readme, FileViewEvent.Mention)
        assertEquals(FilesNav.Mention("p-web", FileMention("README.md", readme)), h.navs.last())
    }

    @Test
    fun aMentionedFolderStaysAFolder() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(FilesEvent.Mention(h.vm.state.value.tree.rows.single { it.name == "docs" }))
        val file = (h.navs.last() as FilesNav.Mention).file
        assertEquals(FileMention("docs/", "$root/docs/"), file)
        assertTrue(file.isFolder)
    }

    @Test
    fun aDuplicateGetsAFreeCopyName() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(FilesEvent.Duplicate(h.vm.state.value.tree.rows.single { it.name == "README.md" }))
        assertTrue("README copy.md" in h.host.disk)
        assertTrue(h.vm.state.value.tree.rows.any { it.name == "README copy.md" })
    }

    @Test
    fun noProjectShowsTheNoProjectState() = runTest(main.dispatcher) {
        val sessions = FakeSessions(null)
        val vm = FilesViewModel(sessions)
        backgroundScope.launch { vm.state.collect {} }
        vm.open()
        assertEquals(LoadPhase.NoProject, vm.state.value.tree.phase)
    }

    @Test
    fun aProjectWithoutAFolderIsNotNoProject() = runTest(main.dispatcher) {
        val h = harness()
        val workspace = h.sessions.workspace.value as FakeWorkspace
        val all = workspace.projects.value
        workspace.projects.value = all.copy(projects = all.projects.map { if (it.id == all.activeProjectId) it.copy(path = null) else it })
        assertEquals(LoadPhase.NoFolder, h.vm.state.value.tree.phase)
        assertEquals(LoadPhase.NoFolder, h.vm.state.value.changes.phase)
        workspace.projects.value = all.copy(activeProjectId = null)
        assertEquals(LoadPhase.NoProject, h.vm.state.value.tree.phase)
    }

    @Test
    fun aCommitMessageOutlivesTheApp() = runTest(main.dispatcher) {
        val temp = TemporaryFolder().apply { create() }
        val api = FakeWorkspaceApi()
        fun open(): FilesViewModel {
            val keeper = DraftKeeper(FileDraftStore(temp.root.toOkioPath(), clock = { 0L }, io = main.dispatcher), backgroundScope)
            val vm = FilesViewModel(FakeSessions(FakeWorkspace(files = api)), clock = { 0L }, drafts = keeper)
            backgroundScope.launch { vm.state.collect {} }
            vm.open()
            runCurrent()
            return vm
        }
        open().onEvent(FilesEvent.Message("Edit the docs"))
        advanceTimeBy(1_000)
        assertEquals("Edit the docs", open().state.value.changes.message)
        temp.delete()
    }
}
