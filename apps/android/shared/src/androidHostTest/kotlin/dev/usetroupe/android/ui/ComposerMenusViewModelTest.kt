package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.isPromptSentinel
import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistFailure
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.composer.InlineMenu
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.SlashRow
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.MutableStateFlow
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
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = main.dispatcher, mediaLoader = mediaOf())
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
        assertEquals("read ${guide.token.raw}", ws.submitted.single().third)
        val wire = ws.submittedBlocks.single()!!.wire
        assertEquals(ContentBlock.Text("read (guide.md)"), wire.first())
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
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals(listOf<SlashRow>(SlashRow.Item(SlashItem.Skill(skill.name, skill.description, skill.path))), vm.state.value.assist.sheetSections.flatMap { it.rows })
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
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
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
        assertEquals(listOf("docs/guide.md"), found.files.map { it.path })
    }

    @Test
    fun aQuickChatSaysItHasNoFolderAndAPickedProjectSearches() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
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
        val found = (vm.state.value.menu as InlineMenu.Mention).search as FileSearch.Done
        assertEquals("in the picked project's folder", listOf("/src/troupe-web/docs/guide.md"), found.files.map { it.absPath })
    }

    @Test
    fun anotherProjectNeverListsThisOnesSkills() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { files.skillList = listOf(skill) }
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        assertEquals(listOf(skill), vm.state.value.assist.skills)

        val answer = CompletableDeferred<Unit>()
        val billing = AgentSkill("invoices", "write an invoice", "project", "/src/billing-api/.agents/skills/invoices/SKILL.md")
        ws.files.beforeSkills = { answer.await() }
        ws.files.skillList = listOf(billing)
        vm.onEvent(LauncherEvent.PickProject("p-api"))
        runCurrent()
        assertEquals("while the new project's are read", emptyList<AgentSkill>(), vm.state.value.assist.skills)
        answer.complete(Unit)
        runCurrent()
        assertEquals(listOf(billing), vm.state.value.assist.skills)
    }

    /** "Mention in chat" in the Files tab. */
    @Test
    fun aFileMentionedFromFilesIsAPillAndSendsItsLink() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        val guide = FileMention("docs/guide.md", "/src/troupe-web/docs/guide.md")
        vm.mention("p-web", guide)
        runCurrent()
        val draft = vm.state.value.draft
        assertEquals("guide.md ", draft.text)
        assertEquals(guide.token, draft.tokens.single().token)

        vm.onEvent(LauncherEvent.DraftChanged(draft.withText("guide.md is out of date")))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        val wire = ws.newChatBlocks.single()!!.wire
        assertEquals(ContentBlock.Text("(guide.md) is out of date"), wire.first())
        assertEquals("file:///src/troupe-web/docs/guide.md", (wire.last() as ContentBlock.ResourceLink).uri)
    }

    private val command = "\uE004review\uE005"
    private val skillPill = "\uE000bmad-build\uE001\uE002\u2007\uE003"

    private fun FakeWorkspace.says(display: String) {
        val user = TranscriptItem.UserMessage("turn:t9", 90, TurnId("t9"), listOf(ContentBlock.Text(display)), display)
        transcript("c1", transcriptOf("c1").value.copy(items = listOf(user)))
    }

    private val photo = ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")

    private fun FakeWorkspace.saysWithPhoto(display: String, skillPaths: Map<String, String> = emptyMap()) {
        val blocks = listOf(ContentBlock.Text(display), photo)
        val user = TranscriptItem.UserMessage("turn:t9", 90, TurnId("t9"), blocks, display, skillPaths = skillPaths)
        transcript("c1", transcriptOf("c1").value.copy(items = listOf(user)))
    }

    private fun text(value: String): List<ContentBlock> = listOf(ContentBlock.Text(value))

    @Test
    fun editAndResendSendsTheSamePillsAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        vm.onTranscript(TranscriptEvent.Edit("t9", "$command the diff"))
        runCurrent()
        assertEquals("/review the diff", vm.composer.value.draft.text)
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals(PromptBlocks(text("/review the diff"), text("$command the diff")), ws.submittedBlocks.single())
    }

    @Test
    fun editBringsThePhotoBackAndSendsItAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            saysWithPhoto("what is this")
        }
        val vm = openChat(ws)
        vm.onTranscript(TranscriptEvent.Edit("t9", "what is this"))
        runCurrent()
        assertTrue(vm.composer.value.draft.attachments.single() is PendingAttachment.Image)
        vm.onComposer(ComposerEvent.DraftChanged(vm.composer.value.draft.withText("and what is that")))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals(PromptBlocks(text("and what is that") + photo), ws.submittedBlocks.single())
    }

    @Test
    fun retrySendsThePhotoAndTheSkillOfAPromptAnotherAppSent() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            saysWithPhoto("$skillPill now", skillPaths = mapOf("bmad-build" to skill.path))
        }
        val vm = openChat(ws)
        vm.onTranscript(TranscriptEvent.Retry("t9"))
        runCurrent()
        val sent = ws.submittedBlocks.single()!!
        assertEquals(text("# Agent Skills\n\nbmad-build: ${skill.path}\n\n---\n\n(bmad-build) now") + photo, sent.wire)
        assertEquals(text("$skillPill now") + photo, sent.display)
    }

    @Test
    fun aQueuedPhotoSaysSo() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        (ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>).value =
            PromptState(running = true, queued = listOf(QueuedPrompt("q1", "", 1, PromptBlocks(listOf(photo)))))
        runCurrent()
        assertEquals("Photo", vm.composer.value.queue.single().summary)
    }

    @Test
    fun theQueueShowsWordsAndEditBringsThePillsBack() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        val display = "$command the whole of a prompt that is a good deal longer than the eighty characters its row shows\nand a second line"
        val queued = QueuedPrompt("q1", display, 1, PromptBlocks(text("wire"), text(display)))
        (ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>).value = PromptState(running = true, queued = listOf(queued))
        runCurrent()
        val row = vm.composer.value.queue.single()
        assertTrue(row.summary.startsWith("/review the whole"))
        assertTrue(row.summary.none(::isPromptSentinel))
        vm.onComposer(ComposerEvent.EditQueued("q1"))
        runCurrent()
        assertEquals(display, vm.composer.value.draft.displayText())
    }

    @Test
    fun retrySendsTheCommandsWireAndKeepsTheBubble() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            says("$command the diff")
        }
        val vm = openChat(ws)
        vm.onTranscript(TranscriptEvent.Retry("t9"))
        runCurrent()
        assertEquals(PromptBlocks(text("/review the diff"), text("$command the diff")), ws.submittedBlocks.single())
    }

    @Test
    fun aSkillWithNoPathStopsTheSendAndKeepsTheDraft() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = openChat(ws)
        vm.onTranscript(TranscriptEvent.Edit("t9", "$skillPill now"))
        runCurrent()
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertTrue(ws.submittedBlocks.isEmpty())
        assertEquals("$skillPill now", vm.composer.value.draft.displayText())
        assertEquals("Skill 'bmad-build' is missing a path", (vm.composer.value.notice as ComposerNotice.TurnError).message)
    }

    @Test
    fun newChatSendsAPickedSkillThroughTheSameComposer() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { files.skillList = listOf(skill) }
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        vm.onEvent(LauncherEvent.DraftChanged(ComposerDraft("/bm")))
        runCurrent()
        val menu = vm.state.value.menu as InlineMenu.Slash
        val row = menu.rows.filterIsInstance<SlashRow.Item>().single()
        vm.onEvent(LauncherEvent.Assist(AssistEvent.PickSlash(row.item, menu.trigger)))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        val blocks = ws.newChatBlocks.single()!!
        assertEquals(text("# Agent Skills\n\nbmad-build: ${skill.path}\n\n---\n\n(bmad-build)"), blocks.wire)
        assertEquals(text("$skillPill "), blocks.display)
    }

    @Test
    fun aMentionFromFilesGoesAfterWhatIsAlreadyInTheDraft() = runTest(main.dispatcher) {
        val vm = LauncherViewModel(FakeSessions(FakeWorkspace()), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        val guide = FileMention("docs/guide.md", "/src/troupe-web/docs/guide.md")
        val readme = FileMention("README.md", "/src/troupe-web/README.md")
        val photo = PendingAttachment.Image("p1", "shot.jpg", "image/jpeg", "aGk=")
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Assist(AssistEvent.Attach(photo)))
        runCurrent()
        vm.onEvent(LauncherEvent.DraftChanged(vm.state.value.draft.withText("Compare")))
        runCurrent()
        vm.mention("p-web", guide)
        runCurrent()
        assertEquals("Compare guide.md ", vm.state.value.draft.text)
        vm.mention("p-web", readme)
        runCurrent()
        val draft = vm.state.value.draft
        assertEquals("Compare guide.md README.md ", draft.text)
        assertEquals(listOf(guide.token, readme.token), draft.tokens.map { it.token })
        assertEquals("the caret is ready to type on", draft.text.length, draft.caret)
        assertEquals(listOf<PendingAttachment>(photo), draft.attachments)
    }

    @Test
    fun aMentionAfterAnotherProjectWasPickedKeepsBothLinks() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.mention("p-web", FileMention("docs/guide.md", "/src/troupe-web/docs/guide.md"))
        runCurrent()
        vm.onEvent(LauncherEvent.DraftChanged(vm.state.value.draft.withText("guide.md should match")))
        runCurrent()
        vm.onEvent(LauncherEvent.PickProject("p-api"))
        vm.mention("p-api", FileMention("README.md", "/src/billing-api/README.md"))
        runCurrent()
        assertEquals("p-api", vm.state.value.projectId)
        assertEquals("guide.md should match README.md ", vm.state.value.draft.text)

        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals("p-api", ws.newChats.single().first?.id?.value)
        val wire = ws.newChatBlocks.single()!!.wire
        assertEquals(ContentBlock.Text("(guide.md) should match (README.md)"), wire.first())
        assertEquals(
            listOf("file:///src/troupe-web/docs/guide.md", "file:///src/billing-api/README.md"),
            wire.filterIsInstance<ContentBlock.ResourceLink>().map { it.uri },
        )
    }

    @Test
    fun theTitleAndTheNewChatDraftNeverShowAPillsHiddenCharacters() {
        val draft = ChatMapping.newChatDraft("$command it", "$command the diff with $skillPill")!!
        assertEquals("Pick up from the chat \"/review it\". Its last prompt was:\n\n> /review the diff with (bmad-build)\n\n", draft)
    }

    /** What was said in c3, "Billing webhook retries" of another project. */
    private fun FakeWorkspace.saidInWebhooks() {
        tails["c3"] = TranscriptModel(
            chatId = SessionId("c3"),
            items = listOf(
                TranscriptItem.UserMessage("turn:t1", 1, TurnId("t1"), listOf(ContentBlock.Text("retry it twice")), "retry it twice"),
                TranscriptItem.AssistantText("m1", 2, "m1", "Done, with a delay.", streaming = false),
            ),
            lastSeq = 2,
        )
    }

    private val webhooks = ChatMention("c3", "Billing webhook retries", "billing-api")

    private val webhooksEnvelope = "<termul-conversation id=\"c3\" title=\"Billing webhook retries\">\n" +
        "Transcript of the Troupe chat \"Billing webhook retries\" with Claude Code, attached by the user as context.\n\n" +
        "User: retry it twice\nAgent: Done, with a delay.\n</termul-conversation>"

    @Test
    fun aChatCanNameEveryOtherChatNewestFirst() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            live("c1")
            chats.value += Fixtures.chat("c5", "Old one", ageMs = 1_000).copy(archivedAt = Fixtures.NOW)
        }
        val vm = openChat(ws)
        assertEquals(
            listOf(ChatMention("c4", "Quick question about regex", "Quick chat"), ChatMention("c2", "Add dark mode to settings", "troupe-web"), webhooks),
            vm.composer.value.assist.chats,
        )
    }

    @Test
    fun aNamedChatGoesWithWhatWasSaidInIt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1"); saidInWebhooks() }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("go on from @webhook")))
        runCurrent()
        val found = (vm.composer.value.menu as InlineMenu.Mention).chats
        assertEquals(listOf(webhooks), found)
        vm.onComposer(ComposerEvent.Assist(AssistEvent.PickChat(found.single())))
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        val blocks = ws.submittedBlocks.single()!!
        assertEquals(
            listOf(ContentBlock.Text("go on from (conversation: Billing webhook retries [termul-chat:c3])"), ContentBlock.Text(webhooksEnvelope)),
            blocks.wire,
        )
        assertEquals("the bubble keeps the pill", listOf(ContentBlock.Text("go on from ${webhooks.token.raw} ")), blocks.display)
    }

    @Test
    fun aComputerThatDoesNotAnswerForTheNamedChatHoldsTheMessageForEightSeconds() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1"); beforeTail = { awaitCancellation() } }
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.Assist(AssistEvent.PickChat(webhooks)))
        vm.onComposer(ComposerEvent.Send)
        advanceTimeBy(7_900)
        runCurrent()
        assertTrue(ws.submittedBlocks.isEmpty())
        advanceTimeBy(200)
        runCurrent()
        assertEquals(
            listOf(ContentBlock.Text("(conversation: Billing webhook retries, transcript unavailable [termul-chat:c3])")),
            ws.submittedBlocks.single()!!.wire,
        )
    }

    @Test
    fun aNewChatCarriesTheNamedChatInItsFirstMessage() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { saidInWebhooks() }
        val vm = LauncherViewModel(FakeSessions(ws), compute = main.dispatcher)
        backgroundScope.launch { vm.state.collect {} }
        vm.open("p-web")
        runCurrent()
        vm.onEvent(LauncherEvent.Assist(AssistEvent.PickChat(vm.state.value.assist.chats.single { it.id == "c3" })))
        runCurrent()
        vm.onEvent(LauncherEvent.Launch)
        runCurrent()
        assertEquals(ContentBlock.Text(webhooksEnvelope), ws.newChatBlocks.single()!!.wire.last())
    }

    @Test
    fun theSheetListsTheChangedFilesAndItsSearchFindsTheOthers() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        ws.files.disk["src/new.ts"] = "x"
        val vm = openChat(ws)
        vm.onComposer(ComposerEvent.OpenAddSheet)
        runCurrent()
        assertEquals("nothing is read before the page opens", emptyList<FileMention>(), vm.composer.value.assist.changed)
        vm.onComposer(ComposerEvent.Assist(AssistEvent.OpenPage(AddPage.Mention)))
        runCurrent()
        assertEquals(listOf(FileMention("src/new.ts", "/src/troupe-web/src/new.ts")), vm.composer.value.assist.changed)

        vm.onComposer(ComposerEvent.Assist(AssistEvent.SheetQuery("guide")))
        advanceTimeBy(500)
        runCurrent()
        val found = vm.composer.value.assist.sheetFiles as FileSearch.Done
        assertEquals(listOf("docs/guide.md"), found.files.map { it.path })
        vm.onComposer(ComposerEvent.Assist(AssistEvent.PickFile(found.files.single())))
        runCurrent()
        assertEquals("guide.md ", vm.composer.value.draft.text)
        assertNull(vm.composer.value.sheet)
    }
}
