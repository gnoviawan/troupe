package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.ElicitationEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.work.LocalWorkEnvironment
import dev.usetroupe.android.feature.chat.work.WorkEnvironment
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The Chat UI v2 "needs you" and problem screens (flows D and I) at 412x915dp, each over a real
 * transcript and the real composer, dark and light, reduced motion on. Names follow the v2 screen
 * ids so the triples pair them with `flow-04.png` and `flow-09.png`.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class NeedsYouStatesScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ComposerEvent>()

    private fun screen(
        dark: Boolean,
        composer: ComposerUiState,
        status: String? = null,
        warning: Boolean = false,
        transcript: ChatTranscriptUiState = TranscriptFakes.LoginTestReply,
        body: (@Composable () -> Unit)? = null,
    ) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalWorkEnvironment provides WorkEnvironment(nowMs = TranscriptFakes.THINKING_STARTED_AT + 3_000)) {
                    TranscriptOverlayBox(Modifier.background(TroupeTheme.colors.terminalBg)) {
                        Column(Modifier.fillMaxSize()) {
                            StandInChatHeader("Fix footer overlap on login", transcript.agent, status, warning)
                            Box(Modifier.weight(1f)) {
                                if (body != null) {
                                    Column(Modifier.fillMaxSize()) {
                                        Box(Modifier.weight(1f)) { body() }
                                        ChatComposer(composer, onEvent = { events += it })
                                    }
                                } else {
                                    ChatTranscriptScreen(
                                        state = transcript,
                                        onEvent = {},
                                        composer = { ChatComposer(composer, onEvent = { events += it }) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    private fun capture(name: String, dark: Boolean) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/needs-you/${name}_${if (dark) "dark" else "light"}.png")
    }

    private fun d1(dark: Boolean) {
        screen(dark, ComposerFakes.approval, status = "Needs you", warning = true)
        capture("D1-permission", dark)
    }

    @Test fun d1Dark() = d1(dark = true)

    @Test fun d1Light() = d1(dark = false)

    private fun d2(dark: Boolean) {
        screen(dark, ComposerFakes.question, status = "Needs you", warning = true)
        capture("D2-question", dark)
    }

    @Test fun d2Dark() = d2(dark = true)

    @Test fun d2Light() = d2(dark = false)

    private fun d3(dark: Boolean) {
        screen(dark, ComposerFakes.elicitationForm, status = "Needs you", warning = true)
        capture("D3-elicitation", dark)
    }

    @Test fun d3Dark() = d3(dark = true)

    @Test fun d3Light() = d3(dark = false)

    @Test
    fun theFormSavesAndSkips() {
        screen(true, ComposerFakes.elicitationForm)
        composeRule.onNodeWithTag("elicitation-card").assertIsDisplayed()
        composeRule.onNodeWithText("Personal access token").assertIsDisplayed()
        composeRule.onNodeWithText("Save").performClick()
        composeRule.onNodeWithText("Skip").performClick()
        assertEquals(
            listOf<ComposerEvent>(ComposerEvent.Elicitation(ElicitationEvent.Save), ComposerEvent.Elicitation(ElicitationEvent.Skip)),
            events,
        )
    }

    private fun d4(dark: Boolean) {
        screen(dark, ComposerFakes.browserConsent, status = "Needs you", warning = true)
        capture("D4-browser-consent", dark)
    }

    @Test fun d4Dark() = d4(dark = true)

    @Test fun d4Light() = d4(dark = false)

    private fun i1(dark: Boolean) {
        screen(dark, ComposerFakes.turnFailed, status = "Failed")
        capture("I1-turn-failed", dark)
    }

    @Test fun i1Dark() = i1(dark = true)

    @Test fun i1Light() = i1(dark = false)

    @Test
    fun i1DetailsDark() {
        screen(true, ComposerFakes.turnFailedDetails, status = "Failed")
        capture("I1-turn-failed-details", true)
    }

    private fun i2(dark: Boolean) {
        screen(dark, ComposerFakes.reconnecting)
        capture("I2-reconnecting", dark)
    }

    @Test fun i2Dark() = i2(dark = true)

    @Test fun i2Light() = i2(dark = false)

    private fun i3(dark: Boolean) {
        screen(dark, ComposerFakes.limitReached)
        capture("I3-usage-limit", dark)
    }

    @Test fun i3Dark() = i3(dark = true)

    @Test fun i3Light() = i3(dark = false)

    private fun i5(dark: Boolean) {
        screen(dark, ComposerFakes.working.copy(busy = false), transcript = TranscriptFakes.LoginTestReply.copy(phase = ChatPhase.Restoring))
        capture("I5-history-loading", dark)
    }

    @Test fun i5Dark() = i5(dark = true)

    @Test fun i5Light() = i5(dark = false)

    private fun i6(dark: Boolean) {
        screen(dark, ComposerFakes.working.copy(busy = false, enabled = false, disabledPlaceholder = OFFLINE_PLACEHOLDER)) {
            ChatOfflineState("thio-desktop", onRetry = {})
        }
        capture("I6-computer-offline", dark)
    }

    @Test fun i6Dark() = i6(dark = true)

    @Test fun i6Light() = i6(dark = false)

    @Test
    fun theFailedTurnCardRetriesAndOpensItsDetails() {
        screen(true, ComposerFakes.turnFailed)
        composeRule.onNodeWithTag("turn-error-card").assertIsDisplayed()
        composeRule.onNodeWithText("The agent stopped with an error").assertIsDisplayed()
        composeRule.onNodeWithText("Retry").performClick()
        composeRule.onNodeWithText("Details").performClick()
        assertEquals(listOf(ComposerEvent.RetryTurn, ComposerEvent.ToggleErrorDetails), events)
    }

    @Test
    fun theLimitCardSaysUntilWhenAndGoesOnElsewhere() {
        screen(true, ComposerFakes.limitReached)
        composeRule.onNodeWithText("Claude limit reached").assertIsDisplayed()
        composeRule.onNodeWithText("The 5-hour limit on Work resets at 18:40. The task is saved.").assertIsDisplayed()
        composeRule.onNodeWithText("Go on with Personal").performClick()
        composeRule.onNodeWithText("Other agent").performClick()
        assertEquals(listOf(ComposerEvent.GoOn, ComposerEvent.Picker(ModelPickerEvent.Open)), events)
    }

    @Test
    fun aChatOnTheMoveCannotBeMovedAgain() {
        screen(true, ComposerFakes.limitMoving)
        composeRule.onNodeWithText("Moving to Personal…").assertIsNotEnabled()
        composeRule.onNodeWithText("Other agent").assertIsNotEnabled()
    }

    @Test
    fun reconnectingShowsTheBannerAndSaysSendsWait() {
        screen(true, ComposerFakes.reconnecting)
        composeRule.onNodeWithTag("reconnecting-banner").assertIsDisplayed()
        composeRule.onNodeWithText("Messages send when back online", useUnmergedTree = true).assertExists()
    }

    @Test
    fun theQuestionCardHasOnePrimaryAndSkips() {
        screen(true, ComposerFakes.question)
        composeRule.onNodeWithText("1 of 2").assertIsDisplayed()
        composeRule.onNodeWithText("Recommended").assertIsDisplayed()
        composeRule.onNodeWithText("Answer in my own words").assertIsDisplayed()
        composeRule.onNodeWithText("Or type your own answer", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("Next").performClick()
        composeRule.onNodeWithText("Skip").performClick()
        assertTrue(ComposerEvent.Question(QuestionEvent.Next) in events)
        assertTrue(ComposerEvent.Question(QuestionEvent.Skip) in events)
    }

    @Test
    fun thePermissionCardShowsTheCommandAndThreeChoices() {
        screen(true, ComposerFakes.approval)
        composeRule.onNodeWithText("Run this command?").assertIsDisplayed()
        composeRule.onNodeWithText("rm -rf dist .turbo").assertIsDisplayed()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
        composeRule.onNodeWithText("Always").assertIsDisplayed()
        composeRule.onNodeWithText("Reject").assertIsDisplayed()
        composeRule.onNodeWithText("Or tell it what to do instead", useUnmergedTree = true).assertExists()
    }

    @Test
    fun theOfflineChatSaysWhereTheChatLivesAndRetries() {
        var retried = 0
        screen(true, ComposerFakes.working.copy(busy = false, enabled = false, disabledPlaceholder = OFFLINE_PLACEHOLDER)) {
            ChatOfflineState("thio-desktop", onRetry = { retried++ })
        }
        composeRule.onNodeWithText("thio-desktop is offline").assertIsDisplayed()
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(1, retried)
        composeRule.onNodeWithText(OFFLINE_PLACEHOLDER, useUnmergedTree = true).assertExists()
    }
}
