package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ControlPick
import dev.usetroupe.android.core.data.domain.ControlResult
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** A model, a mode or an option picked in a chat whose agent is not running, or did not answer yet. */
@OptIn(ExperimentalCoroutinesApi::class)
class RestingChatPicksTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val ws = FakeWorkspace().apply { liveControls["c2"] = MutableStateFlow(Fixtures.controls) }

    /** Chat c2, which has no agent. */
    private fun TestScope.openChat(): ChatViewModel {
        val chat = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }, compute = main.dispatcher, mediaLoader = mediaOf())
        backgroundScope.launch { chat.composer.collect {} }
        chat.show("c2")
        runCurrent()
        return chat
    }

    private fun TestScope.pick(chat: ChatViewModel, event: ModelPickerEvent) {
        chat.onComposer(ComposerEvent.Picker(event))
        runCurrent()
    }

    private fun TestScope.send(chat: ChatViewModel, text: String) {
        chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft(text)))
        runCurrent()
        chat.onComposer(ComposerEvent.Send)
        runCurrent()
    }

    private fun notice(chat: ChatViewModel) = chat.composer.value.notice as? ComposerNotice.TurnError

    @Test
    fun aPickInARestingChatShowsInTheChip() = runTest(main.dispatcher) {
        val chat = openChat()
        assertEquals("Sonnet 5.5", chat.composer.value.picker.label)

        pick(chat, ModelPickerEvent.SelectModel("opus"))
        assertEquals("Opus 5.5", chat.composer.value.picker.label)
        assertNull(notice(chat))

        pick(chat, ModelPickerEvent.SetOption(ChatMapping.MODE_OPTION_ID, "default"))
        pick(chat, ModelPickerEvent.SetOption("thought_level", "low"))
        assertEquals(
            listOf("c2" to ControlPick.Model("opus"), "c2" to ControlPick.Mode("default"), "c2" to ControlPick.Option("thought_level", JsonPrimitive("low"))),
            ws.picks,
        )
    }

    @Test
    fun aRefusedPickSaysSoUntilTheNextOne() = runTest(main.dispatcher) {
        val chat = openChat()
        ws.pickResult = ControlResult.Failed("pick_refused", "Claude Code did not switch to the model you picked.")

        pick(chat, ModelPickerEvent.SelectModel("opus"))

        val refused = notice(chat)
        assertEquals(ChatViewModel.MODEL_NOT_CHANGED, refused?.title)
        assertEquals("Claude Code did not switch to the model you picked.", refused?.message)
        assertEquals("there is no message to send again", false, refused?.canRetry)
        assertEquals("Sonnet 5.5", chat.composer.value.picker.label)

        ws.pickResult = ControlResult.Ok
        pick(chat, ModelPickerEvent.SelectModel("opus"))
        assertNull(notice(chat))
    }

    @Test
    fun aMessageWhosePicksWereRefusedComesBackWithTheReason() = runTest(main.dispatcher) {
        val chat = openChat()
        ws.reopenFailure = ReopenResult.Failed("pick_refused", "Claude Code did not switch to the mode shown.")

        send(chat, "Go on")

        assertEquals("Go on", chat.composer.value.draft.text)
        assertEquals(ChatViewModel.SEND_FAILED, notice(chat)?.title)
        assertEquals("Claude Code did not switch to the mode shown.", notice(chat)?.message)
        assertTrue(ws.submitted.isEmpty())
    }

    @Test
    fun aMessageWaitsForThePickARunningAgentHasNotAnswered() = runTest(main.dispatcher) {
        val answered = CompletableDeferred<Unit>()
        ws.live("c2")
        ws.settling += "c2"
        ws.agentStart = answered::await
        val chat = openChat()

        send(chat, "Go on")
        assertTrue(ws.submitted.isEmpty())

        answered.complete(Unit)
        runCurrent()
        assertEquals(listOf("Go on"), ws.submitted.map { it.third })
    }
}
