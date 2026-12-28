package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.workspace.WritePrecondition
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
import dev.usetroupe.android.feature.projects.files.FilesEvent
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.files.LoadPhase
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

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

    @Test
    fun aChangeIsStagedCommittedAndShowsInHistory() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "# Alpha\n\nEdited.\n"
        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Changes))
        val changes = h.vm.state.value.changes
        assertEquals(LoadPhase.Ready, changes.phase)
        assertEquals("main", changes.branch)
        assertEquals(listOf("README.md"), changes.unstaged.map { it.path })
        assertEquals(1, h.vm.state.value.changeCount)
        assertFalse(changes.commit.enabled)

        h.vm.onEvent(FilesEvent.Stage(changes.unstaged.single()))
        assertEquals(listOf("README.md"), h.vm.state.value.changes.staged.map { it.path })
        h.vm.onEvent(FilesEvent.Summary("Edit the readme"))
        assertTrue(h.vm.state.value.changes.commit.enabled)
        assertEquals("Commit to main", h.vm.state.value.changes.commit.label)

        h.vm.onEvent(FilesEvent.Commit)
        val after = h.vm.state.value.changes
        assertEquals("Committed to main", after.outcome?.text)
        assertFalse(after.outcome!!.failed)
        assertEquals("", after.summary)
        assertTrue(after.staged.isEmpty() && after.unstaged.isEmpty())
        assertEquals("Edit the readme", h.host.commits.last().subject)
        assertEquals("Push 1", after.push?.label)

        h.vm.onEvent(FilesEvent.History)
        assertEquals(FilesNav.OpenHistory, h.navs.last())
        h.vm.loadHistory()
        val top = h.vm.history.value.rows.first()
        assertEquals("Edit the readme", top.subject)
        assertTrue(top.isHead)

        h.vm.onEvent(FilesEvent.Push)
        assertEquals("Pushed to origin", h.vm.state.value.changes.outcome?.text)
        assertEquals("Up to date", h.vm.state.value.changes.push?.label)
    }

    @Test
    fun aCommitShowsItsFilesAndExpandsADiff() = runTest(main.dispatcher) {
        val h = harness()
        h.host.disk["README.md"] = "# Alpha\n\nEdited.\n"
        h.vm.onEvent(FilesEvent.Segment(FilesSegment.Changes))
        h.vm.onEvent(FilesEvent.StageAll)
        h.vm.onEvent(FilesEvent.Summary("Edit the readme"))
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
        h.vm.onEvent(FilesEvent.Summary("x"))
        assertFalse(h.vm.state.value.changes.commit.enabled)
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
}
