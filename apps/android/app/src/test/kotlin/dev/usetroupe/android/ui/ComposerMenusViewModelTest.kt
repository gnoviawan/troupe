package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistFailure
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.composer.InlineMenu
import dev.usetroupe.android.feature.chat.composer.SlashRow
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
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

/** U06 composer menus through the view models: the session's commands, skills, the file search and what a send carries. */
@OptIn(ExperimentalCoroutinesApi::class)
class ComposerMenusViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val skill = AgentSkill("bmad-build", "build a story end to end", "project", "/src/troupe-web/.agents/skills/bmad-build/SKILL.md")

    private fun TestScope.openChat(ws: FakeWorkspace): ChatViewModel {
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher)
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        return vm
    }

    @Test
    fun theChatListsItsAgentsCommandsAndTheProjectSkills() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            files.skillList = listOf(skill)
            transcript("c1", transcriptOf("c1").value.copy(commands = listOf(AvailableCommand("review", "Review the changes so far"))))
        }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("/")))
        runCurrent()
        val menu = vm.composer.value.menu as InlineMenu.Slash
        assertEquals(listOf("bmad-build", "review"), menu.rows.filterIsInstance<SlashRow.Item>().map { it.item.name })
        assertEquals("troupe-web", vm.composer.value.assist.projectName)
    }

    @Test
    fun aSkillsFailureReachesTheMenuAndTheCommandsStay() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            files.skillsFailure = WorkspaceResult.Failed(WorkspaceCodes.ROUTE_REFUSED, "only workspace routes can be sent over the socket")
            transcript("c1", transcriptOf("c1").value.copy(commands = listOf(AvailableCommand("review", "Review the changes so far"))))
        }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("/")))
        runCurrent()
        assertEquals(AssistFailure.HostTooOld, vm.composer.value.assist.skillsFailure)
        val menu = vm.composer.value.menu as InlineMenu.Slash
        assertEquals(listOf("review"), menu.rows.filterIsInstance<SlashRow.Item>().map { it.item.name })
    }

    @Test
    fun theAtMenuSearchesTheChatFolderAfterTheDebounceAndAPickSendsALink() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("read @guide")))
        runCurrent()
        assertEquals(FileSearch.Loading("guide"), (vm.composer.value.menu as InlineMenu.Mention).search)
        advanceTimeBy(500)
        runCurrent()
        val found = (vm.composer.value.menu as InlineMenu.Mention).search as FileSearch.Done
        val guide = found.files.single()
        assertEquals("/src/troupe-web/docs/guide.md", guide.absPath)

        vm.onComposer(ComposerEvent.Assist(AssistEvent.PickFile(guide)))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals("read @docs/guide.md", ws.submitted.single().third)
        val wire = ws.submittedBlocks.single()!!.wire
        assertEquals(ContentBlock.Text("read (docs/guide.md)"), wire.first())
        assertEquals("file:///src/troupe-web/docs/guide.md", (wire.last() as ContentBlock.ResourceLink).uri)
        assertTrue(vm.composer.value.draft.isBlank)
    }

    @Test
    fun aBareAtSearchesNothing() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("@")))
        advanceTimeBy(500)
        runCurrent()
        assertEquals(FileSearch.Idle, (vm.composer.value.menu as InlineMenu.Mention).search)
    }

    @Test
    fun newChatListsSkillsOnlyAndSendsAPhotoWithTheFirstPrompt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { files.skillList = listOf(skill) }
        val vm = LauncherViewModel(FakeSessions(ws))
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals(listOf<SlashItem>(SlashItem.Skill(skill.name, skill.description, skill.path)), vm.state.value.assist.sheetItems)
        assertEquals("main", vm.state.value.branch)

        val photo = PendingAttachment.Image("p1", "shot.jpg", "image/jpeg", "aGk=")
        vm.onEvent(LauncherEvent.Assist(AssistEvent.Attach(photo)))
        vm.onEvent(LauncherEvent.DraftChanged(vm.state.value.draft.withText("what is this")))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("what is this", ws.newChats.single().second)
        assertEquals(
            listOf(ContentBlock.Text("what is this"), ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")),
            ws.newChatBlocks.single()?.wire,
        )
        assertNull(ws.newChatBlocks.single()?.display)
    }

    @Test
    fun retryReadsTheSkillsAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { files.skillsFailure = WorkspaceResult.Failed("HTTP_500", "boom") }
        val vm = LauncherViewModel(FakeSessions(ws))
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals(AssistFailure.Failed, vm.state.value.assist.skillsFailure)

        ws.files.skillsFailure = null
        ws.files.skillList = listOf(skill)
        vm.onEvent(LauncherEvent.Assist(AssistEvent.RetrySkills))
        runCurrent()
        assertNull(vm.state.value.assist.skillsFailure)
        assertEquals(listOf(skill), vm.state.value.assist.skills)
    }

    @Test
    fun retrySearchesTheSameWordAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            files.searchFailure = WorkspaceResult.Failed("HTTP_500", "boom")
        }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("read @guide")))
        advanceTimeBy(500)
        runCurrent()
        assertEquals(FileSearch.Failed("guide", AssistFailure.Failed), (vm.composer.value.menu as InlineMenu.Mention).search)

        ws.files.searchFailure = null
        vm.onComposer(ComposerEvent.Assist(AssistEvent.RetrySearch))
        advanceTimeBy(500)
        runCurrent()
        val found = (vm.composer.value.menu as InlineMenu.Mention).search as FileSearch.Done
        assertEquals(listOf("docs/guide.md"), found.files.map { it.display })
    }

    @Test
    fun aQuickChatSaysItHasNoFolderAndAPickedProjectSearches() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws))
        backgroundScope.launch { vm.state.collect {} }
        vm.open(null)
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("@guide")))
        runCurrent()
        assertEquals(FileSearch.NoProject, (vm.state.value.menu as InlineMenu.Mention).search)

        vm.onEvent(LauncherEvent.Assist(AssistEvent.PickProject))
        runCurrent()
        assertEquals(LauncherSheet.Projects, vm.state.value.sheet)
        vm.onEvent(LauncherEvent.PickProject("p-web"))
        advanceTimeBy(500)
        runCurrent()
        assertNull(vm.state.value.sheet)
        assertTrue((vm.state.value.menu as InlineMenu.Mention).search is FileSearch.Done)
    }
}
