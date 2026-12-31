package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The first message close under the header (`c-chat`), and the fade that hides what scrolls away there. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TranscriptTopTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var page = Color.Unspecified

    private fun show(rows: List<TranscriptRow>) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                page = TroupeTheme.colors.terminalBg
                Box(Modifier.fillMaxSize()) { ChatTranscriptScreen(state = ChatTranscriptUiState(rows = rows), onEvent = {}) }
            }
        }
        composeRule.waitForIdle()
    }

    private fun prompt(n: Int) = TranscriptRow.User(key = "u$n", messageId = "u$n", text = "Prompt $n")

    private fun near(a: Color, b: Color) = abs(a.red - b.red) < 0.01f && abs(a.green - b.green) < 0.01f && abs(a.blue - b.blue) < 0.01f

    @Test
    fun theFirstMessageStandsCloseUnderTheHeaderAndIsNotFadedOut() {
        show(listOf(prompt(1)))
        val words = composeRule.onNodeWithText("Prompt 1").getUnclippedBoundsInRoot()
        assertEquals("10dp of air and 10dp inside the bubble", 20f, words.top.value, 1f)
        val pixels = composeRule.onRoot().captureToImage().toPixelMap()
        val (above, under) = with(composeRule.density) {
            val x = (words.left + 8.dp).roundToPx()
            pixels[x, (words.top - 6.dp).roundToPx()] to pixels[x, (words.bottom + 6.dp).roundToPx()]
        }
        assertTrue("the bubble is $above over the words and $under under them", near(above, under))
        assertTrue("the bubble shows", !near(under, page))
    }

    @Test
    fun whatScrollsAwayFadesOutUnderTheHeader() {
        show((1..40).map(::prompt))
        val pixels = composeRule.onRoot().captureToImage().toPixelMap()
        assertTrue("the top edge is the page", (0 until pixels.width).all { near(pixels[it, 0], page) })
    }
}
