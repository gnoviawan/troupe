package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * What a person typed is sent once or still there. Each test ends the app at one moment of a message's
 * way, starts it again over the same files, and looks for the words: in the field, in the queue, and at
 * the computer. Together they are there once.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class NothingLostTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private val picture = PendingAttachment.Image("a1", "login-error.png", "image/png", "aGVsbG8=")
    private val named = "do it as in ${PromptToken.Conversation("Billing webhook retries", "c3").raw} please"

    /** One run of the app over the phone's files. */
    private inner class App(private val test: TestScope, val ws: FakeWorkspace, link: LinkState = LinkState.Connected(write = true)) {
        private val process = CoroutineScope(test.backgroundScope.coroutineContext + Job(test.backgroundScope.coroutineContext[Job]))
        val sessions = FakeSessions(ws, link)
        val keeper = DraftKeeper(FileDraftStore(temp.root, clock = { Fixtures.NOW }, io = main.dispatcher), process)
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = keeper)
        val chat = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, starts = launcher.starts, drafts = keeper)

        init {
            keeper.follow(sessions.workspace)
            keeper.followComputers(MutableStateFlow(setOf(Fixtures.HOST_A, Fixtures.HOST_B)))
            process.launch { launcher.state.collect {} }
            process.launch { chat.composer.collect {} }
            process.launch { chat.transcript.collect {} }
            passes()
        }

        val field get() = chat.composer.value.draft
        val homeField get() = launcher.state.value.draft.text
        val queue get() = chat.composer.value.queue.map { it.summary }
        val sent get() = ws.submitted.map { it.third }

        fun open(id: String) = then { chat.show(id) }

        fun on(event: ComposerEvent) = then { chat.onComposer(event) }

        fun send(draft: ComposerDraft) {
            on(ComposerEvent.DraftChanged(draft))
            on(ComposerEvent.Send)
        }

        fun send(text: String) = send(ComposerDraft.fromDisplay(text))

        fun home(project: String?) = then { launcher.open(project) }

        fun startChat(project: String?, text: String) {
            home(project)
            then { launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft(text))) }
            then { launcher.onEvent(LauncherEvent.Launch) }
        }

        fun then(act: () -> Unit) {
            act()
            test.runCurrent()
        }

        fun passes(ms: Long = 2_000) {
            test.advanceTimeBy(ms)
            test.runCurrent()
        }

        fun kill() = process.cancel()
    }

    /** The computer, where nothing works and the chats read as they always did. */
    private fun computer(vararg live: String) = FakeWorkspace(chats = Fixtures.chats.map { it.copy(busy = false) }).apply {
        live.forEach { live(it) }
        listOf("c1", "c2", "c3", "c4").forEach { tails[it] = Fixtures.transcript(it) }
    }

    /** [chat] works on the turn [turn], which the computer started with a message of its own. */
    private fun FakeWorkspace.works(chat: String, turn: String) {
        live(chat)
        chats.value = chats.value.map { if (it.id.value == chat) it.copy(busy = true) else it }
        has(chat, turn, "the long one")
        promptFlow(chat).value = PromptState(running = true, turnId = TurnId(turn))
    }

    /** The computer has the message [turn] of [chat]. */
    private fun FakeWorkspace.has(chat: String, turn: String, text: String) {
        echo(chat, text, TurnId(turn))
        tails[chat] = transcriptOf(chat).value
    }

    @Test
    fun aMessageWhoseAgentStillStartsIsADraftAgain() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { agentStart = { awaitCancellation() } })
        before.open("c2")
        before.send(ComposerDraft("are you there", attachments = listOf(picture)))
        assertTrue(before.field.isBlank)
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals("are you there", after.field.text)
        assertEquals(listOf(picture), after.field.attachments)
        assertEquals(emptyList<String>(), after.sent)
    }

    @Test
    fun aMessageWhoseNamedChatsAreReadIsADraftAgain() = runTest(main.dispatcher) {
        val before = App(this, computer("c2").apply { beforeTail = { awaitCancellation() } })
        before.open("c2")
        before.send(named)
        assertTrue(before.field.isBlank)
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals(named, after.field.displayText())
        assertEquals(emptyList<String>(), after.sent)
    }

    @Test
    fun aMessageTheComputerNeverGotIsADraftAgain() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send("did it get there")
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals("did it get there", after.field.text)
    }

    @Test
    fun aMessageTheComputerHasIsNotSentAgain() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send("did it get there")
        val turn = before.ws.promptFlow("c2").value.turnId!!.value
        before.kill()

        val after = App(this, computer("c2").apply { has("c2", turn, "did it get there") })
        after.open("c2")
        after.passes()
        assertTrue(after.field.isBlank)
        assertEquals(emptyList<String>(), after.queue + after.sent)
        after.kill()

        val again = App(this, computer("c2"))
        again.open("c2")
        again.passes()
        assertTrue("and it is forgotten", again.field.isBlank)
    }

    @Test
    fun aQueueWaitsForItsPersonWhenTheTurnIsOver() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send(ComposerDraft("first", attachments = listOf(picture)))
        before.send("second")
        assertEquals(2, before.queue.size)
        before.kill()

        val after = App(this, computer("c2").apply { has("c2", "t-now", "the long one") })
        after.open("c2")
        after.passes()
        assertEquals(listOf("first", "second"), after.queue)
        assertTrue(after.field.isBlank)
        assertEquals("nothing goes out by itself", emptyList<String>(), after.sent)
    }

    @Test
    fun aQueueGoesOnBehindTheTurnItWaitedFor() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.send(named)
        before.kill()

        val after = App(this, computer().apply { works("c2", "t-now") })
        after.passes()
        assertEquals("the computer's queue has them, in their order", 2, after.sent.size)
        assertEquals("first", after.sent.first())
        after.open("c2")
        assertEquals(2, after.queue.size)
    }

    @Test
    fun aQueuedMessageTheComputerGotIsNotOfferedAgain() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.send("second")
        val first = before.chat.composer.value.queue.first().id
        before.kill()

        val after = App(this, computer("c2").apply { has("c2", first, "first") })
        after.open("c2")
        after.passes()
        assertEquals(listOf("second"), after.queue)
    }

    @Test
    fun aSteerThatDidNotArriveIsADraftOfItsChat() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now"); steerable.value = true })
        before.open("c2")
        before.on(ComposerEvent.DraftChanged(ComposerDraft("use the old API")))
        before.on(ComposerEvent.Steer)
        assertEquals(listOf("use the old API"), before.ws.steers.map { it.first })
        before.kill()

        val after = App(this, computer("c2").apply { has("c2", "t-now", "the long one") })
        after.open("c2")
        after.passes()
        assertEquals("use the old API", after.field.text)
    }

    @Test
    fun aNewChatThatHadNotStartedIsADraftOfItsProject() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { agentStart = { awaitCancellation() } })
        before.startChat("p-web", "write the release notes")
        assertEquals("", before.homeField)
        before.kill()

        val after = App(this, computer())
        after.home("p-web")
        after.passes()
        assertEquals("write the release notes", after.homeField)
    }

    @Test
    fun aStartThatFailsAfterItsProjectWentComesBackOnHome() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val app = App(this, computer().apply { agentStart = up::await; newChatResult = NewChatResult.Failed("spawn_failed", "npx not found") })
        app.startChat("p-api", "write the release notes")
        app.home(null)
        app.then { app.ws.projects.value = app.ws.projects.value.let { all -> all.copy(projects = all.projects.filterNot { it.id == ProjectId("p-api") }) } }
        app.then { up.complete(Unit) }
        assertEquals("write the release notes", app.homeField)
    }

    @Test
    fun homeWithoutAProjectHasOneDraftForEachComputer() = runTest(main.dispatcher) {
        val app = App(this, computer())
        app.home(null)
        app.then { app.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("for the studio"))) }
        app.passes()
        val other = FakeWorkspace(hostId = Fixtures.HOST_B)
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_B
            app.sessions.workspace.value = other
        }
        app.passes()
        assertEquals("", app.homeField)
        app.then { app.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("for the laptop"))) }
        app.passes()
        app.then {
            app.sessions.activeHostId.value = Fixtures.HOST_A
            app.sessions.workspace.value = app.ws
        }
        app.passes()
        assertEquals("for the studio", app.homeField)
    }

    @Test
    fun aQueuedMessageThatIsEditedUnderARequestIsNoAnswerToIt() = runTest(main.dispatcher) {
        val app = App(this, computer().apply { works("c2", "t-now") })
        app.open("c2")
        app.send("run the tests")
        app.then { app.ws.asksPermission("c2") }
        app.on(ComposerEvent.EditQueued(app.chat.composer.value.queue.single().id))
        assertEquals("run the tests", app.field.text)
        app.on(ComposerEvent.Send)
        assertEquals("the request still waits", emptyList<Any>(), app.ws.answers)
        assertEquals(listOf("run the tests"), app.queue)
        assertTrue(app.field.isBlank)
    }

    private fun FakeWorkspace.asksPermission(chat: String) {
        val flow = transcriptOf(chat)
        val card = PermissionCard(
            requestId = "req-1",
            sessionId = SessionId(chat),
            agentId = AgentId("agent-1"),
            title = "rm -rf dist",
            kind = ToolKind.Execute,
            toolCallId = "tool-1",
            options = listOf(
                PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce),
            ),
        )
        flow.value = flow.value.copy(items = flow.value.items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card))
    }
}
