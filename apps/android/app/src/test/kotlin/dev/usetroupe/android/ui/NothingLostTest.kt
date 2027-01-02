package dev.usetroupe.android.ui

import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PromptError
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.SteerStage
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.DraftStore
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.composer.AgentQuestion
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.composer.QuestionStep
import dev.usetroupe.android.feature.chat.composer.QuestionOption as UiQuestionOption
import dev.usetroupe.android.feature.chat.composer.ownWords
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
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

    /** The disk's clock moves on with every draft, as on a phone, so which one is older never depends on the file system. */
    private var written = Fixtures.NOW

    /** One run of the app over the phone's files. */
    private inner class App(
        private val test: TestScope,
        val ws: FakeWorkspace,
        link: LinkState = LinkState.Connected(write = true),
        /** The connection still sends what the app before this one had handed to it. */
        var holds: Boolean = false,
        /** The messages the connection has on the disk, which it sends when the app starts. */
        private val journal: MutableSet<String> = mutableSetOf(),
        /** There is no computer yet. */
        away: Boolean = false,
        private val questionOf: (QuestionCard) -> AgentQuestion = ChatMapping::question,
        val disk: Disk = Disk(FileDraftStore(temp.root, clock = { written++ }, io = main.dispatcher)),
    ) {
        /** What the connection sent by itself. */
        val resent = journal.toList()
        private val process = CoroutineScope(test.backgroundScope.coroutineContext + Job(test.backgroundScope.coroutineContext[Job]))
        val sessions = FakeSessions(ws.takeUnless { away }, link)
        val keeper = DraftKeeper(disk, process, drop = { _, id -> if (!holds) journal.remove(id); !holds })
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = keeper, compute = main.dispatcher)
        var chat = window()
            private set

        private fun window() = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, starts = launcher.starts, drafts = keeper, questionOf = questionOf)

        init {
            keeper.follow(sessions.workspace)
            keeper.followComputers(MutableStateFlow(setOf(Fixtures.HOST_A, Fixtures.HOST_B)))
            process.launch { launcher.state.collect {} }
            draw()
            passes()
        }

        private fun draw() {
            process.launch { chat.composer.collect {} }
            process.launch { chat.transcript.collect {} }
        }

        /** The window closes and another one opens. The app stays. */
        fun reopen() = then {
            chat.viewModelScope.cancel()
            chat = window()
            draw()
        }

        val field get() = chat.composer.value.draft
        val homeField get() = launcher.state.value.draft.text
        val notice get() = chat.composer.value.notice as? ComposerNotice.TurnError
        val card get() = chat.composer.value.question!!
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

        /** The connection gives up on the message that is on its way in [chat], which nobody refused. Its row can stay on the disk. */
        fun givesUp(chat: String, keepsRow: Boolean = false) = then {
            val flow = ws.promptFlow(chat)
            if (keepsRow) journal += flow.value.turnId!!.value
            flow.value = flow.value.copy(running = false, turnId = null, lastError = PromptError(null, "The computer never confirmed the request.", unsure = true))
        }
    }

    /** The phone's disk, which can be [full]. [reads] are the drafts read from it. */
    private class Disk(private val files: DraftStore) : DraftStore by files {
        var full = false
        val reads = mutableListOf<DraftKey>()

        override suspend fun read(key: DraftKey): ComposerDraft? {
            reads += key
            return files.read(key)
        }

        override suspend fun write(key: DraftKey, draft: ComposerDraft, host: String?) {
            if (full) throw IOException("No space left on device")
            files.write(key, draft, host)
        }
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

    /** The computer has the message [turn] of [chat], and this phone does not see it yet. */
    private fun FakeWorkspace.gotUnseen(chat: String, turn: String, text: String) {
        tails[chat] = FakeWorkspace().also { it.echo(chat, text, TurnId(turn)) }.transcriptOf(chat).value
    }

    /** The computer says that the chat [from] went on as [to] with another agent. */
    private fun FakeWorkspace.continues(from: String, to: String) {
        tails.getOrPut(to) { Fixtures.transcript(to).copy(items = emptyList()) }
        chats.value = chats.value.map { if (it.id.value == from) it.copy(id = SessionId(to), chainIds = listOf(SessionId(from), SessionId(to))) else it }
    }

    private fun FakeWorkspace.runsIn(mode: String) = apply {
        liveControls.getOrPut("c2") { MutableStateFlow(Fixtures.controls) }.value = Fixtures.controls.let { it.copy(modes = it.modes?.copy(currentModeId = mode)) }
    }

    @Test
    fun aMessageTheConnectionGaveUpOnIsLookedForBeforeItsWordsComeBack() = runTest(main.dispatcher) {
        val journal = mutableSetOf<String>()
        val app = App(this, computer("c2"), journal = journal)
        app.open("c2")
        app.send("did it get there")
        app.ws.gotUnseen("c2", app.ws.promptFlow("c2").value.turnId!!.value, "did it get there")
        app.givesUp("c2", keepsRow = true)
        app.passes()
        assertEquals("the computer has it", "", app.field.text)
        assertEquals(emptyList<String>(), app.queue)
        assertNull(app.notice)
        app.kill()

        val after = App(this, computer("c2"), journal = journal)
        after.open("c2")
        after.passes()
        assertEquals("", after.field.text)
        assertEquals(emptyList<String>(), after.resent + after.sent + after.queue)
    }

    @Test
    fun aMessageTheConnectionGaveUpOnComesBackOnceItIsKnownToBeMissing() = runTest(main.dispatcher) {
        val journal = mutableSetOf<String>()
        val app = App(this, computer("c2"), journal = journal)
        app.open("c2")
        app.send("did it get there")
        val tail = app.ws.tails.remove("c2")!!
        app.givesUp("c2", keepsRow = true)
        app.passes()
        assertEquals("nobody can be asked", "", app.field.text)
        assertTrue(app.chat.composer.value.queue.single().asking)
        app.ws.tails["c2"] = tail
        app.passes(60_000)
        assertEquals("did it get there", app.field.text)
        assertEquals("The computer never confirmed the request.", app.notice?.message)
        assertEquals(emptyList<String>(), app.queue)
        app.kill()

        val after = App(this, computer("c2"), journal = journal)
        after.open("c2")
        after.passes()
        assertEquals("the person has the words, so nobody sends them by itself", emptyList<String>(), after.resent + after.sent)
        assertEquals("did it get there", after.field.text)
    }

    /** An app that sent "carry on" to another agent, which starts while the window closes and opens. */
    private fun TestScope.switching(): App {
        val app = App(this, computer("c2").apply {
            switchTakesLong = true
            agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini)
        })
        app.open("c2")
        app.then { app.ws.switchFlow("c2").value = SwitchState.Armed(SwitchTarget(Fixtures.gemini.configId, Fixtures.gemini.name)) }
        app.send("carry on")
        assertTrue(app.ws.switchState(SessionId("c2")).value is SwitchState.Running)
        app.reopen()
        app.open("c2")
        app.passes()
        assertEquals("it is still on its way", "", app.field.text)
        return app
    }

    @Test
    fun aMessageForAnotherAgentIsNotGivenBackWhileThatOneStarts() = runTest(main.dispatcher) {
        val app = switching()
        app.then {
            app.ws.gotUnseen("c-switched", (app.ws.switchState(SessionId("c2")).value as SwitchState.Running).attempt.handoffTurn.value, "carry on")
            app.ws.switchEnds()
            app.ws.continues("c2", "c-switched")
        }
        app.open("c-switched")
        app.passes()
        assertEquals("", app.field.text)
        assertEquals(emptyList<String>(), app.queue)
        assertEquals(1, app.ws.switchSends.size)
    }

    @Test
    fun aMessageForAnotherAgentThatDoesNotStartIsADraftAgain() = runTest(main.dispatcher) {
        val app = switching()
        app.ws.switchResult = { SwitchOutcome.RolledBack(it, SwitchStep.Session, "npx not found") }
        app.then { app.ws.switchEnds() }
        app.passes()
        assertEquals("carry on", app.field.text)
        assertEquals("Could not switch agent: npx not found", app.notice?.message)
    }

    @Test
    fun aMessageForAnotherAgentComesBackWhileAnotherComputerIsShown() = runTest(main.dispatcher) {
        val app = App(this, computer("c2").apply {
            switchTakesLong = true
            agentEntries.value = listOf(Fixtures.claude, Fixtures.gemini)
        })
        app.open("c2")
        app.then { app.ws.switchFlow("c2").value = SwitchState.Armed(SwitchTarget(Fixtures.gemini.configId, Fixtures.gemini.name)) }
        app.send("carry on")
        app.then { app.sessions.workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B) }
        app.passes()
        app.ws.switchResult = { SwitchOutcome.RolledBack(it, SwitchStep.Session, "npx not found") }
        app.then { app.ws.switchEnds() }
        app.passes()
        app.then { app.sessions.workspace.value = app.ws }
        app.open("c2")
        app.passes()
        assertEquals("carry on", app.field.text)
        app.on(ComposerEvent.Send)
        assertEquals("it can be sent", listOf("carry on"), app.sent)
        assertEquals("", app.field.text)
    }

    @Test
    fun aQueueIsInTheSessionItsChatWentOnIn() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        // The kept list knows nothing of the new session, and the connection takes a while.
        val after = App(this, computer("c9").apply { chatsLive.value = false })
        after.then {
            after.ws.continues("c2", "c9")
            after.ws.chatsLive.value = true
        }
        after.open("c9")
        after.passes()
        assertEquals(listOf("first"), after.queue)
        assertTrue(after.chat.composer.value.queue.single().held)
        after.on(ComposerEvent.SendHeld)
        assertEquals(listOf("c9" to "first"), after.ws.submitted.map { it.first to it.third })
    }

    @Test
    fun aQueueThatWaitsMovesWithItsChat() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer("c2", "c9"))
        after.open("c2")
        after.passes()
        assertEquals(listOf("first"), after.queue)
        after.then { after.ws.continues("c2", "c9") }
        after.open("c9")
        after.passes()
        assertEquals(listOf("first"), after.queue)
    }

    @Test
    fun aMessageThatWentOutInTheNextSessionIsNotGivenBack() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send("carry on")
        val turn = before.ws.promptFlow("c2").value.turnId!!.value
        before.kill()

        val after = App(this, computer("c2").apply { chatsLive.value = false })
        after.then {
            after.ws.gotUnseen("c9", turn, "carry on")
            after.ws.continues("c2", "c9")
            after.ws.chatsLive.value = true
        }
        after.open("c9")
        after.passes()
        assertEquals("", after.field.text)
    }

    @Test
    fun theListThePhoneKeptDeletesNothing() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.on(ComposerEvent.DraftChanged(ComposerDraft("half a thought")))
        before.home("p-web")
        before.then { before.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("write the release notes"))) }
        before.passes()
        before.kill()

        // It was written before there were this chat and this project.
        val ws = computer("c2")
        val chats = ws.chats.value
        val projects = ws.projects.value
        ws.chatsLive.value = false
        ws.chats.value = chats.filterNot { it.id.value == "c2" }
        ws.projects.value = projects.copy(projects = projects.projects.filterNot { it.id.value == "p-web" }, live = false)
        val after = App(this, ws)
        after.passes(10_000)
        after.then {
            ws.chats.value = chats
            ws.chatsLive.value = true
            ws.projects.value = projects
        }
        after.passes()
        after.open("c2")
        assertEquals("half a thought", after.field.text)
        assertEquals(listOf("first"), after.queue)
        after.home("p-web")
        assertEquals("write the release notes", after.homeField)
        assertNull(after.launcher.state.value.banner)
    }

    @Test
    fun aComputerThatCannotOpenItsChatsDeletesNothing() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.passes()
        val chats = before.ws.chats.value
        // The app on the computer starts again, and its store does not open.
        before.then {
            before.ws.chatsComplete.value = false
            before.ws.chats.value = emptyList()
        }
        before.passes(10_000)
        before.on(ComposerEvent.DraftChanged(ComposerDraft("half a thought")))
        before.passes()
        before.kill()

        val away = App(this, computer("c2").apply { chatsComplete.value = false; this.chats.value = emptyList() })
        away.passes(10_000)
        away.kill()

        val after = App(this, computer("c2").apply { this.chats.value = chats })
        after.open("c2")
        after.passes(10_000)
        assertEquals("half a thought", after.field.text)
        assertEquals(listOf("first"), after.queue)
    }

    @Test
    fun aFullDiskLosesNoWords() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { agentStart = { awaitCancellation() } })
        before.open("c2")
        before.on(ComposerEvent.DraftChanged(ComposerDraft("are you there")))
        before.passes()
        before.disk.full = true
        before.on(ComposerEvent.Send)
        before.passes()
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals("are you there", after.field.text)
    }

    @Test
    fun aDiskThatHasRoomAgainForgetsWhatWasSent() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.disk.full = true
        before.on(ComposerEvent.DraftChanged(ComposerDraft("are you there")))
        before.passes()
        before.on(ComposerEvent.Send)
        before.passes()
        before.then { before.ws.echo("c2", "are you there") }
        before.then { before.ws.promptFlow("c2").run { value = value.copy(running = false, turnId = null) } }
        before.passes()
        before.disk.full = false
        before.on(ComposerEvent.DraftChanged(ComposerDraft("one more thing")))
        before.passes()
        before.on(ComposerEvent.DraftChanged(ComposerDraft("")))
        before.passes()
        assertEquals("nothing is left on the disk", emptySet<DraftKey>(), before.disk.hosts().keys)
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals("", after.field.text)
        assertEquals(emptyList<String>(), after.queue)
    }

    @Test
    fun aMessageNobodyCanLookUpWaitsForItsPerson() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer("c2").apply { unreadable += "c2" })
        after.open("c2")
        after.passes()
        val row = after.chat.composer.value.queue.single()
        assertTrue(row.doubt)
        assertFalse("it can be edited, sent and taken away", row.asking)
        after.send("second")
        after.passes()
        assertEquals("nothing goes out again without its person", listOf("second"), after.sent)
        after.on(ComposerEvent.SendHeld)
        assertEquals(listOf("second", "first"), after.sent)
    }

    @Test
    fun aQueueWaitsWhenAnotherDeviceChangedTheMode() = runTest(main.dispatcher) {
        val before = App(this, computer().runsIn("default").apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.then { before.ws.runsIn("bypassPermissions") }
        before.kill()

        val after = App(this, computer().runsIn("bypassPermissions").apply { works("c2", "t-now") })
        after.open("c2")
        after.passes()
        assertEquals(emptyList<String>(), after.sent)
        assertTrue(after.chat.composer.value.queue.single().held)
    }

    @Test
    fun aMessageThatFailedIsNoAnswerLaterEither() = runTest(main.dispatcher) {
        val before = App(this, computer("c2").apply { submitResult = SubmitResult.Rejected("agent_gone", "The agent is gone.") })
        before.open("c2")
        before.send("run the tests")
        before.open("c1")
        before.passes()
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        assertEquals("run the tests", after.field.text)
        after.then { after.ws.asksPermission("c2") }
        after.on(ComposerEvent.Send)
        assertEquals("the request still waits", emptyList<Any>(), after.ws.answers)
        assertTrue(after.field.isBlank)
    }

    @Test
    fun aClosedChatKeepsItsQueue() = runTest(main.dispatcher) {
        val app = App(this, computer().apply { works("c2", "t-now") })
        app.open("c2")
        app.send("first")
        app.then { backgroundScope.launch { app.ws.closeChat(SessionId("c2")) } }
        app.passes()
        assertEquals(listOf("first"), app.queue)
        assertTrue(app.chat.composer.value.queue.single().held)
        app.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals(listOf("first"), after.queue)
        assertEquals("", after.field.text)
    }

    @Test
    fun wordsTypedBeforeThereIsAComputerAreThereOnce() = runTest(main.dispatcher) {
        // An app that has no computer yet: its Home is nobody's.
        val before = App(this, computer(), away = true)
        before.home(null)
        before.then { before.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("fix the build"))) }
        before.passes()
        before.then {
            before.sessions.activeHostId.value = Fixtures.HOST_A
            before.sessions.workspace.value = before.ws
        }
        before.passes()
        assertEquals("fix the build", before.homeField)
        before.then { before.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft(""))) }
        before.passes()
        before.kill()

        val after = App(this, computer(), away = true)
        after.home(null)
        after.passes()
        assertEquals("", after.homeField)
    }

    @Test
    fun aMessageThatIsAskedAboutForLongIsReadOnce() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send(ComposerDraft("are you there", attachments = listOf(picture)))
        before.kill()

        val after = App(this, computer("c2").apply { tails.clear() })
        after.open("c2")
        after.passes(300_000)
        assertTrue(after.chat.composer.value.queue.single().asking)
        assertEquals(1, after.disk.reads.count { it is DraftKey.Sent })
    }

    /** The app started, and the connection was refused before it was there: the row stays, and nobody sends it. */
    @Test
    fun aMessageNobodySendsAnyMoreIsNotAskedAboutForGood() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send("are you there")
        val journal = mutableSetOf(before.ws.promptFlow("c2").value.turnId!!.value)
        before.kill()

        val after = App(this, computer("c2"), journal = journal)
        after.open("c2")
        after.passes()
        assertEquals("are you there", after.field.text)
        assertEquals(emptySet<String>(), journal)
    }

    @Test
    fun aMessageThatIsOnTheDiskTwiceComesBackOnce() = runTest(main.dispatcher) {
        val before = App(this, computer())
        val words = ComposerDraft("carry on")
        before.then {
            backgroundScope.launch {
                before.disk.write(DraftKey.Sent(Fixtures.HOST_A, "c1", "t-1"), words, Fixtures.HOST_A)
                before.disk.write(DraftKey.Sent(Fixtures.HOST_A, "c2", "t-1"), words, Fixtures.HOST_A)
            }
        }
        before.kill()

        val after = App(this, computer("c1", "c2"))
        after.passes()
        after.open("c1")
        val there = after.field.text
        after.open("c2")
        assertEquals(listOf("carry on"), listOf(there, after.field.text).filter { it.isNotEmpty() })
        assertEquals("one draft, no record", 1, after.disk.hosts().size)
    }

    @Test
    fun aRefusalThatNoScreenSeesBringsTheWordsBack() = runTest(main.dispatcher) {
        val app = App(this, computer("c1", "c2"))
        app.open("c2")
        app.send("run the tests")
        app.open("c1")
        val flow = app.ws.promptFlow("c2")
        app.then { flow.value = flow.value.copy(running = false, turnId = null, lastError = PromptError("agent_gone", "The agent is gone.")) }
        // The next message of the queue goes out, and with it the reason is gone.
        app.then { flow.value = flow.value.copy(running = true, turnId = TurnId("t-next"), lastError = null) }
        app.passes(5_000)
        app.open("c2")
        app.passes()
        assertEquals("run the tests", app.field.text)
        assertEquals("The agent is gone.", app.notice?.message)
    }

    @Test
    fun aSteerTheComputerCannotSayAnythingAboutWaitsForItsPerson() = runTest(main.dispatcher) {
        val app = App(this, computer().apply { works("c2", "t-now"); steerable.value = true; unreadable += "c2" })
        app.open("c2")
        app.on(ComposerEvent.DraftChanged(ComposerDraft("use the old API")))
        app.on(ComposerEvent.Steer)
        app.then {
            val flow = app.ws.promptFlow("c2")
            flow.value = PromptState(steering = flow.value.steering.map { it.copy(stage = SteerStage.Doubt) })
        }
        app.passes()
        val row = app.chat.composer.value.queue.single()
        assertEquals("use the old API", row.summary)
        assertTrue(row.doubt)
        assertEquals("", app.field.text)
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
    fun aQueueDoesNotGoOnInAModeItsPersonHasNotSeen() = runTest(main.dispatcher) {
        val before = App(this, computer().runsIn("default").apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer().runsIn("bypassPermissions").apply { works("c2", "t-now") })
        after.open("c2")
        after.passes()
        assertEquals(emptyList<String>(), after.sent)
        assertTrue(after.chat.composer.value.queue.single().held)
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

    @Test
    fun aQueueThatWaitsGoesOutOnceAndInItsOrder() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send(ComposerDraft("first", attachments = listOf(picture)))
        before.send("second")
        val ids = before.chat.composer.value.queue.map { it.id }
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertTrue(after.chat.composer.value.queue.all { it.held && !it.asking })
        after.on(ComposerEvent.SendHeld)
        after.on(ComposerEvent.SendHeld)
        assertEquals(listOf("first", "second"), after.sent)
        assertEquals("the message keeps its name", ids.first(), after.ws.promptFlow("c2").value.turnId?.value)
        assertEquals(1, after.ws.submittedBlocks.first()?.wire?.count { it is ContentBlock.Image })
        assertEquals(listOf("second"), after.queue)
        assertFalse(after.chat.composer.value.queue.single().held)
    }

    @Test
    fun whatWaitsGoesOutBeforeTheNextMessage() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        after.send("second")
        after.passes()
        assertEquals(listOf("first", "second"), after.sent)
    }

    @Test
    fun aMessageThatWaitsCanBeEditedOrTakenAway() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.send("second")
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        val (first, second) = after.chat.composer.value.queue.map { it.id }
        after.on(ComposerEvent.EditQueued(first))
        after.on(ComposerEvent.RemoveQueued(second))
        assertEquals("first", after.field.text)
        assertEquals(emptyList<String>(), after.queue)
        after.passes()
        after.kill()

        val again = App(this, computer("c2"))
        again.open("c2")
        again.passes()
        assertEquals("first", again.field.text)
        assertEquals(emptyList<String>(), again.queue + again.sent)
    }

    @Test
    fun aMessageOnItsWayIsNotGivenBackBeforeTheComputerAnswered() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.send("did it get there")
        before.kill()

        val after = App(this, computer("c2"), holds = true)
        after.open("c2")
        after.passes(60_000)
        assertTrue("the connection still sends it", after.field.isBlank)
        // Too old, or refused: the connection let go of it and the computer does not have it.
        after.holds = false
        after.passes(60_000)
        assertEquals("did it get there", after.field.text)
        assertEquals("The app was closed before it went out.", after.notice?.message)
        assertEquals(emptyList<String>(), after.sent)
    }

    @Test
    fun aComputerThatCannotBeAskedKeepsTheQueueWaiting() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer("c2").apply { tails.clear() })
        after.open("c2")
        after.passes()
        assertTrue(after.chat.composer.value.queue.single().asking)
        after.on(ComposerEvent.SendHeld)
        assertEquals("nobody knows whether it went out", emptyList<String>(), after.sent)
        after.ws.tails["c2"] = Fixtures.transcript("c2")
        after.passes(60_000)
        assertFalse(after.chat.composer.value.queue.single().asking)
        assertEquals(listOf("first"), after.queue)
    }

    @Test
    fun wordsThatAnsweredAQuestionComeBackWithADoubt() = runTest(main.dispatcher) {
        val before = App(this, computer("c2").apply { replies = CompletableDeferred() })
        before.open("c2")
        before.then { before.ws.asksInWords("c2") }
        before.send("the blue one")
        assertEquals(listOf("q-1" to listOf("the blue one")), before.ws.questionAnswers)
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertEquals("the blue one", after.field.text)
        assertEquals("The app was closed while your answer was on its way. The computer may have it already.", after.notice?.message)
    }

    /** Two steps, both of which take words. */
    private val twoSteps: (QuestionCard) -> AgentQuestion = { card ->
        val choices = card.options.map { UiQuestionOption(it.value, it.label) }
        AgentQuestion(card.questionId, listOf(QuestionStep(card.question, choices, allowFreeText = true), QuestionStep("And when?", emptyList(), allowFreeText = true)))
    }

    /** What is in the field of [chat] when the app starts again. */
    private fun TestScope.afterAKill(app: App, chat: String = "c2"): String {
        app.kill()
        val after = App(this, computer("c2"))
        after.open(chat)
        after.passes()
        return after.field.text.also { after.kill() }
    }

    @Test
    fun aPickAndTypedWordsAreThereOnceAfterTheChatWasLeft() = runTest(main.dispatcher) {
        val app = App(this, computer("c1", "c2"))
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.on(ComposerEvent.Question(QuestionEvent.Pick("b")))
        app.on(ComposerEvent.DraftChanged(ComposerDraft("or neither")))
        app.open("c1")
        app.passes()
        assertEquals("", app.field.text)
        app.open("c2")
        app.passes()
        assertEquals(setOf("b"), app.card.steps.single().selected)
        assertTrue(app.card.ownWords().isBlank)
        assertEquals("or neither", app.field.text)
        assertEquals(emptyList<Any>(), app.ws.questionAnswers)
        assertEquals("or neither", afterAKill(app))
    }

    @Test
    fun theWordsOfAStepAreInTheFieldAfterTheChatWasLeft() = runTest(main.dispatcher) {
        val app = App(this, computer("c1", "c2"), questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        assertEquals("the next step", 1, app.card.index)
        assertEquals("the blue one", app.card.ownWords().text)
        assertEquals("", app.field.text)
        app.open("c1")
        app.passes()
        app.open("c2")
        app.passes()
        assertTrue(app.card.ownWords().isBlank)
        assertEquals("the step that has no answer any more", 0, app.card.index)
        assertEquals("the blue one", app.field.text)
        assertEquals("the blue one", afterAKill(app))
    }

    @Test
    fun anAnswerThatFailsLeavesTheWordsOfTheOtherStepsInTheCard() = runTest(main.dispatcher) {
        val app = App(this, computer("c2").apply { questionResult = QuestionResult.Failed(null, "timeout") }, questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.passes()
        assertEquals("tomorrow", app.field.text)
        assertEquals("the blue one", app.card.ownWords().text)
        assertEquals("each is there once", "the blue one\ntomorrow", afterAKill(app))
    }

    @Test
    fun anAnswerThatFailedGoesOutWholeTheNextTime() = runTest(main.dispatcher) {
        val app = App(this, computer("c2").apply { questionResult = QuestionResult.Failed(null, "timeout") }, questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.passes()
        app.ws.questionResult = QuestionResult.Answered
        app.on(ComposerEvent.Send)
        app.passes()
        assertEquals("q-1" to listOf("the blue one", "tomorrow"), app.ws.questionAnswers.last())
        assertEquals("", app.field.text)
        assertEquals("the computer has it", "", afterAKill(app))
    }

    @Test
    fun anAnswerThatCameTooLateIsAllInTheField() = runTest(main.dispatcher) {
        val app = App(this, computer("c2").apply { questionResult = QuestionResult.AlreadyResolved }, questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.passes()
        assertEquals("the blue one\ntomorrow", app.field.text)
        val notice = app.chat.composer.value.notice as ComposerNotice.TurnError
        assertEquals("Already answered", notice.title)
        assertEquals("Another device answered it, or the agent stopped waiting for it. Your words were not sent.", notice.message)
        assertEquals("the blue one\ntomorrow", afterAKill(app))
    }

    @Test
    fun anAnswerThatCameTooLateForAChatThatWasLeftWaitsInItsDraft() = runTest(main.dispatcher) {
        val answer = CompletableDeferred<Unit>()
        val app = App(this, computer("c1", "c2").apply { questionResult = QuestionResult.AlreadyResolved; replies = answer }, questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.on(ComposerEvent.DraftChanged(ComposerDraft("by Friday")))
        app.open("c1")
        app.then { answer.complete(Unit) }
        app.passes()
        assertEquals("", app.field.text)
        assertEquals("by Friday\nthe blue one\ntomorrow", afterAKill(app))
    }

    @Test
    fun aQuestionThatLeavesWhileItIsAnsweredGivesTheWordsBack() = runTest(main.dispatcher) {
        val app = App(this, computer("c2"), questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.on(ComposerEvent.DraftChanged(ComposerDraft("by Friday")))
        app.then { app.ws.transcriptOf("c2").update { it.copy(pendingQuestions = emptyList(), catchingUp = true) } }
        assertEquals("the computer has not said yet what waits", "by Friday", app.field.text)
        app.then { app.ws.transcriptOf("c2").update { it.copy(catchingUp = false) } }
        app.passes()
        assertEquals("by Friday\nthe blue one", app.field.text)
        assertEquals("Already answered", (app.chat.composer.value.notice as ComposerNotice.TurnError).title)
        assertEquals("by Friday\nthe blue one", afterAKill(app))
    }

    @Test
    fun aQuestionThatLeavesWithItsAnswerSaysNothing() = runTest(main.dispatcher) {
        val app = App(this, computer("c2"), questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.then { app.ws.transcriptOf("c2").update { it.copy(pendingQuestions = emptyList()) } }
        app.passes()
        assertEquals("", app.field.text)
        assertNull(app.chat.composer.value.notice)
    }

    @Test
    fun anAnswerThatFailsAfterTheChatWasLeftIsAllInTheField() = runTest(main.dispatcher) {
        val answer = CompletableDeferred<Unit>()
        val app = App(this, computer("c1", "c2").apply { questionResult = QuestionResult.Failed(null, "timeout"); replies = answer }, questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.send("tomorrow")
        app.open("c1")
        app.then { answer.complete(Unit) }
        app.passes()
        assertEquals("", app.field.text)
        app.open("c2")
        app.passes()
        assertEquals("the blue one\ntomorrow", app.field.text)
        assertTrue(app.card.ownWords().isBlank)
        assertFalse(app.card.submitting)
        assertEquals("the blue one\ntomorrow", afterAKill(app))
    }

    @Test
    fun aPickTakesThePlaceOfTheWordsOfItsStep() = runTest(main.dispatcher) {
        val app = App(this, computer("c2"), questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.on(ComposerEvent.Question(QuestionEvent.Page(0)))
        app.on(ComposerEvent.Question(QuestionEvent.Pick("b")))
        app.passes()
        assertTrue(app.card.ownWords().isBlank)
        assertEquals("", afterAKill(app))
    }

    @Test
    fun anAnswerTheComputerTookIsForgotten() = runTest(main.dispatcher) {
        val before = App(this, computer("c2"))
        before.open("c2")
        before.then { before.ws.asksInWords("c2") }
        before.send("the blue one")
        before.passes()
        before.kill()

        val after = App(this, computer("c2"))
        after.open("c2")
        after.passes()
        assertTrue(after.field.isBlank)
    }

    @Test
    fun aRefusedMessageThatIsSentAgainIsNoAnswerToARequest() = runTest(main.dispatcher) {
        val app = App(this, computer("c2").apply { submitResult = SubmitResult.Rejected("agent_gone", "The agent is gone.") })
        app.open("c2")
        app.send("run the tests")
        assertEquals("run the tests", app.field.text)
        app.ws.submitResult = null
        app.then { app.ws.asksPermission("c2") }
        app.on(ComposerEvent.Send)
        assertEquals("the request still waits", emptyList<Any>(), app.ws.answers)
        assertTrue(app.field.isBlank)
    }

    @Test
    fun theWordsOfAGoneProjectAreOnHomeAndThatIsSaidOnce() = runTest(main.dispatcher) {
        val app = App(this, computer())
        app.home("p-api")
        app.then { app.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("write the release notes"))) }
        app.passes()
        app.home(null)
        app.then { app.ws.projects.value = app.ws.projects.value.let { all -> all.copy(projects = all.projects.filterNot { it.id == ProjectId("p-api") }) } }
        app.passes()
        assertEquals("write the release notes", app.homeField)
        assertEquals("The project is gone", app.launcher.state.value.banner?.title)
        app.home("p-web")
        app.home(null)
        assertEquals("write the release notes", app.homeField)
        assertNull(app.launcher.state.value.banner)
    }

    @Test
    fun twoChatsThatDidNotStartAreBothNamed() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val app = App(this, computer().apply { agentStart = up::await; newChatResult = NewChatResult.Failed("spawn_failed", "npx not found") })
        app.startChat("p-web", "one")
        app.startChat("p-api", "two")
        app.home(null)
        assertNull(app.launcher.toast.value)
        app.then { up.complete(Unit) }
        assertEquals("2 chats did not start", app.launcher.state.value.banner?.title)
        assertEquals("2 chats did not start", app.launcher.toast.value?.text)
        app.home("p-web")
        assertEquals("one", app.homeField)
        app.home("p-api")
        assertEquals("two", app.homeField)
    }

    @Test
    fun aNewChatsMessageIsTheChatsFromTheMomentThereIsOne() = runTest(main.dispatcher) {
        val before = App(this, computer())
        before.startChat("p-web", "write the release notes")
        before.kill()

        val after = App(this, computer("c-new").apply {
            chats.value += Fixtures.chat("c-new", "Write the release notes")
            tails["c-new"] = Fixtures.transcript("c-new").copy(items = emptyList())
        })
        after.home("p-web")
        after.passes()
        assertEquals("the project's composer does not start it again", "", after.homeField)
        after.open("c-new")
        after.passes()
        assertEquals("write the release notes", after.field.text)
    }

    /** An update ends the app, so it waits while something typed is on its way. */
    @Test
    fun theAppIsNotDoneWhileAMessageIsOnItsWay() = runTest(main.dispatcher) {
        val app = App(this, computer("c2"))
        app.open("c2")
        assertFalse(app.keeper.unfinished)
        app.on(ComposerEvent.DraftChanged(ComposerDraft("did it")))
        assertTrue("the disk does not have it yet", app.keeper.unfinished)
        app.passes()
        assertFalse("a draft can wait for good", app.keeper.unfinished)
        app.send("did it get there")
        app.passes()
        assertTrue("the computer has not said that it has it", app.keeper.unfinished)
        app.then { app.ws.has("c2", app.ws.promptFlow("c2").value.turnId!!.value, "did it get there") }
        app.passes()
        assertFalse(app.keeper.unfinished)
    }

    @Test
    fun theAppIsNotDoneWhileAMessageWaitsForItsTurn() = runTest(main.dispatcher) {
        val app = App(this, computer().apply { works("c2", "t-now") })
        app.open("c2")
        app.send("first")
        app.passes()
        assertTrue(app.keeper.unfinished)
    }

    @Test
    fun theAppIsNotDoneWhileAnAgentStarts() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val app = App(this, computer().apply { agentStart = up::await; newChatResult = NewChatResult.Failed("spawn_failed", "npx not found") })
        app.startChat("p-web", "write the release notes")
        app.passes()
        assertTrue(app.keeper.unfinished)
        app.then { up.complete(Unit) }
        app.passes()
        assertEquals("write the release notes", app.homeField)
        assertFalse("its words are a draft again", app.keeper.unfinished)
    }

    @Test
    fun theAppIsDoneWithAnAnswerThatIsNotSubmitted() = runTest(main.dispatcher) {
        val app = App(this, computer("c2"), questionOf = twoSteps)
        app.open("c2")
        app.then { app.ws.asksInWords("c2") }
        app.send("the blue one")
        app.passes()
        assertEquals("the blue one", app.card.ownWords().text)
        assertFalse(app.keeper.unfinished)
    }

    @Test
    fun theAppIsDoneWithAMessageThatWaitsForItsPerson() = runTest(main.dispatcher) {
        val before = App(this, computer().apply { works("c2", "t-now") })
        before.open("c2")
        before.send("first")
        before.kill()

        val after = App(this, computer("c2").apply { unreadable += "c2" })
        after.open("c2")
        after.passes()
        assertTrue(after.chat.composer.value.queue.single().doubt)
        assertFalse(after.keeper.unfinished)
    }

    /** The agent of [chat] asks something that is answered in the person's own words. */
    private fun FakeWorkspace.asksInWords(chat: String) {
        val flow = transcriptOf(chat)
        val card = QuestionCard("q-1", SessionId(chat), AgentId("agent-1"), "Which one?", listOf(QuestionOption("a", "A"), QuestionOption("b", "B"))).copy(allowFreeText = true)
        flow.value = flow.value.copy(pendingQuestions = listOf(card))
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
