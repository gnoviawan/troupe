package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import kotlin.math.max
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The icons under a reply: 18dp glyphs, 40dp from one to the next (`c-chat`). Measured from the drawn pixels.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class MessageActionGlyphTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun inkSize(label: String): Dp {
        val pixels = composeRule.onNodeWithContentDescription(label).captureToImage().toPixelMap()
        val background = pixels[0, 0]
        var left = pixels.width
        var top = pixels.height
        var right = -1
        var bottom = -1
        for (y in 0 until pixels.height) {
            for (x in 0 until pixels.width) {
                if (differs(pixels[x, y], background)) {
                    left = minOf(left, x)
                    top = minOf(top, y)
                    right = maxOf(right, x)
                    bottom = maxOf(bottom, y)
                }
            }
        }
        assertTrue("$label draws a glyph", right >= left && bottom >= top)
        return with(composeRule.density) { max(right - left + 1, bottom - top + 1).toDp() }
    }

    private fun differs(a: Color, b: Color): Boolean =
        abs(a.red - b.red) > 0.1f || abs(a.green - b.green) > 0.1f || abs(a.blue - b.blue) > 0.1f

    private fun show() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    ChatTranscriptScreen(state = TranscriptFakes.MarkdownCode, onEvent = {})
                }
            }
        }
        composeRule.waitForIdle()
    }

    @Test
    fun theGlyphsAreAsLargeAsTheMockups() {
        show()
        val ink = inkSize("Try again")
        assertTrue("Try again is $ink", ink in 14.5.dp..18.dp)
    }

    @Test
    fun theyStandCloseAndAreStillHighEnoughToHit() {
        show()
        val (copy, retry, more) = listOf("Copy", "Try again", "More actions").map { label ->
            composeRule.onNode(hasContentDescription(label) and hasClickAction()).getUnclippedBoundsInRoot()
        }
        assertEquals(40f, (retry.left - copy.left).value, 0.5f)
        assertEquals(40f, (more.left - retry.left).value, 0.5f)
        assertEquals(48f, (copy.bottom - copy.top).value, 0.5f)
        assertEquals("the first glyph is 2dp in from the text", 22f, copy.left.value + 11f, 0.5f)
    }
}
