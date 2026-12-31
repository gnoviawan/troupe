package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What the reader sees in the thinking, actions and error states of the transcript screen. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TranscriptStatesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<TranscriptEvent>()

    private fun show(initial: ChatTranscriptUiState): (ChatTranscriptUiState) -> Unit {
        var state by mutableStateOf(initial)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                ChatTranscriptScreen(state = state, onEvent = { events += it }, composer = { Text(COMPOSER) })
            }
        }
        return { state = it }
    }

    @Test
    fun aFailedOrGoneChatHasNoComposer() {
        val set = show(TranscriptFakes.LoginTestReply)
        composeRule.onNodeWithText(COMPOSER).assertIsDisplayed()

        set(TranscriptFakes.RestoreFailed)
        composeRule.onNodeWithText("This chat couldn't be opened").assertIsDisplayed()
        composeRule.onNodeWithText(COMPOSER).assertDoesNotExist()

        set(TranscriptFakes.SessionGone)
        composeRule.onNodeWithText("This chat ended on Studio").assertIsDisplayed()
        composeRule.onNodeWithText(COMPOSER).assertDoesNotExist()
        composeRule.onNodeWithText("Close tab").assertDoesNotExist()
    }

    @Test
    fun theErrorScreensButtonsRetryLeaveOrStartANewChatWithTheContext() {
        val set = show(TranscriptFakes.RestoreFailed)
        composeRule.onNodeWithText("Try again").performClick()
        composeRule.onNodeWithText("Start a new chat with this context").performClick()
        set(TranscriptFakes.SessionGone)
        composeRule.onNodeWithText("Back to chats").performClick()
        assertEquals(
            listOf(TranscriptEvent.RetryRestore, TranscriptEvent.NewChat(TranscriptFakes.RestoreFailed.newChatDraft), TranscriptEvent.CloseChat),
            events,
        )
    }

    @Test
    fun theThinkingRowShowsUntilTheFirstWordsArrive() {
        val set = show(TranscriptFakes.ThinkingTurn)
        composeRule.onNodeWithText("Claude Code is thinking").assertIsDisplayed()

        set(
            TranscriptFakes.ThinkingTurn.copy(
                thinking = null,
                rows = TranscriptFakes.ThinkingTurn.rows + TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = "I'll wrap the upload", streaming = true),
            ),
        )
        composeRule.onNodeWithText("Claude Code is thinking").assertDoesNotExist()
        composeRule.onNodeWithText("I'll wrap the upload", substring = true).assertIsDisplayed()
    }

    @Test
    fun longPressOnAReplyOpensItsActionsWithRetryOnlyWhenOffered() {
        val set = show(TranscriptFakes.LoginTestReply)
        composeRule.onNodeWithText("waits for the redirect", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Copy as Markdown").assertIsDisplayed()
        composeRule.onNodeWithText("Share").assertIsDisplayed()
        composeRule.onNodeWithText("Retry from here").assertIsDisplayed()
        composeRule.onNodeWithText("Share").performClick()
        assertEquals(TranscriptEvent.Share(plainTextOf(TranscriptFakes.LoginTestReply.rows[1])), events.last())

        val viewOnly = TranscriptFakes.LoginTestReply.copy(
            editEnabled = false,
            rows = TranscriptFakes.LoginTestReply.rows.map { if (it is TranscriptRow.Assistant) it.copy(retryOffered = false) else it },
        )
        set(viewOnly)
        composeRule.onNodeWithText("waits for the redirect", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Share").assertIsDisplayed()
        composeRule.onNodeWithText("Retry from here").assertDoesNotExist()
    }

    @Test
    fun longPressOnAPromptOffersEditOnlyWhenEditable() {
        val set = show(TranscriptFakes.LoginTestReply)
        composeRule.onNodeWithText("fails one run in five", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Edit and resend").assertIsDisplayed()
        composeRule.onNodeWithText("Copy as Markdown").assertDoesNotExist()
        composeRule.onNodeWithText("Edit and resend").performClick()
        assertEquals(TranscriptEvent.Edit("t1", TranscriptFakes.LoginTestReply.rows[0].let { (it as TranscriptRow.User).editText }), events.last())

        set(TranscriptFakes.LoginTestReply.copy(editEnabled = false))
        composeRule.onNodeWithText("fails one run in five", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Edit and resend").assertDoesNotExist()
    }

    private companion object {
        const val COMPOSER = "composer slot"
    }
}
