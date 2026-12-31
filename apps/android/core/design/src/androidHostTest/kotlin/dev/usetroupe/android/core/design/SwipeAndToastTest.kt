package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.LayoutDirection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class SwipeAndToastTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun aRowLeavesPastThePointOrOnAFlickAndStaysOnTheWayBack() {
        assertFalse(SwipeRules.leaves(offsetDp = -96f, velocityDpPerS = 0f))
        assertTrue(SwipeRules.leaves(offsetDp = -97f, velocityDpPerS = 0f))
        assertFalse(SwipeRules.leaves(offsetDp = -200f, velocityDpPerS = 201f))
        assertTrue(SwipeRules.leaves(offsetDp = -25f, velocityDpPerS = -501f))
        assertFalse(SwipeRules.leaves(offsetDp = -23f, velocityDpPerS = -2000f))
        assertFalse(SwipeRules.leaves(offsetDp = -25f, velocityDpPerS = -499f))
    }

    @Test
    fun theOtherWayARowResistsAndItAimsPastTheEdge() {
        assertEquals(12f, SwipeRules.offsetFor(100f), 0.001f)
        assertEquals(-100f, SwipeRules.offsetFor(-100f), 0f)
        assertEquals(100f, SwipeRules.rawFor(12f), 0.001f)
        assertEquals(90f, SwipeRules.past(200f), 0f)
        assertEquals(123.6f, SwipeRules.past(412f), 0.01f)
    }

    private var gone = 0
    private val ticks = mutableListOf<HapticFeedbackType>()

    private fun row(direction: LayoutDirection = LayoutDirection.Ltr, reduced: Boolean = false) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = reduced) {
            CompositionLocalProvider(
                LocalLayoutDirection provides direction,
                LocalHapticFeedback provides object : HapticFeedback {
                    override fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType) {
                        ticks += hapticFeedbackType
                    }
                },
            ) {
                ListRow("Add dark mode", {}, Modifier.testTag("row").swipeAway("Archive", TroupeIcons.Archive, { gone++ }), quiet = "Done")
            }
        }
    }

    /** Pulls slowly, holds and lets go, so only the distance counts. */
    private fun pull(by: Float) {
        composeRule.onNodeWithTag("row").performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(by / 10f, 0f)) }
            advanceEventTime(300)
            up()
        }
        composeRule.waitForIdle()
    }

    @Test
    fun aLongPullArchivesOnceAndTicksAtThePoint() {
        row()
        pull(-80f)
        assertEquals(0, gone)
        assertEquals(emptyList<HapticFeedbackType>(), ticks)
        pull(-190f)
        assertEquals(1, gone)
        assertEquals(listOf(HapticFeedbackType.GestureThresholdActivate), ticks)
    }

    @Test
    fun withoutAnimationsAndRightToLeftItWorksTheSame() {
        row(LayoutDirection.Rtl, reduced = true)
        pull(-190f)
        assertEquals(0, gone)
        pull(190f)
        assertEquals(1, gone)
    }

    @Test
    fun aSwipeTheSystemTakesAwayArchivesNothing() {
        row()
        composeRule.onNodeWithTag("row").performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(-19f, 0f)) }
            cancel()
        }
        composeRule.waitForIdle()
        assertEquals(0, gone)
    }

    @Test
    fun aRowCaughtAfterItWentGoesOnlyOnceAndCanGoAgainOnceItIsBack() {
        row()
        composeRule.mainClock.autoAdvance = false
        pull(-190f)
        repeat(60) { if (gone == 0) composeRule.mainClock.advanceTimeByFrame() }
        assertEquals(1, gone)
        pull(-190f)
        composeRule.mainClock.advanceTimeBy(3_000)
        assertEquals(1, gone)
        pull(-190f)
        composeRule.mainClock.advanceTimeBy(3_000)
        assertEquals(2, gone)
    }

    @Test
    fun aScreenReaderCanArchiveWithoutASwipe() {
        row()
        val actions = composeRule.onNodeWithTag("row").fetchSemanticsNode().config[SemanticsActions.CustomActions]
        assertEquals(listOf("Archive"), actions.map { it.label })
        composeRule.runOnUiThread { actions.single().action() }
        assertEquals(1, gone)
    }

    @Test
    fun theToastClockStopsWhileTheWordsAreRead() {
        val clock = ToastClock(showMs = 4_000, readingMs = 1_500)
        clock.pass(1_500)
        assertFalse(clock.done)
        clock.pass(3_900)
        assertFalse(clock.done)
        clock.pass(100)
        assertTrue(clock.done)

        val both = ToastClock(showMs = 200, readingMs = 50)
        both.pass(100)
        assertFalse(both.done)
        both.pass(150)
        assertTrue(both.done)
        assertEquals(1_560L, ToastClock.readingMs("Archived"))
    }

    @Test
    fun aToastLeavesOnItsOwnTimeAndUndoTakesItBack() {
        var toast by mutableStateOf<ToastMessage?>(ToastMessage(1, "Archived", action = "Undo"))
        var undone = 0
        composeRule.mainClock.autoAdvance = false
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize()) {
                    TroupeToast(toast, onGone = { toast = null }, modifier = Modifier.align(Alignment.BottomCenter), onAction = { undone++ })
                }
            }
        }
        composeRule.mainClock.advanceTimeBy(5_500)
        composeRule.onNodeWithText("Archived").assertExists()
        composeRule.mainClock.advanceTimeBy(1_000)
        composeRule.onNodeWithText("Archived").assertDoesNotExist()

        composeRule.runOnUiThread {
            toast = ToastMessage(2, "Archived", action = "Undo")
            Snapshot.sendApplyNotifications()
        }
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.onNodeWithText("Undo").performClick()
        composeRule.mainClock.advanceTimeBy(500)
        assertEquals(1, undone)
        composeRule.onNodeWithText("Undo").assertDoesNotExist()
    }

    @Test
    fun undoCanShowTheNextNotice() {
        var toast by mutableStateOf<ToastMessage?>(ToastMessage(1, "Archived", action = "Undo"))
        composeRule.mainClock.autoAdvance = false
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeToast(toast, onGone = { toast = null }, onAction = { toast = ToastMessage(2, "Restored") })
            }
        }
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.onNodeWithText("Undo").performClick()
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.onNodeWithText("Restored").assertExists()
        composeRule.onNodeWithText("Archived").assertDoesNotExist()
    }
}
