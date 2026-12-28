package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.InlineMenu
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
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
import org.junit.rules.TemporaryFolder

/** Unsent messages across the app's process death, in the chat composer and in the one Home and New chat share. */
@OptIn(ExperimentalCoroutinesApi::class)
class DraftsTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private val picture = PendingAttachment.Image("a1", "login-error.png", "image/png", "aGVsbG8=")

    /** One run of the app over the phone's files. [kill] ends it with no goodbye. */
    private inner class App(private val test: TestScope, val ws: FakeWorkspace = FakeWorkspace().apply { live("c1"); live("c2") }) {
        private val process = CoroutineScope(test.backgroundScope.coroutineContext + Job(test.backgroundScope.coroutineContext[Job]))
        val sessions = FakeSessions(ws)
        val computers = MutableStateFlow(setOf(Fixtures.HOST_A, Fixtures.HOST_B))
        val keeper = DraftKeeper(FileDraftStore(temp.root, clock = { Fixtures.NOW }, io = main.dispatcher), process)
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = keeper)
        val chat = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, starts = launcher.starts, drafts = keeper)

        init {
            keeper.follow(sessions.workspace)
            keeper.followComputers(computers)
            process.launch { launcher.state.collect {} }
            process.launch { chat.composer.collect {} }
            process.launch { chat.transcript.collect {} }
            test.runCurrent()
        }

        fun open(id: String) = then { chat.show(id) }

        fun type(text: String) = type(ComposerDraft(text))

        fun type(draft: ComposerDraft) = then { chat.onComposer(ComposerEvent.DraftChanged(draft)) }

        fun on(event: ComposerEvent) = then { chat.onComposer(event) }

        fun home(project: String?) = then { launcher.open(project) }

        fun typeHome(text: String) = then { launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft(text))) }

        val field get() = chat.composer.value.draft
        val homeField get() = launcher.state.value.draft.text

        fun then(act: () -> Unit) {
            act()
            test.runCurrent()
        }

        fun passes(ms: Long = 1_000) {
            test.advanceTimeBy(ms)
            test.runCurrent()
        }

        fun kill() = process.cancel()
    }

    @Test
    fun aChatsDraftIsThereAfterTheAppWasKilled() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c1")
        before.type(ComposerDraft("half a thought", attachments = listOf(picture)))
        before.passes()
        before.open("c2")
        before.type("for the other chat")
        before.passes()
        before.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("half a thought", after.field.text)
        assertEquals(listOf(picture), after.field.attachments)
        after.open("c2")
        assertEquals("for the other chat", after.field.text)
        after.open("c1")
        assertEquals("half a thought", after.field.text)
    }

    @Test
    fun leavingTheAppSavesTheLastWordsAtOnce() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c1")
        before.type("typed just now")
        before.then(before.keeper::flush)
        before.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("typed just now", after.field.text)
    }

    @Test
    fun aSentMessageDoesNotComeBack() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c1")
        before.type("send me")
        before.passes()
        before.on(ComposerEvent.Send)
        assertEquals(listOf("send me"), before.ws.submitted.map { it.third })
        before.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("", after.field.text)
    }

    @Test
    fun aMessageThatWasNotSentIsADraftAgain() = runTest(main.dispatcher) {
        val before = App(this)
        before.ws.submitResult = SubmitResult.Rejected("not_found", "That chat has no agent.")
        before.open("c1")
        before.type("send me")
        before.on(ComposerEvent.Send)
        before.passes()
        before.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("send me", after.field.text)
    }

    @Test
    fun editingASentMessageLeavesTheChatsDraftAlone() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type("half a thought")
        app.passes()
        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        app.passes()
        assertEquals("the sent one", app.field.text)
        app.on(ComposerEvent.CancelEdit)
        assertEquals("half a thought", app.field.text)
    }

    @Test
    fun aDraftThatComesBackOpensNoMenuUntilItsFieldIsTouched() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c1")
        before.type("Read @guide")
        before.home("p-web")
        before.typeHome("/rev")
        before.passes()
        before.kill()

        val after = App(this)
        after.open("c1")
        after.passes()
        assertEquals("Read @guide", after.field.text)
        assertNull("the chat", after.chat.composer.value.menu)
        assertEquals("no search on the computer", emptyList<String>(), after.ws.files.finds.map { it.second })
        after.home("p-web")
        assertEquals("/rev", after.homeField)
        assertNull("Home and New chat", after.launcher.state.value.menu)

        after.type(after.field.copy(selectionStart = 8, selectionEnd = 8))
        assertTrue("the caret went into the word", after.chat.composer.value.menu is InlineMenu.Mention)
        after.typeHome("/revi")
        assertTrue(after.launcher.state.value.menu is InlineMenu.Slash)
    }

    @Test
    fun leavingAChatWhileASentMessageIsEditedKeepsItsDraftOnce() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type(ComposerDraft("half a thought", attachments = listOf(picture)))
        app.passes()
        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        app.then { app.chat.show(null) }
        app.open("c1")
        assertEquals("half a thought", app.field.text)
        assertEquals(listOf(picture), app.field.attachments)

        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        app.open("c2")
        app.passes()
        app.open("c1")
        assertEquals("half a thought", app.field.text)
        app.passes()
        app.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("half a thought", after.field.text)
        assertEquals(listOf(picture), after.field.attachments)
    }

    @Test
    fun aDeletedChatsDraftGoesAndNoNewOneIsKept() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type("for a chat that goes")
        app.passes(2_000)
        app.ws.chats.value = app.ws.chats.value.filterNot { it.id.value == "c1" }
        app.passes(2_000)
        app.type("still typing in it")
        app.passes(2_000)
        assertEquals(null, app.keeper.load(DraftKey.Chat(Fixtures.HOST_A, "c1")))
        app.kill()

        // The chat goes while the app is closed.
        val other = App(this)
        other.open("c2")
        other.type("goes too")
        other.passes(2_000)
        other.kill()
        val after = App(this, FakeWorkspace(chats = Fixtures.chats.filterNot { it.id.value == "c2" }))
        after.passes(2_000)
        assertEquals(null, after.keeper.load(DraftKey.Chat(Fixtures.HOST_A, "c2")))
    }

    @Test
    fun homeKeepsOneDraftForEachProject() = runTest(main.dispatcher) {
        val before = App(this)
        before.home("p-web")
        before.typeHome("for the web app")
        before.passes()
        before.kill()

        val after = App(this)
        assertEquals("", after.homeField)
        after.home("p-web")
        assertEquals("for the web app", after.homeField)
        after.home("p-api")
        assertEquals("a draft that came back stays with its project", "", after.homeField)
        after.typeHome("for the server")
        after.passes()
        after.home("p-web")
        assertEquals("for the web app", after.homeField)
        after.home("p-api")
        assertEquals("for the server", after.homeField)
    }

    @Test
    fun newChatForAnotherProjectNeitherShowsNorTakesTheWords() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("for the web app")
        app.then { app.launcher.onEvent(LauncherEvent.Close) }
        app.home(null)
        assertEquals("Home set to nothing", "", app.homeField)
        app.home("p-api")
        assertEquals("New chat for another project", "", app.homeField)
        app.home("p-web")
        assertEquals("for the web app", app.homeField)
        app.passes()
        app.kill()

        val after = App(this)
        assertEquals("the same after a restart", "", after.homeField)
        after.home("p-api")
        assertEquals("", after.homeField)
        after.home("p-web")
        assertEquals("for the web app", after.homeField)
    }

    @Test
    fun pickingAProjectInTheComposerTakesTheWordsAlong() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("fix the build")
        app.passes()
        app.then { app.launcher.onEvent(LauncherEvent.PickProject("p-api")) }
        assertEquals("fix the build", app.homeField)
        app.passes()
        app.kill()

        val after = App(this)
        after.home("p-web")
        assertEquals("they are only where they went", "", after.homeField)
        after.typeHome("for the web app")
        after.then { after.launcher.onEvent(LauncherEvent.PickProject("p-api")) }
        assertEquals("a draft that waits there shows instead", "fix the build", after.homeField)
        after.home("p-web")
        assertEquals("for the web app", after.homeField)
    }

    @Test
    fun aStarterOrAMentionForAnotherProjectLeavesTheWords() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("look at")
        app.then { app.launcher.mention("p-api", FileMention("src/a.ts", "/w/src/a.ts")) }
        assertEquals("a.ts ", app.homeField)
        app.home("p-web")
        assertEquals("look at", app.homeField)
        app.then { app.launcher.open(null, "Explain what a shell command does") }
        assertEquals("Explain what a shell command does", app.homeField)
        app.home("p-web")
        assertEquals("look at", app.homeField)
    }

    @Test
    fun wordsTypedOnHomeBeforeItHadAProjectGoAlong() = runTest(main.dispatcher) {
        val app = App(this)
        app.home(null)
        app.typeHome("fix the build")
        app.then { app.launcher.turnHome("p-web") }
        assertEquals("fix the build", app.homeField)
        app.then { app.launcher.turnHome("p-api") }
        assertEquals("they are the web app's now", "", app.homeField)
        app.then { app.launcher.turnHome(null) }
        app.typeHome("for no project")
        app.passes()
        app.kill()

        val after = App(this)
        after.home(null)
        assertEquals("for no project", after.homeField)
        after.then { after.launcher.turnHome("p-api") }
        assertEquals("a draft that came back stays", "", after.homeField)
        after.home("p-web")
        assertEquals("fix the build", after.homeField)
    }

    @Test
    fun aRemovedComputerTakesItsDraftsAndFilesWithIt() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type(ComposerDraft("in a chat", attachments = listOf(picture)))
        app.home(null)
        app.typeHome("for no project")
        app.home("p-web")
        app.typeHome("for the web app")
        app.passes()
        val other = DraftKey.Chat(Fixtures.HOST_B, "c9")
        app.keeper.changed(other, ComposerDraft("on the other computer"))
        app.passes()
        assertEquals("4 drafts and a picture", 5, temp.root.walk().count { it.isFile })

        app.then { app.computers.value = setOf(Fixtures.HOST_B) }
        app.passes()
        assertEquals("the chat still on screen", "", app.field.text)
        assertEquals("the project still on screen", "", app.homeField)
        assertEquals("only the other computer's is left", 1, temp.root.walk().count { it.isFile })
        assertEquals("on the other computer", app.keeper.load(other)?.text)

        // Signing out removes every computer.
        app.then { app.computers.value = emptySet() }
        app.passes()
        assertEquals(0, temp.root.walk().count { it.isFile })
    }

    @Test
    fun aComputerRemovedJustBeforeTheAppDiedTakesItsDraftsAtTheNextStart() = runTest(main.dispatcher) {
        val before = App(this)
        before.home("p-web")
        before.typeHome("for the web app")
        before.passes()
        before.kill()

        val keeper = DraftKeeper(FileDraftStore(temp.root, clock = { Fixtures.NOW }, io = main.dispatcher), backgroundScope)
        keeper.followComputers(flowOf(setOf(Fixtures.HOST_B)))
        runCurrent()
        assertEquals(0, temp.root.walk().count { it.isFile })
    }

    @Test
    fun oldDraftsGoAtTheStartThoughNoComputerAnswers() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c1")
        before.type(ComposerDraft("half a thought", attachments = listOf(picture)))
        before.passes()
        before.kill()

        val day = 24L * 60 * 60 * 1000
        for ((days, files) in listOf(29 to 2, 30 to 0)) {
            val keeper = DraftKeeper(FileDraftStore(temp.root, clock = { Fixtures.NOW + days * day }, io = main.dispatcher), backgroundScope)
            keeper.followComputers(flowOf(setOf(Fixtures.HOST_A)))
            runCurrent()
            assertEquals("after $days days", files, temp.root.walk().count { it.isFile })
        }
    }

    @Test
    fun aMessageThatDidNotReachItsTurnComesBackBeforeWhatIsTyped() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type("typed since")
        val steer = SteerPromptPayload(
            AgentId("a1"),
            SessionId("c1"),
            content = listOf(ContentBlock.Text("use the old @API"), ContentBlock.Image("aGVsbG8=", "image/png")),
            steerId = "s1",
        )
        app.then { backgroundScope.launch { app.keeper.giveBack(DraftKey.Chat(Fixtures.HOST_A, "c1"), steer.draft()) } }
        assertEquals("use the old @API\ntyped since", app.field.text)
        assertEquals(1, app.field.attachments.size)
        app.passes()
        app.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("use the old @API\ntyped since", after.field.text)
    }

    @Test
    fun aStarterReplacesTheDraftAndAMentionJoinsIt() = runTest(main.dispatcher) {
        val before = App(this)
        before.home("p-web")
        before.typeHome("look at")
        before.passes()
        before.kill()

        val after = App(this)
        after.then { after.launcher.mention("p-web", FileMention("src/a.ts", "/w/src/a.ts")) }
        assertEquals("look at\na.ts ", after.homeField)
        after.then { after.launcher.open("p-web", "Explain this project") }
        assertEquals("Explain this project", after.homeField)
    }

    @Test
    fun aNewChatTakesItsDraftAndOneThatDoesNotStartGivesItBack() = runTest(main.dispatcher) {
        val before = App(this)
        before.home("p-web")
        before.typeHome("start me")
        before.passes()
        before.then { before.launcher.onEvent(LauncherEvent.Launch) }
        assertEquals("", before.homeField)
        before.ws.newChatResult = NewChatResult.Failed("agent_crashed", "The agent did not start.")
        before.typeHome("start me too")
        before.then { before.launcher.onEvent(LauncherEvent.Launch) }
        before.passes()
        before.kill()

        val after = App(this)
        after.home("p-web")
        assertEquals("start me too", after.homeField)
        assertEquals(null, after.keeper.load(DraftKey.Chat(Fixtures.HOST_A, SessionId("c-new").value)))
    }
}
