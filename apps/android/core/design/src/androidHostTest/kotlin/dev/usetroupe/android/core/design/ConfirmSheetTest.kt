package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ConfirmSheetTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val open = mutableStateOf(false)
    private val answers = mutableListOf<String>()

    private fun ask() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    ConfirmSheet(open.value, { answers += "no" }, question = "Delete notes.md?", confirmLabel = "Delete", onConfirm = { answers += "yes" }, destructive = true)
                }
            }
        }
        composeRule.waitForIdle()
        composeRule.mainClock.autoAdvance = false
        open.value = true
    }

    private fun frames(count: Int) {
        repeat(count) {
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
        }
        composeRule.waitForIdle()
    }

    private fun tap(button: String) {
        composeRule.onNodeWithText(button).performTouchInput { click() }
        frames(2)
    }

    @Test
    fun takesNoAnswerUntilItIsAllThere() {
        ask()
        frames(TroupeDurations.SHEET_OPEN / FRAME - 4)
        tap("Delete")
        assertEquals("the second tap of a double tap", emptyList<String>(), answers)
        frames(12)
        tap("Delete")
        tap("Cancel")
        assertEquals(listOf("yes", "no"), answers)
    }

    @Test
    fun cannotBePressedOnItsWayOut() {
        ask()
        frames(TroupeDurations.SHEET_OPEN / FRAME + 8)
        composeRule.onNodeWithText("Delete notes.md?").assertExists()
        open.value = false
        frames(3)
        composeRule.onNodeWithText("Delete").assertDoesNotExist()
    }

    @Test
    fun aScreenReaderHearsTheQuestionWhenItOpens() {
        ask()
        frames(TroupeDurations.SHEET_OPEN / FRAME + 8)
        composeRule.onNode(SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, "Delete notes.md?")).assertExists()
    }

    private companion object {
        const val FRAME = 16
    }
}
