package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import kotlin.math.max
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A reply's Copy, Retry and More glyphs draw at the PWA's 14px (`icon-action-button.tsx:53,61`):
 * at 18dp the dashed Retry circle read as a loading spinner. Measured from the drawn pixels.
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

    @Test
    fun `the Retry glyph is 14dp`() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    ChatTranscriptScreen(state = TranscriptFakes.MarkdownCode, onEvent = {})
                }
            }
        }
        composeRule.waitForIdle()
        val ink = inkSize("Try again")
        assertTrue("Retry glyph is $ink, over 14dp", ink <= 14.dp)
    }
}
