package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The U04 composer screens (mockups `approval`, `c-question`, `c-queue`, `c-view-only`, `chat-working`) at 412x915. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class DecisionsScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { ComposerScreen(state, onEvent = {}) }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/decisions/$name.png")
    }

    @Test fun approval() = composer("approval", ComposerFakes.approval)

    @Test fun approvalLight() = composer("approval-light", ComposerFakes.approval, dark = false)

    @Test fun approvalConfirm() = composer("approval_confirm_always", ComposerFakes.approvalConfirm)

    @Test fun approvalSubagent() = composer("approval_subagent", ComposerFakes.composerPermissionSubagent)

    @Test fun question() = composer("c-question", ComposerFakes.question)

    @Test fun questionLight() = composer("c-question-light", ComposerFakes.question, dark = false)

    @Test fun questionHidden() = composer("c-question_hidden", ComposerFakes.questionHidden)

    @Test fun questionMulti() = composer("c-question_multi", ComposerFakes.composerQuestionMulti)

    @Test fun queue() = composer("c-queue", ComposerFakes.queued)

    @Test fun queueLight() = composer("c-queue-light", ComposerFakes.queued, dark = false)

    @Test fun viewOnly() = composer("c-view-only", ComposerFakes.viewOnly)

    @Test fun viewOnlyLight() = composer("c-view-only-light", ComposerFakes.viewOnly, dark = false)

    @Test fun viewOnlyRequested() = composer("c-view-only_requested", ComposerFakes.viewOnlyRequested)

    @Test fun viewOnlyRefused() = composer("c-view-only_refused", ComposerFakes.viewOnlyRefused)

    @Test fun working() = composer("chat-working_composer", ComposerFakes.working)

    @Test fun workingLight() = composer("chat-working_composer-light", ComposerFakes.working, dark = false)

    @Test fun idle() = composer("composer_idle", ComposerFakes.working.copy(busy = false))

    @Test
    fun stopStaysBesideQueueWhileTyping() {
        val events = mutableListOf<ComposerEvent>()
        var state by mutableStateOf(ComposerFakes.working)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                ComposerScreen(state, onEvent = { events += it; state = state.reduce(it) })
            }
        }
        composeRule.onNodeWithTag("composer-stop").assertIsDisplayed()
        state = state.copy(draft = ComposerDraft("and check the mobile layout too"))
        composeRule.onNodeWithTag("composer-queue").assertIsDisplayed()
        composeRule.onNodeWithTag("composer-stop").assertIsDisplayed().performClick()
        composeRule.onNodeWithText("Queue").performClick()
        assertEquals(listOf(ComposerEvent.Stop, ComposerEvent.Send), events.filter { it == ComposerEvent.Stop || it == ComposerEvent.Send })
    }

    @Test
    fun viewOnlyHidesTheComposerControlsAndAsks() {
        val events = mutableListOf<ComposerEvent>()
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { ComposerScreen(ComposerFakes.viewOnly, onEvent = { events += it }) }
        }
        composeRule.onNodeWithTag("composer-input").assertDoesNotExist()
        composeRule.onNodeWithTag("composer-stop").assertDoesNotExist()
        composeRule.onNodeWithText("Ask to make changes").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.AskToMakeChanges), events)
    }

    @Test
    fun hidingTheQuestionKeepsAOneLineBar() {
        var state by mutableStateOf(ComposerFakes.question)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { ComposerScreen(state, onEvent = { state = state.reduce(it) }) }
        }
        composeRule.onNodeWithContentDescription("Hide question").performClick()
        composeRule.onNodeWithText("1 question waiting").assertIsDisplayed()
        composeRule.onNodeWithText("Answer").performClick()
        composeRule.onNodeWithText("Next").assertExists()
    }
}

