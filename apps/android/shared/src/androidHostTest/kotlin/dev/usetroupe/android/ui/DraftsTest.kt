package dev.usetroupe.android.ui

import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.DraftStore
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.BannerAction
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.InlineMenu
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.PICK_LEFT
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Unsent messages across the app's process death, in the chat composer and in Home's. */
@OptIn(ExperimentalCoroutinesApi::class)
class DraftsTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private val picture = PendingAttachment.Image("a1", "login-error.png", "image/png", "aGVsbG8=")

    /** The disk's clock moves on with every draft, as on a phone, so which one is older never depends on the file system. */
    private var written = Fixtures.NOW

    /** One run of the app over the phone's files. [kill] ends it with no goodbye. */
    private inner class App(
        private val test: TestScope,
        val ws: FakeWorkspace = FakeWorkspace().apply { live("c1"); live("c2") },
        link: LinkState = LinkState.Connected(write = true),
    ) {
        private val process = CoroutineScope(test.backgroundScope.coroutineContext + Job(test.backgroundScope.coroutineContext[Job]))
        val sessions = FakeSessions(ws, link)
        val computers = MutableStateFlow(setOf(Fixtures.HOST_A, Fixtures.HOST_B))
        val keeper = DraftKeeper(FileDraftStore(temp.root.toOkioPath(), clock = { written++ }, io = main.dispatcher), process)
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = keeper, compute = main.dispatcher)
        val chat = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, starts = launcher.starts, drafts = keeper, mediaLoader = mediaOf(sessions))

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

        fun typeHome(text: String) = typeHome(ComposerDraft(text))

        fun typeHome(draft: ComposerDraft) = then { launcher.onEvent(LauncherEvent.DraftChanged(draft)) }

        /** Sends [text] as a new chat of [project] whose agent starts once [up] is done, and returns the chat's id until then. */
        fun startChat(project: String?, text: String, up: CompletableDeferred<Unit>): String {
            ws.agentStart = up::await
            home(project)
            typeHome(text)
            then { launcher.onEvent(LauncherEvent.Launch) }
            return launcher.starts.value.values.single { it.send.text == text }.id
        }

        /** The chat [from] went on as [to], as the computer's list says once it links the two. */
        fun continues(from: String, to: String) = then {
            ws.chats.value = ws.chats.value.map { if (it.id.value == from) it.copy(id = SessionId(to), chainIds = it.chainIds.ifEmpty { listOf(it.id) } + SessionId(to)) else it }
        }

        /** The files of the drafts. A message on its way is none, whatever the computer has of it. */
        val keptFiles get() = temp.root.listFiles().orEmpty()
            .filterNot { folder -> File(folder, "draft.json").readText().let { "\"sent:" in it || "\"queue:" in it } }
            .sumOf { folder -> folder.walk().count { it.isFile } }

        val field get() = chat.composer.value.draft

        /** What the composer hands back with the words it still heard when it left. */
        val chatStay get() = chat.composer.value.stay
        val homeStay get() = launcher.state.value.stay

        fun spoken(words: String, stay: Any?) = on(ComposerEvent.Spoken(words, stay))

        fun spokenHome(words: String, stay: Any?) = then { launcher.onEvent(LauncherEvent.Spoken(words, stay)) }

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
    fun leavingTheAppIsDoneOnceEveryDraftIsOnTheDisk() = runTest(main.dispatcher) {
        val files = FileDraftStore(temp.root.toOkioPath(), io = main.dispatcher)
        val free = CompletableDeferred<Unit>()
        val busy = object : DraftStore by files {
            override suspend fun write(key: DraftKey, draft: ComposerDraft, host: String?) {
                free.await()
                files.write(key, draft, host)
            }
        }
        val keeper = DraftKeeper(busy, backgroundScope)
        val (one, two) = listOf("c1", "c2").map { DraftKey.Chat(Fixtures.HOST_A, it) }
        keeper.changed(one, ComposerDraft("one"))
        keeper.changed(two, ComposerDraft("two"))

        val done = keeper.flush()
        advanceTimeBy(5_000)
        keeper.changed(one, ComposerDraft("one more"))
        runCurrent()
        assertFalse(done.isCompleted)

        free.complete(Unit)
        runCurrent()
        assertFalse("the newer words are not written yet", done.isCompleted)
        advanceTimeBy(1_000)
        assertTrue(done.isCompleted)
        assertEquals(listOf("one more", "two"), listOf(one, two).map { files.read(it)?.text })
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
    fun aPhotoThatComesLateIsForTheDraftItWasPickedForOnly() = runTest(main.dispatcher) {
        val app = App(this)
        fun pick(id: String) = app.on(ComposerEvent.Assist(AssistEvent.Adding(id)))
        fun comes(id: String) = app.on(ComposerEvent.Assist(AssistEvent.Attach(picture, pick = id)))
        app.open("c1")
        app.type("look at this")
        pick("one")
        app.on(ComposerEvent.Send)
        assertEquals("it waits for the photo", 0, app.ws.submitted.size)

        app.open("c2")
        comes("one")
        assertEquals("another chat", emptyList<PendingAttachment>(), app.field.attachments)
        app.open("c1")
        comes("one")
        assertEquals("a chat that was left", emptyList<PendingAttachment>(), app.field.attachments)

        pick("two")
        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        comes("two")
        assertEquals("a sent message that is edited", emptyList<PendingAttachment>(), app.field.attachments)
        pick("three")
        app.on(ComposerEvent.CancelEdit)
        comes("three")
        assertEquals("the draft after an edit", emptyList<PendingAttachment>(), app.field.attachments)

        pick("four")
        comes("four")
        assertEquals(listOf(picture), app.field.attachments)

        fun home(event: AssistEvent) = app.then { app.launcher.onEvent(LauncherEvent.Assist(event)) }
        app.home("p-web")
        home(AssistEvent.Adding("five"))
        app.home(null)
        home(AssistEvent.Attach(picture, pick = "five"))
        assertEquals("another project", emptyList<PendingAttachment>(), app.launcher.state.value.draft.attachments)
    }

    @Test
    fun aPickThatIsLeftBehindSaysSoOnce() = runTest(main.dispatcher) {
        val app = App(this)
        val said = mutableListOf<String>()
        backgroundScope.launch { app.chat.nav.collect { if (it is ChatNav.Say) said += it.line } }
        backgroundScope.launch { app.launcher.nav.collect { if (it is LauncherNav.Say) said += it.line } }
        fun chat(event: AssistEvent) = app.on(ComposerEvent.Assist(event))
        fun home(event: AssistEvent) = app.then { app.launcher.onEvent(LauncherEvent.Assist(event)) }
        fun told(why: String, times: Int) {
            assertEquals(why, List(times) { PICK_LEFT }, said)
            said.clear()
        }

        app.open("c1")
        chat(AssistEvent.Adding("one"))
        chat(AssistEvent.StopAdding("one"))
        app.open("c2")
        told("the person took it back", 0)

        chat(AssistEvent.Adding("two"))
        app.open("c1")
        chat(AssistEvent.Left("two"))
        told("another chat, whose page goes after that", 1)

        chat(AssistEvent.Adding("three"))
        chat(AssistEvent.Left("three"))
        app.open("c2")
        told("the page goes before another chat opens", 1)

        chat(AssistEvent.Adding("four"))
        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        told("a sent message is edited", 1)
        chat(AssistEvent.Adding("five"))
        app.on(ComposerEvent.CancelEdit)
        told("the edit ends", 1)

        app.home("p-web")
        home(AssistEvent.Adding("six"))
        app.home(null)
        told("another project", 1)
        home(AssistEvent.Adding("seven"))
        home(AssistEvent.Left("seven"))
        told("home goes", 1)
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
        assertNull("Home", after.launcher.state.value.menu)

        after.type(after.field.copy(selectionStart = 8, selectionEnd = 8))
        assertTrue("the caret went into the word", after.chat.composer.value.menu is InlineMenu.Mention)
        after.typeHome("/revi")
        assertTrue(after.launcher.state.value.menu is InlineMenu.Slash)
    }

    @Test
    fun wordsSpokenInAChatThatWasLeftGoBehindItsDraft() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type(ComposerDraft("look at", selectionStart = 0, selectionEnd = 4))
        val first = app.chatStay
        app.open("c2")
        app.type("for the other chat")
        val second = app.chatStay
        app.spoken("the footer", first)
        assertEquals("for the other chat", app.field.text)
        app.open("c1")
        assertEquals("look at the footer", app.field.text)
        app.spoken("again", second)
        assertEquals("look at the footer", app.field.text)
        assertEquals(emptyList<Any>(), app.ws.submitted)
        app.passes()
        app.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("look at the footer", after.field.text)
        after.open("c2")
        assertEquals("for the other chat again", after.field.text)
    }

    @Test
    fun wordsSpokenInTheChatOnScreenAreOnTheDiskAtOnce() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type("look at")
        app.spoken("the footer", app.chatStay)
        assertEquals("look at the footer", app.field.text)
        app.kill()

        val after = App(this)
        after.open("c1")
        assertEquals("look at the footer", after.field.text)
    }

    /** The page stops and comes back, as when the phone is turned: the words are where a tap on Use puts them. */
    @Test
    fun wordsForADraftThatIsStillOnScreenGoInAtTheCursor() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c1")
        app.type(ComposerDraft("look the footer", selectionStart = 4))
        app.spoken("at", app.chatStay)
        assertEquals("look at the footer", app.field.text)
        app.spoken("again", app.chatStay)
        assertEquals("the cursor is behind them", "look at again the footer", app.field.text)

        app.home("p-web")
        app.typeHome(ComposerDraft("look the footer", selectionStart = 4))
        app.spokenHome("at", app.homeStay)
        assertEquals("look at the footer", app.homeField)
    }

    /** Dictation goes on while the chat gets another agent, and its words follow the chat. */
    @Test
    fun aChatThatGoesOnUnderANewIdIsTheSameStay() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c2")
        app.type("look at")
        val stay = app.chatStay
        app.continues("c2", "c8")
        assertSame(stay, app.chatStay)
        app.spoken("the footer", stay)
        assertEquals("look at the footer", app.field.text)
        app.open("c1")
        app.spoken("now", stay)
        assertEquals("", app.field.text)
        app.open("c8")
        assertEquals("look at the footer now", app.field.text)
    }

    @Test
    fun wordsSpokenOnHomeStayWithTheirProject() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("look at")
        val web = app.homeStay
        app.home("p-api")
        app.spokenHome("the footer", web)
        assertEquals("", app.homeField)
        app.home("p-web")
        assertEquals("look at the footer", app.homeField)
        app.spokenHome("now", app.homeStay)
        assertEquals("look at the footer now", app.homeField)
    }

    @Test
    fun dictationGoesOnWhenItsOwnDraftGetsAProject() = runTest(main.dispatcher) {
        val app = App(this)
        app.home(null)
        val stay = app.homeStay
        app.then { app.launcher.turnHome("p-web") }
        assertSame("the project arrived", stay, app.homeStay)
        app.then { app.launcher.onEvent(LauncherEvent.PickProject("p-api")) }
        assertSame("another one was picked for it", stay, app.homeStay)
        app.spokenHome("fix the build", stay)
        assertEquals("fix the build", app.homeField)
        app.home("p-web")
        assertEquals("", app.homeField)
    }

    @Test
    fun wordsSpokenOnHomeStayOnTheirComputer() = runTest(main.dispatcher) {
        val app = App(this)
        app.home(null)
        val stay = app.homeStay
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_B
            app.sessions.workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B)
        }
        app.spokenHome("fix the build", stay)
        assertEquals("", app.homeField)
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_A
            app.sessions.workspace.value = app.ws
        }
        assertEquals("fix the build", app.homeField)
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
    fun anotherProjectNeitherShowsNorTakesTheWords() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("for the web app")
        app.home(null)
        assertEquals("Home set to nothing", "", app.homeField)
        app.home("p-api")
        assertEquals("Home set to another project", "", app.homeField)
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
    fun whatAnotherPageHandsOverJoinsTheWordsThatWait() = runTest(main.dispatcher) {
        val app = App(this)
        app.home("p-web")
        app.typeHome("look at")
        app.then { app.launcher.handOff("p-web", "error: no such file") }
        assertEquals("look at\nerror: no such file", app.homeField)
        app.then { app.launcher.handOff("p-web", "error: no such file") }
        assertEquals("a second tap adds nothing", "look at\nerror: no such file", app.homeField)

        app.home("p-api")
        app.then { app.launcher.handOff("p-web", "Work on issue 12") }
        val all = "look at\nerror: no such file\nWork on issue 12"
        assertEquals("also from another project", all, app.homeField)
        app.passes()
        app.kill()
        val after = App(this)
        after.home("p-web")
        assertEquals(all, after.homeField)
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

        val keeper = DraftKeeper(FileDraftStore(temp.root.toOkioPath(), clock = { Fixtures.NOW }, io = main.dispatcher), backgroundScope)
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
            val keeper = DraftKeeper(FileDraftStore(temp.root.toOkioPath(), clock = { Fixtures.NOW + days * day }, io = main.dispatcher), backgroundScope)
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
        val steer = ComposerDraft("use the old @API", attachments = listOf(picture))
        app.then { backgroundScope.launch { app.keeper.giveBack(DraftKey.Chat(Fixtures.HOST_A, "c1"), steer) } }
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

    @Test
    fun aNewChatThatDoesNotStartGivesItsMessageBackToItsOwnProject() = runTest(main.dispatcher) {
        val before = App(this)
        val up = CompletableDeferred<Unit>()
        before.ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        before.startChat("p-web", "for the web app", up)
        before.typeHome("typed there since")
        before.home("p-api")
        before.typeHome("for the server")
        before.then { up.complete(Unit) }

        assertEquals("for the server", before.homeField)
        val notice = before.launcher.state.value.banner
        assertEquals("troupe-web: the chat did not start", notice?.title)
        assertEquals("Your message is saved there.", notice?.body)
        assertNull("nothing here to try again", notice?.action)
        before.then { before.launcher.onEvent(LauncherEvent.BannerActionTapped(BannerAction.TryAgain)) }
        assertEquals(listOf("troupe-web"), before.ws.newChats.map { it.first?.name })

        before.home("p-web")
        assertEquals("for the web app\ntyped there since", before.homeField)
        assertNull(before.launcher.state.value.banner)
        before.passes()
        before.kill()

        val after = App(this)
        after.home("p-api")
        assertEquals("for the server", after.homeField)
        after.home("p-web")
        assertEquals("for the web app\ntyped there since", after.homeField)
    }

    @Test
    fun aQuickChatThatDoesNotStartLeavesAProjectsComposerAlone() = runTest(main.dispatcher) {
        val app = App(this)
        val up = CompletableDeferred<Unit>()
        app.ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        app.startChat(null, "a quick one", up)
        app.home("p-web")
        app.then { up.complete(Unit) }
        assertEquals("", app.homeField)
        assertEquals("Quick chat: the chat did not start", app.launcher.state.value.banner?.title)

        app.typeHome("for the web app")
        app.then { app.launcher.onEvent(LauncherEvent.Launch) }
        assertEquals("the web app's own failure is the web app's", "npx not found", app.launcher.state.value.banner?.body)
        assertEquals("for the web app", app.homeField)
        app.home(null)
        assertEquals("a quick one", app.homeField)
    }

    @Test
    fun aQuickChatThatDoesNotStartIsNotTriedAgainOnAnotherComputer() = runTest(main.dispatcher) {
        val app = App(this)
        val other = FakeWorkspace(hostId = Fixtures.HOST_B)
        val up = CompletableDeferred<Unit>()
        app.ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        app.startChat(null, "a quick one", up)
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_B
            app.sessions.workspace.value = other
        }
        app.then { up.complete(Unit) }

        assertEquals("it was for the first computer", "", app.homeField)
        val notice = app.launcher.state.value.banner
        assertEquals("Quick chat: the chat did not start", notice?.title)
        assertNull(notice?.action)
        app.then { app.launcher.onEvent(LauncherEvent.BannerActionTapped(BannerAction.TryAgain)) }
        assertEquals(emptyList<Any>(), other.newChats)
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_A
            app.sessions.workspace.value = app.ws
        }
        assertEquals("a quick one", app.homeField)
    }

    @Test
    fun wordsTypedWhileAChatStartsWaitInItForAReaderWhoLeft() = runTest(main.dispatcher) {
        val before = App(this)
        val up = CompletableDeferred<Unit>()
        val start = before.startChat("p-web", "write the release notes", up)
        before.open(start)
        before.type(ComposerDraft("and tag it", attachments = listOf(picture)))
        before.then { before.chat.show(null) }
        before.open(start)
        assertEquals("back in the chat that starts", "and tag it", before.field.text)
        before.open("c1")
        assertEquals("", before.field.text)
        before.then { up.complete(Unit) }
        before.then { before.ws.chats.value += Fixtures.chat("c-new", "Write the release notes") }
        before.passes()
        before.kill()

        val after = App(this, FakeWorkspace(chats = before.ws.chats.value))
        after.home("p-web")
        assertEquals("they are the chat's", "", after.homeField)
        after.open("c-new")
        assertEquals("and tag it", after.field.text)
        assertEquals(listOf(picture), after.field.attachments)
        after.open("c1")
        after.passes()
        after.open("c-new")
        assertEquals("and tag it", after.field.text)
        assertEquals("one draft and its picture", 2, after.keptFiles)
    }

    @Test
    fun wordsTypedWhileAChatStartsGoOnWithItOnScreen() = runTest(main.dispatcher) {
        val before = App(this)
        val up = CompletableDeferred<Unit>()
        val start = before.startChat("p-web", "write the release notes", up)
        before.open(start)
        before.type("and tag")
        before.passes()
        before.then { up.complete(Unit) }
        assertEquals("and tag", before.field.text)
        before.type("and tag it")
        before.passes()
        assertEquals("only the chat has them", 1, before.keptFiles)
        before.kill()

        val after = App(this)
        after.open("c-new")
        assertEquals("and tag it", after.field.text)
    }

    @Test
    fun wordsTypedInAChatThatNeverStartedAreItsProjectsWhenTheAppComesBack() = runTest(main.dispatcher) {
        val before = App(this)
        val start = before.startChat("p-api", "write the release notes", CompletableDeferred())
        before.open(start)
        before.type("and tag it")
        before.passes()
        before.kill()

        val after = App(this)
        after.passes(2_000)
        after.home("p-web")
        assertEquals("", after.homeField)
        after.home("p-api")
        assertEquals("the message that never went out is there too, ahead of them", "write the release notes\nand tag it", after.homeField)
        assertEquals(1, after.keptFiles)
    }

    @Test
    fun aMessageSentWhileTheComputerIsAwayIsThereOnceAfterTheAppWasKilled() = runTest(main.dispatcher) {
        val before = App(this, link = LinkState.Offline)
        before.home("p-web")
        before.typeHome("write the release notes")
        before.passes()
        before.then { before.launcher.onEvent(LauncherEvent.Launch) }
        assertEquals("", before.homeField)
        before.kill()

        val after = App(this, link = LinkState.Offline)
        after.home("p-api")
        assertEquals("", after.homeField)
        after.home("p-web")
        assertEquals("write the release notes", after.homeField)
        after.passes()
        assertEquals(1, after.keptFiles)
        after.then { after.sessions.setLink(LinkState.Connected(write = true)) }
        assertEquals("the user sends it, not the app", emptyList<Any>(), after.ws.newChats)
        after.kill()

        val again = App(this)
        again.home("p-web")
        assertEquals("write the release notes", again.homeField)
    }

    @Test
    fun aMessageThatWentOutWhenTheComputerCameBackIsNoDraft() = runTest(main.dispatcher) {
        val before = App(this, link = LinkState.Offline)
        before.home("p-web")
        before.typeHome("write the release notes")
        before.then { before.launcher.onEvent(LauncherEvent.Launch) }
        before.passes()
        before.then { before.sessions.setLink(LinkState.Connected(write = true)) }
        assertEquals(listOf("write the release notes"), before.ws.newChats.map { it.second })
        assertEquals(0, before.keptFiles)
        before.kill()

        val after = App(this)
        after.home("p-web")
        assertEquals("", after.homeField)
    }

    @Test
    fun aMessageSentWhileTheComputerIsAwayComesBackWhenOnlyTheWindowWasClosed() = runTest(main.dispatcher) {
        val app = App(this, link = LinkState.Offline)
        app.home("p-web")
        app.typeHome("write the release notes")
        app.then { app.launcher.onEvent(LauncherEvent.Launch) }
        app.passes()
        app.then { app.launcher.viewModelScope.cancel() }

        val reopened = LauncherViewModel(app.sessions, clock = { Fixtures.NOW }, drafts = app.keeper, compute = main.dispatcher)
        backgroundScope.launch { reopened.state.collect {} }
        app.then { reopened.open("p-web") }
        assertEquals("write the release notes", reopened.state.value.draft.text)
        app.then { app.sessions.setLink(LinkState.Connected(write = true)) }
        assertEquals(emptyList<Any>(), app.ws.newChats)
    }

    @Test
    fun aMessageSentWhileTheComputerIsAwayComesBackBeforeWhatWasTypedAfterIt() = runTest(main.dispatcher) {
        val sent = DraftKey.Start(Fixtures.HOST_A, "new:1#sent", "p-web")
        val typed = DraftKey.Start(Fixtures.HOST_A, "new:1", "p-web")
        FileDraftStore(temp.root.toOkioPath(), clock = { Fixtures.NOW - 1 }, io = main.dispatcher).write(typed, ComposerDraft("and tag it"))
        FileDraftStore(temp.root.toOkioPath(), clock = { Fixtures.NOW - 2 }, io = main.dispatcher).write(sent, ComposerDraft("write the release notes"))

        val after = App(this)
        after.home("p-web")
        assertEquals("write the release notes\nand tag it", after.homeField)
    }

    @Test
    fun wordsTypedInAChatThatDoesNotStartGoBackBehindItsMessage() = runTest(main.dispatcher) {
        val app = App(this)
        val up = CompletableDeferred<Unit>()
        app.ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val start = app.startChat("p-web", "write the release notes", up)
        app.open(start)
        app.type("and tag it")
        app.home("p-api")
        app.then { up.complete(Unit) }
        assertEquals("", app.homeField)
        app.home("p-web")
        assertEquals("write the release notes\nand tag it", app.homeField)
        app.passes()
        assertEquals("nothing is left of the chat", 1, app.keptFiles)
    }

    @Test
    fun aChatThatGoesOnUnderANewIdTakesItsDraftOnce() = runTest(main.dispatcher) {
        val before = App(this)
        before.open("c2")
        before.type(ComposerDraft("half a thought", attachments = listOf(picture)))
        before.open("c1")
        before.passes()
        before.continues("c2", "c8")
        before.continues("c8", "c9")
        before.open("c9")
        assertEquals("half a thought", before.field.text)
        assertEquals(listOf(picture), before.field.attachments)
        before.open("c1")
        before.open("c9")
        assertEquals("half a thought", before.field.text)
        before.passes()
        assertEquals("one draft and its picture", 2, before.keptFiles)
        before.kill()

        val after = App(this, FakeWorkspace(chats = before.ws.chats.value))
        after.open("c9")
        assertEquals("half a thought", after.field.text)
        assertEquals(1, after.field.attachments.size)
    }

    @Test
    fun aChatOpenedBeforeTheListLinksItTakesTheDraftWhenItDoes() = runTest(main.dispatcher) {
        val app = App(this)
        app.open("c2")
        app.type("half a thought")
        app.open("c9")
        assertEquals("", app.field.text)
        app.type("typed here")
        app.continues("c2", "c9")
        assertEquals("half a thought\ntyped here", app.field.text)
        app.type("half a thought\ntyped here since")
        app.passes()
        app.open("c1")
        app.open("c9")
        assertEquals("half a thought\ntyped here since", app.field.text)
        assertEquals(1, app.keptFiles)
    }

    @Test
    fun aMessageThatFailsWhileAnotherIsEditedGoesToTheChatsDraft() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val ws = FakeWorkspace().apply {
            agentStart = up::await
            reopenFailure = ReopenResult.Failed("spawn_failed", "npx not found")
        }
        val app = App(this, ws)
        app.open("c2")
        app.type("are you there")
        app.on(ComposerEvent.Send)
        app.type("half a thought")
        app.then { app.chat.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one")) }
        app.then { up.complete(Unit) }
        assertEquals("the sent one", app.field.text)
        app.open("c1")
        app.open("c2")
        assertEquals("are you there\nhalf a thought", app.field.text)
    }
}
