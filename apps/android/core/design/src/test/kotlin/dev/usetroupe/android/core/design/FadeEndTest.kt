package dev.usetroupe.android.core.design

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A row that scrolls sideways fades out where more of it is, and not at its end. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class FadeEndTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val scroll = ScrollState(0)

    private fun show(content: Int) = composeRule.setContent {
        Box(Modifier.requiredWidth(100.dp).background(Color.Black).testTag("row")) {
            Row(Modifier.fadeEnd(scroll).horizontalScroll(scroll)) { Box(Modifier.width(content.dp).height(20.dp).background(Color.White)) }
        }
    }

    /** How white the row is [fromEnd] px before its right side. */
    private fun white(fromEnd: Int): Float = composeRule.onNodeWithTag("row").captureToImage().toPixelMap().let { it[it.width - fromEnd, 10].red }

    @Test
    fun whatGoesOnFadesOutAndTheEndIsWhole() {
        show(content = 300)
        assertTrue("the edge", white(1) < 0.1f)
        assertEquals("before the fade", 1f, white(40), 0.01f)
        composeRule.runOnIdle { scroll.dispatchRawDelta(200f) }
        assertEquals("at the end", 1f, white(1), 0.01f)
    }

    @Test
    fun aRowThatFitsDoesNotFade() {
        show(content = 100)
        assertEquals(1f, white(1), 0.01f)
    }
}
