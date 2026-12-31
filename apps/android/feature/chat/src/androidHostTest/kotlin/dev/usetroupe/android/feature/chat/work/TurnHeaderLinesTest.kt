package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h1200dp-mdpi")
class TurnHeaderLinesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun placed(words: String) = composeRule.onNodeWithText(words, useUnmergedTree = true).fetchSemanticsNode().layoutInfo.isPlaced

    /** The width of the header in a chat at 320dp, at the text size of the phone and at 200%. */
    private fun narrow(textScale: Float) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) {
            CompositionLocalProvider(LocalDensity provides Density(1f, textScale)) {
                Box(Modifier.requiredWidth(256.dp)) {
                    TurnHeaderLines(
                        failures = 1,
                        trailingOptional = false,
                        time = { Text("Worked for 1m 40s", style = TroupeTheme.typography.row, maxLines = 1) },
                        summary = {},
                        trailing = { Text("+64 −12", style = TroupeTheme.typography.row, maxLines = 1) },
                    )
                }
            }
        }
    }

    @Test
    fun onANarrowPhoneTheCountsGoBeforeTheFailure() {
        narrow(textScale = 1f)
        assertTrue("that a step failed shows", placed("1 step failed"))
        assertFalse("the counts give way", placed("+64 −12"))
    }

    @Test
    fun atTwiceTheTextSizeAFailureHasItsOwnLine() {
        narrow(textScale = 2f)
        assertTrue("that a step failed shows", placed("1 step failed"))
        val time = composeRule.onNodeWithText("Worked for 1m 40s", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val failure = composeRule.onNodeWithText("1 step failed", useUnmergedTree = true).getUnclippedBoundsInRoot()
        assertTrue("under the time, not over it", failure.top >= time.bottom)
        assertTrue("on the screen", failure.right <= 256.dp)
    }

    /** Words that are asked for their width and never measured can lay out again without end when they change. */
    @Test
    fun theFullWordsAreMeasuredWhereTheShortOnesShow() {
        var failures by mutableStateOf(20)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.requiredWidth(240.dp)) {
                    TurnHeaderLines(failures, trailingOptional = false, time = { Spacer(Modifier.size(120.dp, 24.dp)) }, summary = {}, trailing = {})
                }
            }
        }
        listOf(20, 21, 345).forEach { count ->
            failures = count
            composeRule.waitForIdle()
            val full = composeRule.onNodeWithText("$count steps failed", useUnmergedTree = true).fetchSemanticsNode().layoutInfo
            assertFalse("no room for them", full.isPlaced)
            assertTrue("measured all the same", full.width > 0)
        }
    }
}
