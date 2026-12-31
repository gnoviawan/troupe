package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.transcript.ThinkingStep
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** From Send until the chats a message names are read: it shows in its own chat, and holds back nothing else. */
@OptIn(ExperimentalCoroutinesApi::class)
class NamedChatSendTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val webhooks = ChatMention("c3", "Billing webhook retries", "billing-api")
    private val named = "do it as in ${webhooks.token.raw} please"

    /** A phone whose computer answers for the named chat when [read] completes. */
    private inner class Phone(private val scope: TestScope, val ws: FakeWorkspace = FakeWorkspace(entries = listOf(Fixtures.claude, Fixtures.gemini))) {
        val read = CompletableDeferred<Unit>()
        val chat = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        val composer get() = chat.composer.value
        val transcript get() = chat.transcript.value
        val sent get() = ws.submitted.map { (chat, agent, _) -> chat to agent.value }
        val queue get() = composer.queue.map { it.editText to it.reading }
        val onItsWay get() = transcript.rows.filterIsInstance<TranscriptRow.User>().filter { it.pending }.map { it.text }

        init {
            ws.beforeTail = { read.await() }
            ws.tails["c3"] = said("retry it twice")
            scope.backgroundScope.launch { chat.composer.collect {} }
            scope.backgroundScope.launch { chat.transcript.collect {} }
        }

        fun open(id: String) {
            chat.show(id)
            scope.runCurrent()
        }

        fun send(display: String) {
            on(ComposerEvent.DraftChanged(ComposerDraft.fromDisplay(display)))
            on(ComposerEvent.Send)
        }

        fun steer(display: String) {
            on(ComposerEvent.DraftChanged(ComposerDraft.fromDisplay(display)))
            on(ComposerEvent.Steer)
        }

        fun on(event: ComposerEvent) {
            chat.onComposer(event)
            scope.runCurrent()
        }

        fun pick(agentId: String) {
            on(ComposerEvent.Picker(ModelPickerEvent.Open))
            on(ComposerEvent.Picker(ModelPickerEvent.PickAgent(agentId)))
        }

        fun answer() {
            read.complete(Unit)
            scope.runCurrent()
        }
    }

    private fun said(text: String, chat: String = "c3") = TranscriptModel(
        chatId = SessionId(chat),
        items = listOf(TranscriptItem.UserMessage("turn:$chat", 1, TurnId(chat), listOf(ContentBlock.Text(text)), text)),
        lastSeq = 1,
    )

    private fun TestScope.busyPhone() = Phone(this).apply {
        ws.live("c1")
        ws.promptFlow("c1").value = ws.promptFlow("c1").value.copy(running = true, turnId = TurnId("t-now"))
        open("c1")
    }

    @Test
    fun aMessageForAWorkingChatIsInTheQueueFromTheTapOn() = runTest(main.dispatcher) {
        val phone = busyPhone()
        phone.send(named)

        assertTrue(phone.composer.draft.isBlank)
        assertEquals(listOf(named to true), phone.queue)
        assertTrue(phone.ws.submitted.isEmpty())

        phone.answer()
        assertEquals("one row, now the computer's", listOf(named to false), phone.queue)
        assertEquals(listOf("c1" to "agent-1"), phone.sent)
    }

    @Test
    fun aSteerGoesIntoTheTurnWithTheChatItNames() = runTest(main.dispatcher) {
        val phone = busyPhone()
        phone.steer(named)
        assertTrue(phone.composer.draft.isBlank)
        assertEquals("in the queue while the chat is read", listOf(named to true), phone.queue)

        phone.answer()
        assertTrue("the turn goes on with it", phone.queue.isEmpty() && phone.ws.submitted.isEmpty())
        val transcript = (phone.ws.steers.single().second!!.wire.last() as ContentBlock.Text).text
        assertTrue(transcript, "User: retry it twice" in transcript)
    }

    @Test
    fun aSteerWhoseTurnEndsDuringTheReadIsANormalMessage() = runTest(main.dispatcher) {
        val phone = busyPhone()
        phone.steer(named)
        phone.ws.promptFlow("c1").value = PromptState()
        phone.answer()
        assertTrue(phone.ws.steers.isEmpty())
        assertEquals(listOf("c1" to "agent-1"), phone.sent)
    }

    @Test
    fun aMessageThatNamesNoChatGoesPastOneThatIsStillBeingRead() = runTest(main.dispatcher) {
        val phone = busyPhone()
        phone.send(named)
        phone.send("and run the tests")
        assertEquals(listOf("and run the tests" to false, named to true), phone.queue)
        phone.answer()
        assertEquals(listOf("and run the tests" to false, named to false), phone.queue)
    }

    @Test
    fun aMessageThatIsStillBeingReadCanBeRemovedAndEdited() = runTest(main.dispatcher) {
        val phone = busyPhone()
        phone.send(named)
        phone.on(ComposerEvent.RemoveQueued(phone.composer.queue.single().id))
        assertTrue(phone.queue.isEmpty())

        phone.send(named)
        phone.on(ComposerEvent.EditQueued(phone.composer.queue.single().id))
        assertTrue(phone.queue.isEmpty())
        assertEquals(named, phone.composer.draft.displayText())

        phone.answer()
        assertTrue("neither goes out behind the user's back", phone.ws.submitted.isEmpty())
    }

    @Test
    fun aMessageInAnotherChatDoesNotWaitForTheReadOfThisOne() = runTest(main.dispatcher) {
        val phone = Phone(this).apply { ws.live("c2"); ws.live("c4", "agent-4") }
        phone.open("c2")
        phone.send(named)
        phone.open("c4")
        phone.send("hi")
        assertEquals(listOf("c4" to "agent-4"), phone.sent)
        assertEquals(listOf("hi"), phone.onItsWay)

        phone.answer()
        assertEquals(listOf("c4" to "agent-4", "c2" to "agent-1"), phone.sent)
    }

    @Test
    fun aMessageForAnIdleChatShowsThatTheChatsAreBeingRead() = runTest(main.dispatcher) {
        val phone = Phone(this).apply { ws.live("c2") }
        phone.open("c2")
        phone.send(named)
        assertEquals(1, phone.onItsWay.size)
        assertEquals(ThinkingStep.ReadingChats, phone.transcript.thinking?.step)

        phone.answer()
        assertEquals(1, phone.onItsWay.size)
        assertEquals(ThinkingStep.Replying, phone.transcript.thinking?.step)
    }

    @Test
    fun aClosedChatReadsFirstAndThenStartsItsAgent() = runTest(main.dispatcher) {
        val phone = Phone(this)
        val up = CompletableDeferred<Unit>()
        phone.ws.agentStart = up::await
        phone.open("c2")
        phone.send(named)
        assertEquals(ThinkingStep.ReadingChats, phone.transcript.thinking?.step)
        phone.answer()
        assertTrue(phone.transcript.thinking?.step is ThinkingStep.StartingAgent)
        up.complete(Unit)
        runCurrent()
        assertEquals(listOf("c2"), phone.ws.submitted.map { it.first })
    }

    @Test
    fun theAgentIsTheOneTheChatHasWhenTheReadIsOver() = runTest(main.dispatcher) {
        val phone = Phone(this).apply { ws.live("c2") }
        phone.open("c2")
        phone.send(named)
        phone.ws.live("c2", "agent-fresh")
        phone.answer()
        assertEquals(listOf("c2" to "agent-fresh"), phone.sent)
    }

    @Test
    fun aSwitchTakenBackDuringTheReadSendsToTheChatsOwnAgent() = runTest(main.dispatcher) {
        val phone = Phone(this).apply { ws.live("c2") }
        phone.open("c2")
        phone.pick(Fixtures.gemini.configId)
        phone.send(named)
        assertEquals(ThinkingStep.ReadingChats, phone.transcript.thinking?.step)
        phone.pick(Fixtures.claude.configId)
        phone.answer()

        assertTrue(phone.ws.switchSends.isEmpty())
        assertEquals(listOf("c2" to "agent-1"), phone.sent)
        phone.ws.echo("c2", named)
        runCurrent()
        phone.send("and now")
        assertEquals("the chat takes the next one", 2, phone.ws.submitted.size)
    }

    @Test
    fun aSwitchIsJudgedByItsOwnChatAndNotByTheOneOnScreen() = runTest(main.dispatcher) {
        val phone = Phone(this).apply {
            ws.live("c2")
            ws.live("c1")
            ws.transcript("c1", Fixtures.transcript("c1").copy(openTurn = TurnId("t-other"), runState = RunState.Running))
        }
        phone.open("c2")
        phone.pick(Fixtures.gemini.configId)
        phone.send(named)
        phone.open("c1")
        phone.answer()
        assertEquals(listOf("c2"), phone.ws.switchSends.map { it.first })

        phone.open("c2")
        assertNull("the other chat's turn refused nothing", phone.composer.notice)
    }

    @Test
    fun aNamedChatThatWentOnWithAnotherAgentIsReadWhole() = runTest(main.dispatcher) {
        val phone = Phone(this).apply {
            ws.live("c2")
            ws.tails["c9"] = said("and log each one", chat = "c9")
            val c3 = ws.chats.value.first { it.id.value == "c3" }
            ws.chats.value = ws.chats.value - c3 + c3.copy(id = SessionId("c9"), chainIds = listOf(SessionId("c3"), SessionId("c9")))
        }
        phone.open("c2")
        phone.send(named)
        phone.answer()
        val transcript = (phone.ws.submittedBlocks.single()!!.wire.last() as ContentBlock.Text).text
        assertTrue(transcript, "User: retry it twice" in transcript && "User: and log each one" in transcript)
        assertTrue(transcript, "with Claude Code" in transcript)
    }
}
