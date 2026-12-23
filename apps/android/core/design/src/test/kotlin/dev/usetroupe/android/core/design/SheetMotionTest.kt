package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class SheetMotionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun bodyTop() = composeRule.onNodeWithTag("body").fetchSemanticsNode().positionInRoot.y

    private fun frames(count: Int) = repeat(count) { composeRule.mainClock.advanceTimeByFrame() }

    @Test
    fun aSheetDismissedWhileItOpensTurnsRoundWithoutAJump() {
        val open = mutableStateOf(false)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    TroupeMobileSheet(visible = open.value, onDismissRequest = {}, title = "Sheet") {
                        Box(Modifier.fillMaxWidth().height(300.dp).testTag("body"))
                    }
                }
            }
        }
        composeRule.mainClock.autoAdvance = false
        open.value = true
        frames(6)
        val rising = bodyTop()
        assertTrue("half way, was $rising", rising > 500f)

        open.value = false
        frames(2)
        assertTrue("$rising then ${bodyTop()}", kotlin.math.abs(bodyTop() - rising) < 80f)
        composeRule.mainClock.advanceTimeBy(TroupeDurations.SHEET_CLOSE + 50L)
        composeRule.onAllNodesWithTag("body").assertCountEquals(0)
    }

    @Test
    fun aHostedSheetPlaysItsCloseAfterItsStateIsGone() {
        val state = mutableStateOf<String?>("Rename")
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    SheetHost(state.value) { title ->
                        TroupeMobileSheet(visible = true, onDismissRequest = {}, title = title) {
                            Box(Modifier.fillMaxWidth().height(300.dp).testTag("body"))
                            TroupePhoneModal(visible = false, onDismissRequest = {}, title = "", confirmLabel = "", onConfirm = {})
                        }
                    }
                }
            }
        }
        composeRule.waitForIdle()
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        state.value = null
        frames(4)
        assertTrue("on its way down from $open, was ${bodyTop()}", bodyTop() > open)
        composeRule.mainClock.advanceTimeBy(TroupeDurations.SHEET_CLOSE + 50L)
        composeRule.onAllNodesWithTag("body").assertCountEquals(0)

        composeRule.mainClock.autoAdvance = true
        state.value = "Again"
        composeRule.waitForIdle()
        assertEquals(open, bodyTop(), 1f)
    }

    @Test
    fun openingTakesFocusFromTheScreenAndAFieldInTheSheetKeepsIt() {
        val open = mutableStateOf(false)
        val withField = mutableStateOf(false)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize()) {
                    BasicTextField("", {}, Modifier.testTag("composer"))
                    TroupeMobileSheet(visible = open.value, onDismissRequest = {}, title = "Sheet") {
                        if (withField.value) {
                            val focus = remember { FocusRequester() }
                            LaunchedEffect(Unit) { focus.requestFocus() }
                            BasicTextField("", {}, Modifier.focusRequester(focus).testTag("field"))
                        }
                    }
                }
            }
        }
        composeRule.onNodeWithTag("composer").requestFocus()
        open.value = true
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("composer").assertIsNotFocused()

        open.value = false
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("composer").requestFocus()
        withField.value = true
        open.value = true
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("field").assertIsFocused()
    }

    @Test
    fun aSheetLeftOpenIsAlreadyUpWhenItsScreenReturns() {
        val restoration = StateRestorationTester(composeRule)
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Work") {
                        Box(Modifier.fillMaxWidth().height(300.dp).testTag("body"))
                    }
                }
            }
        }
        composeRule.waitForIdle()
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        restoration.emulateSavedInstanceStateRestore()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(open, bodyTop(), 1f)
    }
}
