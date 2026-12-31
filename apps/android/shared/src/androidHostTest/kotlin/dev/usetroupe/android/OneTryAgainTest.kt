package dev.usetroupe.android

import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptError
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A turn that ended in a step, with and without the card over the field that speaks of it. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class OneTryAgainTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun show(error: TranscriptError?): AppRoutesScreenshotTest.App {
        val prompt = "Retries fire twice. Find out why."
        val model = Fixtures.transcript(CHAT).copy(
            items = listOf(
                TranscriptItem.UserMessage("turn:t1", 1, TurnId("t1"), listOf(ContentBlock.Text(prompt)), prompt, atMs = Fixtures.NOW - 9_000),
                TranscriptItem.AssistantText("agent:2", 2, "agent:2", WORDS, streaming = false, atMs = Fixtures.NOW - 8_000),
                TranscriptItem.ToolCall(
                    key = "tool:e1",
                    seq = 3,
                    toolCallId = "e1",
                    title = "Edit retry.ts",
                    kind = ToolKind.Edit,
                    status = ToolCallStatus.Completed,
                    atMs = Fixtures.NOW - 7_000,
                ),
            ),
            completedTurns = setOf(TurnId("t1")),
            openTurn = null,
            runState = RunState.Failed,
            lastError = error,
        )
        val ws = FakeWorkspace().apply {
            live(CHAT)
            transcript(CHAT, model)
        }
        val app = AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            FakeSessions(ws),
            LastPlace(hostId = Fixtures.HOST_A, chatId = CHAT),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        return app
    }

    private fun assertOneTryAgain() = composeRule.onAllNodes(hasText("Try again") or hasContentDescription("Try again")).assertCountEquals(1)

    private fun copyIcon(): SemanticsNodeInteraction = composeRule.onNodeWithContentDescription("Copy")

    @Test
    fun aTurnThatStoppedAtTheLimitLeavesTryAgainToItsCard() {
        val app = show(TranscriptError("You have hit your 5-hour usage limit.", providerCode = "provider_session_limit"))
        assertTrue(app.vms.chat.composer.value.notice is ComposerNotice.Limit)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/one-try-again_limit_dark.png")
        assertOneTryAgain()
        copyIcon().assertDoesNotExist()

        composeRule.onNodeWithText(WORDS).performTouchInput { longClick() }
        composeRule.onNodeWithText("Copy").assertIsDisplayed()
    }

    @Test
    fun theIconsOfAFailedTurnComeBackOnceItsCardIsPutAway() {
        val app = show(TranscriptError("The agent ended."))
        assertTrue(app.vms.chat.composer.value.notice is ComposerNotice.TurnError)
        assertOneTryAgain()
        copyIcon().assertDoesNotExist()

        composeRule.runOnIdle { app.vms.chat.onComposer(ComposerEvent.DismissError) }
        composeRule.waitForIdle()
        copyIcon().assertIsDisplayed()
        assertOneTryAgain()
    }

    @Test
    fun aFailedTurnWithoutACardKeepsItsIcons() {
        show(error = null)
        copyIcon().assertIsDisplayed()
        assertOneTryAgain()
    }

    private companion object {
        const val CHAT = "c2"
        const val WORDS = "The timeout starts a retry, but the first call is still running."
    }
}
