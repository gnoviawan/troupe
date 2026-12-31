package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.SendMode
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Words that wait for the no to a request, in a chat that keeps its unsent message on disk. */
@OptIn(ExperimentalCoroutinesApi::class)
class AnsweringAndDraftsTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private val ws = FakeWorkspace().apply {
        live("c1")
        live("c2")
        promptFlow("c1").value = PromptState(running = true)
        transcriptOf("c1").update {
            val card = PermissionCard(
                requestId = "req-1",
                sessionId = SessionId("c1"),
                agentId = AgentId("agent-1"),
                title = "rm -rf dist",
                kind = ToolKind.Execute,
                toolCallId = "tool-1",
                options = listOf(PermissionOption("yes", "Allow once", PermissionOptionKind.AllowOnce), PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce)),
            )
            it.copy(items = it.items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card))
        }
    }

    /** The app over the phone's files; another one is the app after it was closed. */
    private inner class App(private val test: TestScope) {
        val vm = ChatViewModel(
            FakeSessions(ws),
            InMemoryLastPlaceStore(),
            clock = { Fixtures.NOW },
            compute = main.dispatcher,
            drafts = DraftKeeper(FileDraftStore(temp.root.toOkioPath(), clock = { Fixtures.NOW }, io = main.dispatcher), test.backgroundScope),
            mediaLoader = mediaOf(),
        )
        val field get() = vm.composer.value.draft.text

        init {
            test.backgroundScope.launch { vm.composer.collect {} }
        }

        fun open(id: String) {
            vm.show(id)
            passes()
        }

        fun on(event: ComposerEvent) {
            vm.onComposer(event)
            passes()
        }

        fun type(text: String) = on(ComposerEvent.DraftChanged(ComposerDraft(text)))

        fun passes() {
            test.advanceTimeBy(1_000)
            test.runCurrent()
        }

        /** Types [WORDS] under the request of c1 and sends them. The no is on its way until [answered]. */
        fun sendsWords() {
            open("c1")
            ws.replies = CompletableDeferred()
            type(WORDS)
            on(ComposerEvent.Send)
            assertEquals(SendMode.Sending, vm.composer.value.sendMode)
        }

        fun answered() {
            ws.replies?.complete(Unit)
            passes()
        }
    }

    private fun sent() = ws.submitted.map { it.first to it.third }

    @Test
    fun wordsThatWentOutAfterTheirChatWasLeftAreNoDraftOfItAnyMore() = runTest(main.dispatcher) {
        val app = App(this)
        app.sendsWords()
        app.open("c2")
        app.type(WORDS)
        app.answered()
        assertEquals(listOf("c1" to WORDS), sent())
        assertEquals("the same words in another chat are not the ones that went out", WORDS, app.field)
        app.open("c1")
        assertEquals("", app.field)

        val after = App(this)
        after.open("c1")
        assertEquals("", after.field)
        after.open("c2")
        assertEquals(WORDS, after.field)
    }

    @Test
    fun aChatOpenedAgainStillWaitsAndEmptiesOnceTheWordsAreOut() = runTest(main.dispatcher) {
        val app = App(this)
        app.sendsWords()
        app.open("c2")
        app.open("c1")
        assertEquals(WORDS, app.field)
        assertEquals(SendMode.Sending, app.vm.composer.value.sendMode)
        app.on(ComposerEvent.Send)
        app.answered()
        assertEquals(listOf("c1" to WORDS), sent())
        assertEquals("", app.field)

        val after = App(this)
        after.open("c1")
        assertEquals("", after.field)
    }

    @Test
    fun wordsThatDidNotGoOutAreInTheirChatOnce() = runTest(main.dispatcher) {
        for (result in listOf(PermissionResult.Failed(null, "timeout"), PermissionResult.AlreadyResolved)) {
            for (openedAgainFirst in listOf(false, true)) {
                ws.permissionResult = result
                val app = App(this)
                app.sendsWords()
                app.open("c2")
                if (openedAgainFirst) app.open("c1")
                app.answered()
                app.open("c1")
                val case = "$result, opened again first: $openedAgainFirst"
                assertEquals(case, WORDS, app.field)
                assertTrue(case, app.vm.composer.value.notice is ComposerNotice.TurnError)

                val after = App(this)
                after.open("c1")
                assertEquals(case, WORDS, after.field)
            }
        }
        assertTrue(ws.submitted.isEmpty())
    }

    /** The draft on disk is what the chat had before the edit. */
    @Test
    fun anEditedMessageThatDidNotGoOutComesBackBeforeTheChatsDraft() = runTest(main.dispatcher) {
        ws.permissionResult = PermissionResult.Failed(null, "timeout")
        val app = App(this)
        app.open("c1")
        app.type("half a thought")
        app.vm.onTranscript(TranscriptEvent.Edit("turn-x", "the sent one"))
        app.passes()
        ws.replies = CompletableDeferred()
        app.on(ComposerEvent.Send)
        app.open("c2")
        app.answered()
        app.open("c1")
        assertEquals("the sent one\nhalf a thought", app.field)
    }

    private companion object {
        const val WORDS = "Do something else"
    }
}
