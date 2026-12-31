package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The end of a sheet that is longer than the screen, where the gesture bar lies over it. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w400dp-h800dp-mdpi")
class SheetEndTest {
    @get:Rule
    val composeRule = createComposeRule()

    /** How light the sheet is [y] px from the top of the screen; its rows are white. */
    private fun light(y: Int): Float = composeRule.onNodeWithTag("screen").captureToImage().toPixelMap().let { it[it.width / 2, y].red }

    @Test
    fun rowsFadeOutOverTheGestureBarUntilTheLastOneIsThere() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize().testTag("screen")) {
                    TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Files and chats", bodyPadding = PaddingValues(0.dp)) {
                        Box(Modifier.fillMaxWidth().height(2000.dp).background(Color.White).testTag("rows"))
                    }
                }
            }
        }
        composeRule.waitForIdle()
        assertTrue("under the gesture bar it is ${light(798)}", light(798) < 0.3f)
        assertEquals("well above it", 1f, light(740), 0.01f)

        composeRule.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 5000f) }
        composeRule.waitForIdle()
        val end = composeRule.onNodeWithTag("rows").getUnclippedBoundsInRoot().bottom.value
        assertEquals("the last row stops above the bar", 788f, end, 1f)
        assertEquals("and is clear to read", 1f, light(end.toInt() - 2), 0.01f)
    }
}
