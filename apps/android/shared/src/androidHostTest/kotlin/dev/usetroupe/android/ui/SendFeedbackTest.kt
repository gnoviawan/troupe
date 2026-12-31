package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.PromptError
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeConnectors
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.BannerAction
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.SendMode
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.ThinkingStep
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.work.TurnActivityItem
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** A message shows from the tap on, and the host's echo, or its refusal, takes over from there. */
@OptIn(ExperimentalCoroutinesApi::class)
class SendFeedbackTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val claude = TranscriptAgent(Fixtures.claude.name, ChatMapping.logo(Fixtures.claude))
    private val gemini = TranscriptAgent(Fixtures.gemini.name, ChatMapping.logo(Fixtures.gemini))

    /** The screens on one [FakeWorkspace], wired as the app wires them. */
    private inner class Phone(private val scope: TestScope, val ws: FakeWorkspace = FakeWorkspace(), compute: CoroutineDispatcher = main.dispatcher) {
        val sessions = FakeSessions(ws)
        val places = InMemoryLastPlaceStore()
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, compute = main.dispatcher)
        val shell = ShellViewModel(sessions, FakeHostsPort(), places, clock = { Fixtures.NOW }, starts = launcher.starts)
        val chat = ChatViewModel(sessions, places, clock = { Fixtures.NOW }, compute = compute, starts = launcher.starts, mediaLoader = mediaOf(sessions))
        val shown = mutableListOf<ChatTranscriptUiState>()

        init {
            scope.backgroundScope.launch { launcher.state.collect {} }
            scope.backgroundScope.launch { shell.state.collect {} }
            scope.backgroundScope.launch { chat.composer.collect {} }
            scope.backgroundScope.launch { chat.transcript.collect { shown += it } }
            scope.runCurrent()
        }

        val transcript get() = chat.transcript.value
        val composer get() = chat.composer.value
        val step get() = transcript.thinking?.step

        /** The turns that read as running. */
        val openWork get() = transcript.rows.count { row ->
            val item = ((row as? TranscriptRow.AgentWork)?.work as? WorkTranscriptItem)?.item
            (item as? TurnActivityItem)?.active == true
        }
        val notice get() = (composer.notice as? ComposerNotice.TurnError)?.message

        fun open(id: String) {
            chat.show(id)
            scope.runCurrent()
        }

        fun send(draft: ComposerDraft) {
            chat.onComposer(ComposerEvent.DraftChanged(draft))
            scope.runCurrent()
            chat.onComposer(ComposerEvent.Send)
            scope.runCurrent()
        }

        fun send(text: String) = send(ComposerDraft(text))

        fun startChat(text: String): ChatStart {
            launcher.open("p-web")
            launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft(text)))
            scope.runCurrent()
            launcher.onEvent(LauncherEvent.Launch)
            scope.runCurrent()
            return launcher.starts.value.values.single { it.send.text == text }
        }

        fun show(start: ChatStart) {
            shell.setChatOnScreen(start.id)
            open(start.id)
        }

        fun bubbles(text: String) = transcript.rows.filterIsInstance<TranscriptRow.User>().filter { it.text == text }
    }

    private fun prompt(ws: FakeWorkspace, chatId: String) = ws.promptFlow(chatId)

    @Test
    fun aLiveChatShowsTheMessageBeforeTheHostAnswersAndTheEchoIsTheSameRow() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Now the signup test")

        val sent = phone.transcript.rows.last() as TranscriptRow.User
        assertEquals("Now the signup test", sent.text)
        assertEquals(ThinkingStep.Replying, phone.step)
        assertEquals("there is a turn to stop", SendMode.Stop, phone.composer.sendMode)
        assertTrue(phone.composer.draft.isBlank)

        phone.ws.echo("c2", "Now the signup test")
        runCurrent()
        val echoed = phone.transcript.rows.last() as TranscriptRow.User
        assertEquals("the same row, no longer on its way", sent.copy(pending = false), echoed)
        assertEquals(1, phone.bubbles("Now the signup test").size)
        assertEquals(ThinkingStep.Replying, phone.step)
    }

    @Test
    fun aPhotoShowsFromTheTapOnAndTheEchoIsTheSameRow() = runTest(main.dispatcher) {
        val photo = PendingAttachment.Image("a1", "beach.jpg", "image/jpeg", "aGk=")
        val picture = ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")
        for (words in listOf("What is this", "")) {
            val phone = Phone(this, FakeWorkspace().apply { live("c2") })
            phone.open("c2")
            phone.send(ComposerDraft(words, attachments = listOf(photo)))

            val sent = phone.transcript.rows.last() as TranscriptRow.User
            assertEquals(words, sent.text)
            assertEquals(listOf("Image"), sent.attachments.map { it.name })
            assertTrue(sent.pending)

            phone.ws.echo("c2", words, blocks = listOfNotNull(ContentBlock.Text(words).takeIf { words.isNotEmpty() }, picture))
            runCurrent()
            assertEquals(sent.copy(pending = false), phone.transcript.rows.last())
        }
    }

    @Test
    fun theMessageAndTheSpinnerDoNotWaitForTheTranscriptToBeComputed() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(this, FakeWorkspace().apply { agentStart = up::await }, compute = StandardTestDispatcher(testScheduler))
        phone.open("c2")
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep going")))
        runCurrent()
        phone.chat.onComposer(ComposerEvent.Send)
        assertEquals("before anything else runs", 1, phone.bubbles("Keep going").size)
        assertEquals(SendMode.Sending, phone.composer.sendMode)
        assertTrue(phone.composer.draft.isBlank)

        phone.shown.clear()
        up.complete(Unit)
        runCurrent()
        phone.ws.echo("c2", "Keep going")
        runCurrent()
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        assertTrue("never gone and never twice", phone.shown.all { state -> state.rows.count { it is TranscriptRow.User && it.text == "Keep going" } == 1 })
        assertEquals(false, (phone.transcript.rows.last() as TranscriptRow.User).pending)
    }

    @Test
    fun aStoppedAgentStartsUnderTheMessage() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(this, FakeWorkspace().apply { agentStart = up::await })
        phone.open("c2")
        phone.send("Keep going")

        assertEquals("Keep going", (phone.transcript.rows.last() as TranscriptRow.User).text)
        assertEquals(ThinkingStep.StartingAgent(claude), phone.step)
        assertEquals("nothing to stop yet", SendMode.Sending, phone.composer.sendMode)
        assertTrue(phone.ws.submitted.isEmpty())

        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("and then this")))
        phone.chat.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals("the next one waits in the composer", "and then this", phone.composer.draft.text)

        up.complete(Unit)
        runCurrent()
        phone.ws.echo("c2", "Keep going")
        runCurrent()
        assertEquals(1, phone.bubbles("Keep going").size)
        assertEquals(1, phone.ws.submitted.size)
        assertEquals("and then this", phone.composer.draft.text)
    }

    /** Until the echo opens the turn, the host's activity watch still calls this chat idle. */
    @Test
    fun aHostThatStillCallsTheChatIdleDoesNotEndTheWait() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(this, FakeWorkspace().apply { agentStart = up::await })
        val status = mutableListOf<ChatHeaderStatus?>()
        backgroundScope.launch { phone.chat.status.collect { status += it } }
        fun hostSays(works: Boolean?) {
            phone.ws.transcriptOf("c2").update { TranscriptFold.hostActivity(it, works) }
            runCurrent()
        }
        hostSays(works = false)
        phone.open("c2")
        phone.send("Keep going")
        assertEquals(ChatHeaderStatus.Working, phone.chat.status.value)
        status.clear()

        for (works in listOf(false, null, false)) {
            hostSays(works)
            assertEquals(1, phone.bubbles("Keep going").size)
            assertEquals(ThinkingStep.StartingAgent(claude), phone.step)
            assertEquals(SendMode.Sending, phone.composer.sendMode)
        }

        up.complete(Unit)
        runCurrent()
        for (works in listOf(true, false)) {
            hostSays(works)
            assertEquals(1, phone.bubbles("Keep going").size)
            assertEquals("the turn before it stays over", 0, phone.openWork)
            assertEquals(ThinkingStep.Replying, phone.step)
            assertEquals(SendMode.Stop, phone.composer.sendMode)
        }

        phone.ws.echo("c2", "Keep going")
        runCurrent()
        assertEquals(1, phone.bubbles("Keep going").size)
        assertEquals("an open turn outlasts an idle word that is late", ThinkingStep.Replying, phone.step)
        assertTrue("the top bar read $status", status.all { it == ChatHeaderStatus.Working })
    }

    @Test
    fun workOutsideATurnGoesOnWhileAMessageIsSent() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { agentStart = CompletableDeferred<Unit>()::await })
        phone.ws.transcriptOf("c2").update { TranscriptFold.hostActivity(it.copy(agentWorking = true), works = true) }
        phone.open("c2")
        val before = phone.openWork
        phone.send("Keep going")
        assertEquals("it is on its way", 1, phone.bubbles("Keep going").size)
        assertEquals("the rows of the work before it stay as they are", before, phone.openWork)
        assertEquals(1, before)
    }

    @Test
    fun aSecondTapSendsNothingMore() = runTest(main.dispatcher) {
        val phone = Phone(this)
        phone.open("c2")
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Once")))
        runCurrent()
        repeat(2) { phone.chat.onComposer(ComposerEvent.Send) }
        runCurrent()
        assertEquals(1, phone.ws.submitted.size)

        phone.launcher.open("p-web")
        phone.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Once")))
        runCurrent()
        repeat(2) { phone.launcher.onEvent(LauncherEvent.Launch) }
        runCurrent()
        assertEquals(1, phone.ws.newChats.size)
    }

    @Test
    fun anEchoThatArrivesAfterTheReplyStillMakesOneBubble() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Quick one")
        val turn = prompt(phone.ws, "c2").value.turnId!!
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null) }
        runCurrent()
        assertEquals("still there while the echo is on its way", 1, phone.bubbles("Quick one").size)

        phone.ws.echo("c2", "Quick one", turn)
        runCurrent()
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        assertEquals(1, phone.bubbles("Quick one").size)
        assertTrue("nothing comes back", phone.composer.draft.isBlank)
    }

    @Test
    fun aMessageTheHostRewroteReadsAsTheHostHasIt() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("raw words")
        phone.ws.echo("c2", "the host's words")
        runCurrent()
        assertEquals(0, phone.bubbles("raw words").size)
        assertEquals(1, phone.bubbles("the host's words").size)
    }

    @Test
    fun aMessageABusyHostTurnedDownWaitsInTheQueueOnly() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Later then")
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null, queued = listOf(QueuedPrompt("q1", "Later then", 1))) }
        runCurrent()
        assertEquals(0, phone.bubbles("Later then").size)
        assertEquals(listOf("q1"), phone.composer.queue.map { it.id })

        prompt(phone.ws, "c2").update { it.copy(running = true, turnId = TurnId("t-later"), queued = emptyList()) }
        phone.ws.echo("c2", "Later then")
        runCurrent()
        assertEquals(1, phone.bubbles("Later then").size)
    }

    /** On a queued main thread the message reaches the screen's inputs ahead of the turn it opened. */
    @Test
    fun aMessageInAnIdleChatWithAHeldQueueNeverLeavesTheScreen() {
        val queued = StandardTestDispatcher(main.dispatcher.scheduler)
        Dispatchers.setMain(queued)
        runTest(queued) {
            val phone = Phone(this, FakeWorkspace().apply { live("c2") }, compute = queued)
            prompt(phone.ws, "c2").update { it.copy(queued = listOf(QueuedPrompt("q1", "Held", 1))) }
            phone.open("c2")
            phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep going")))
            runCurrent()
            phone.shown.clear()

            phone.chat.onComposer(ComposerEvent.Send)
            runCurrent()
            assertEquals(1, phone.bubbles("Keep going").size)
            phone.ws.echo("c2", "Keep going")
            runCurrent()
            advanceTimeBy(ChatViewModel.ECHO_DRAWN_MS + 1)

            assertEquals("the echo has it now", false, (phone.transcript.rows.last() as TranscriptRow.User).pending)
            assertEquals(listOf(1), phone.shown.map { state -> state.rows.count { it is TranscriptRow.User && it.text == "Keep going" } }.distinct())
            assertEquals(listOf("q1"), phone.composer.queue.map { it.id })
        }
    }

    @Test
    fun aTurnThatEndsAheadOfItsEchoKeepsItsMessageWhileTheQueueMovesOn() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Quick one")
        val turn = prompt(phone.ws, "c2").value.turnId!!
        prompt(phone.ws, "c2").update { it.copy(turnId = TurnId("t-next"), queued = listOf(QueuedPrompt("q2", "Last one", 2))) }
        runCurrent()
        assertEquals(1, phone.bubbles("Quick one").size)

        phone.ws.echo("c2", "Quick one", turn)
        runCurrent()
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        assertEquals(1, phone.bubbles("Quick one").size)
    }

    @Test
    fun aMessageForABusyChatGoesStraightToTheQueue() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("First")
        phone.ws.echo("c2", "First")
        runCurrent()
        phone.send("Second")
        assertEquals(0, phone.bubbles("Second").size)
        assertEquals(1, phone.composer.queue.size)
        assertEquals("the first one stays", 1, phone.bubbles("First").size)
    }

    @Test
    fun aMessageWaitingForItsEchoOutlivesTheNextOneAndACancelledSwitch() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini)).apply { live("c2") })
        phone.open("c2")
        phone.send("First")
        phone.send("Second")
        assertEquals(1, phone.composer.queue.size)
        assertEquals("First has no echo yet", 1, phone.bubbles("First").size)

        phone.ws.switchOutcomes.emit(SwitchOutcome.Cancelled(SessionId("c2")))
        runCurrent()
        assertEquals(1, phone.bubbles("First").size)
    }

    @Test
    fun aSendWithoutTheConnectionSaysSoAndGoesOutOnce() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.sessions.setLink(LinkState.Reconnecting(1))
        phone.send("From the tunnel")
        assertEquals(ThinkingStep.Connecting, phone.step)

        phone.sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(ThinkingStep.Replying, phone.step)
        phone.ws.echo("c2", "From the tunnel")
        runCurrent()
        assertEquals(1, phone.bubbles("From the tunnel").size)
        assertEquals(1, phone.ws.submitted.size)
    }

    @Test
    fun aRefusedMessageComesBackWholeAheadOfWhatWasTypedSince() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        val photo = PendingAttachment.Image("a1", "shot.png", "image/png", "AAAA")
        phone.send(ComposerDraft("What is this", attachments = listOf(photo)))
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("never mind")))
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null, lastError = PromptError("agent_auth_required", "Sign in to Claude first.")) }
        runCurrent()
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        runCurrent()

        assertEquals(0, phone.bubbles("What is this").size)
        assertNull(phone.transcript.thinking)
        assertEquals("What is this\nnever mind", phone.composer.draft.text)
        assertEquals(listOf<PendingAttachment>(photo), phone.composer.draft.attachments)
        assertEquals("Sign in to Claude first.", phone.notice)

        phone.chat.onComposer(ComposerEvent.RetryTurn)
        runCurrent()
        assertEquals("Retry sends what came back", 1, phone.bubbles("What is this\nnever mind").size)
        assertTrue(phone.composer.draft.isBlank)
        assertEquals(2, phone.ws.submitted.size)
    }

    @Test
    fun aCardsButtonSendsAsTheReaderAndLeavesTheDraftAlone() = runTest(main.dispatcher) {
        val phone = Phone(this)
        backgroundScope.launch { phone.chat.cards.collect {} }
        phone.ws.live("c2")
        phone.open("c2")
        assertNull("off until the setting says on", phone.chat.cards.value)

        phone.ws.cards.value = true
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("half a thought")))
        runCurrent()
        phone.chat.cards.value!!.onSend("Plan for 4 people")
        runCurrent()

        assertEquals(listOf("Plan for 4 people"), phone.ws.submitted.map { it.third })
        assertEquals(1, phone.bubbles("Plan for 4 people").size)
        assertEquals(ComposerDraft("half a thought"), phone.composer.draft)
    }

    @Test
    fun retryOnARefusedMessageThatWasClearedNeverSendsAnOlderOne() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Not this")
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null, lastError = PromptError(null, "Refused.")) }
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        runCurrent()
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft()))
        runCurrent()

        phone.chat.onComposer(ComposerEvent.RetryTurn)
        runCurrent()
        assertNull("nothing is left to try again", phone.notice)
        phone.open("c1")
        phone.open("c2")
        assertNull(phone.notice)
        assertEquals(1, phone.ws.submitted.size)
    }

    @Test
    fun aMessageWhoseTurnEndedWhileItsChatWasClosedStaysUntilTheLogIsRead() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Read the log first")
        val turn = checkNotNull(prompt(phone.ws, "c2").value.turnId)
        phone.ws.transcriptOf("c2").update { it.copy(catchingUp = true) }
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null) }
        runCurrent()
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS * 10)
        runCurrent()
        assertEquals(1, phone.bubbles("Read the log first").size)

        phone.ws.echo("c2", "Read the log first", turn)
        phone.ws.transcriptOf("c2").update { it.copy(catchingUp = false) }
        runCurrent()
        assertEquals(1, phone.bubbles("Read the log first").size)
    }

    @Test
    fun aTurnThatFailsAfterTheEchoKeepsItsMessageInTheChat() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { live("c2") })
        phone.open("c2")
        phone.send("Do it")
        phone.ws.echo("c2", "Do it")
        runCurrent()
        prompt(phone.ws, "c2").update { it.copy(running = false, turnId = null, lastError = PromptError(null, "The agent crashed.")) }
        advanceTimeBy(ChatViewModel.ECHO_GRACE_MS + 1)
        runCurrent()
        assertEquals(1, phone.bubbles("Do it").size)
        assertTrue(phone.composer.draft.isBlank)
        assertEquals("The agent crashed.", phone.notice)
    }

    @Test
    fun anAgentThatDoesNotStartGivesTheMessageBackEvenToAReaderWhoLeft() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(
            this,
            FakeWorkspace().apply {
                agentStart = up::await
                reopenFailure = ReopenResult.Failed("spawn_failed", "npx not found")
            },
        )
        phone.open("c2")
        phone.send("Are you there")
        phone.open("c3")
        up.complete(Unit)
        runCurrent()
        assertTrue("another chat's composer is left alone", phone.composer.draft.isBlank)
        assertNull(phone.notice)

        phone.open("c2")
        assertEquals("Are you there", phone.composer.draft.text)
        assertEquals("npx not found", phone.notice)
        assertEquals(0, phone.bubbles("Are you there").size)

        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft()))
        phone.ws.reopenFailure = null
        phone.chat.onComposer(ComposerEvent.RetryTurn)
        runCurrent()
        assertNull("the agent is up", phone.notice)
        assertTrue("and nothing was sent in place of the cleared message", phone.ws.submitted.isEmpty())
    }

    @Test
    fun aStartThatWaitsForTheConnectorsSaysSo() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val computer = FakeConnectors()
        val phone = Phone(
            this,
            FakeWorkspace().apply {
                agentStart = up::await
                composerConnectors = computer
            },
        )
        phone.open("c2")
        phone.send("Take your time")
        assertEquals(ThinkingStep.StartingAgent(claude), phone.step)

        computer.holdsStart.value = true
        runCurrent()
        assertEquals(ThinkingStep.ReadingConnectors, phone.step)
        computer.holdsStart.value = false
        runCurrent()
        assertEquals(ThinkingStep.StartingAgent(claude), phone.step)
    }

    @Test
    fun aMessageOnItsWayIsStillThereAfterAVisitElsewhere() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(this, FakeWorkspace().apply { agentStart = up::await })
        phone.open("c2")
        phone.send("Take your time")
        phone.open("c3")
        assertEquals(0, phone.bubbles("Take your time").size)
        phone.open("c2")
        assertEquals(1, phone.bubbles("Take your time").size)
        assertEquals(ThinkingStep.StartingAgent(claude), phone.step)
    }

    @Test
    fun aSwitchCarriesTheMessageIntoTheNewAgentsChat() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini)).apply {
            transcript("c-switched", TranscriptModel(SessionId("c-switched"), hasOlder = false))
            switchResult = { SwitchOutcome.Cancelled(SessionId("none")) }
        }
        val phone = Phone(this, ws)
        phone.open("c2")
        phone.chat.onComposer(ComposerEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.gemini.configId)))
        runCurrent()
        phone.send("Carry on")
        assertEquals(1, phone.bubbles("Carry on").size)
        assertEquals("the new agent is the one that starts", ThinkingStep.StartingAgent(gemini), phone.step)

        phone.shown.clear()
        ws.switchOutcomes.emit(SwitchOutcome.Switched(SessionId("c2"), SessionId("c-switched"), markerSaved = true, handoffError = null))
        runCurrent()
        assertEquals(1, phone.bubbles("Carry on").size)
        assertEquals("c-switched", phone.places.load().chatId)
        assertTrue("the page never blanks", phone.shown.all { it.phase == ChatPhase.Ready && it.rows.isNotEmpty() })
    }

    @Test
    fun aSwitchThatFailsGivesTheMessageBack() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini)).apply {
            switchResult = { SwitchOutcome.RolledBack(it, SwitchStep.Session, "npx not found") }
        }
        val phone = Phone(this, ws)
        phone.open("c2")
        phone.chat.onComposer(ComposerEvent.Picker(ModelPickerEvent.PickAgent(Fixtures.gemini.configId)))
        runCurrent()
        phone.send("Carry on")
        assertEquals(0, phone.bubbles("Carry on").size)
        assertEquals("Carry on", phone.composer.draft.text)
        assertEquals("${ChatViewModel.SWITCH_PREFIX} npx not found", phone.notice)
    }

    @Test
    fun aNewChatShowsAtOnceAndBecomesTheHostsChatInPlace() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val ws = FakeWorkspace().apply {
            agentStart = up::await
            transcript("c-new", TranscriptModel(SessionId("c-new")))
        }
        val phone = Phone(this, ws)
        val start = phone.startChat("Write the release notes")
        assertTrue("the launcher is ready for another", phone.launcher.state.value.draft.isBlank)
        assertEquals("and says one is on its way", SendMode.Sending, phone.launcher.state.value.sendMode)
        phone.show(start)

        assertEquals(1, phone.bubbles("Write the release notes").size)
        assertEquals(ThinkingStep.StartingAgent(claude), phone.step)
        assertEquals(SendMode.Sending, phone.composer.sendMode)
        assertEquals("Write the release notes", phone.shell.state.value.title)
        assertNull("the host has no such chat to come back to", phone.places.load().chatId)

        phone.shown.clear()
        phone.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("and tag it")))
        up.complete(Unit)
        runCurrent()
        assertEquals("c-new", phone.places.load().chatId)
        assertEquals(SendMode.SendDisabled, phone.launcher.state.value.sendMode)
        assertEquals("the page's own route change finds it there", "c-new", phone.launcher.starts.value[start.id]?.startedAs?.value)
        phone.shell.setChatOnScreen("c-new")
        phone.open("c-new")
        ws.echo("c-new", "Write the release notes")
        runCurrent()

        assertEquals(1, phone.bubbles("Write the release notes").size)
        assertEquals("one row through all of it", setOf(start.send.key), phone.shown.flatMap { it.rows }.map { it.key }.toSet())
        assertTrue("the page never blanks", phone.shown.all { it.phase == ChatPhase.Ready })
        assertTrue("nothing is older than the first message", phone.shown.all { it.olderHistory.atHead })
        assertEquals("and tag it", phone.composer.draft.text)
        assertEquals("Write the release notes", phone.shell.state.value.title)
        assertEquals(1, ws.newChats.size)
    }

    @Test
    fun aNewChatsPageDoesNotWaitForAnythingButItsMessage() = runTest(main.dispatcher) {
        val phone = Phone(this, FakeWorkspace().apply { agentStart = CompletableDeferred<Unit>()::await })
        val start = phone.startChat("Something new")
        val tapped = testScheduler.currentTime
        phone.chat.showStart(start.id)
        assertEquals(tapped, testScheduler.currentTime)
        assertEquals(1, phone.bubbles("Something new").size)
    }

    @Test
    fun aNewChatLeftWhileItStartsDoesNotPullTheReaderBack() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val phone = Phone(this, FakeWorkspace().apply { agentStart = up::await; transcript("c-new", TranscriptModel(SessionId("c-new"))) })
        phone.show(phone.startChat("Write the release notes"))
        phone.open("c2")
        up.complete(Unit)
        runCurrent()
        assertEquals("c2", phone.places.load().chatId)

        phone.open("c-new")
        assertEquals("the message waits in its chat", 1, phone.bubbles("Write the release notes").size)
    }

    @Test
    fun aNewChatThatDoesNotStartGivesTheLauncherItsMessageBack() = runTest(main.dispatcher) {
        val up = CompletableDeferred<Unit>()
        val ws = FakeWorkspace().apply {
            agentStart = up::await
            newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        }
        val phone = Phone(this, ws)
        phone.show(phone.startChat("Write the release notes"))
        phone.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("something else")))
        up.complete(Unit)
        runCurrent()

        val launcher = phone.launcher.state.value
        assertTrue(phone.launcher.starts.value.isEmpty())
        assertEquals("Write the release notes\nsomething else", launcher.draft.text)
        assertEquals("npx not found", launcher.banner?.body)
        assertTrue(launcher.canLaunch)

        phone.launcher.onEvent(LauncherEvent.BannerActionTapped(BannerAction.TryAgain))
        runCurrent()
        assertEquals("Retry sends what came back", 2, ws.newChats.size)
    }
}
